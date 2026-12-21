//! 托管状态：单活跃项目会话、扫描与还原会话、任务取消令牌、本次会话产出路径。
use crate::Channel;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use veildraft_core::{Error as CoreError, document::MaskPreview, model::Project, vault::Vault};

use crate::{
    doc::{RestoreJob, Scan},
    dto::{MutationResult, ProjectSnapshotDto, snapshot},
    error::{CmdResult, Code, CommandError},
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub enum StorageMode {
    Portable,
    Standard,
}

pub struct Boot {
    pub self_check: bool,
    pub mode: StorageMode,
    /// 便携目录异常时为错误，绝不静默改用标准目录。
    pub data: Result<PathBuf, CommandError>,
}

pub struct Session {
    pub dir_name: String,
    pub path: PathBuf,
    pub vault: Vault,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    #[serde(deserialize_with = "crate::settings::read_settings")]
    pub quick_settings: crate::settings::Settings,
    pub window_bounds: Option<crate::settings::Bounds>,
    pub scale_acknowledged: BTreeSet<String>,
    pub remembered: BTreeSet<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProgressDto {
    pub task_id: String,
    pub phase: &'static str,
    pub current: usize,
    pub total: usize,
    pub label: String,
    pub cancellable: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DropEventDto {
    pub kind: &'static str,
    pub paths: Vec<String>,
}

pub struct Progress<'a> {
    pub task_id: &'a str,
    pub channel: Option<&'a Channel<ProgressDto>>,
    pub cancel: Arc<AtomicBool>,
    last: Option<Instant>,
    state: &'a AppState,
}

impl<'a> Progress<'a> {
    pub fn new(
        state: &'a AppState,
        task_id: &'a str,
        channel: Option<&'a Channel<ProgressDto>>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&state.tasks).insert(task_id.into(), cancel.clone());
        Self {
            task_id,
            channel,
            cancel,
            last: None,
            state,
        }
    }

    /// 节流至少 100ms，首末两条总会送达。载荷只含阶段与计数，不含原文。
    pub fn send(
        &mut self,
        phase: &'static str,
        current: usize,
        total: usize,
        label: &str,
        cancellable: bool,
    ) {
        let now = Instant::now();
        let due = self
            .last
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(100));
        if !(due || current == 0 || current >= total) {
            return;
        }
        self.last = Some(now);
        if let Some(c) = self.channel {
            c(ProgressDto {
                task_id: self.task_id.into(),
                phase,
                current,
                total,
                label: label.into(),
                cancellable,
            });
        }
    }

    pub fn check(&self) -> CmdResult<()> {
        if self.cancel.load(Ordering::SeqCst) {
            Err(CommandError::new(Code::Cancelled))
        } else {
            Ok(())
        }
    }
}
impl Drop for Progress<'_> {
    fn drop(&mut self) {
        let mut tasks = lock(&self.state.tasks);
        if tasks
            .get(self.task_id)
            .is_some_and(|v| Arc::ptr_eq(v, &self.cancel))
        {
            tasks.remove(self.task_id);
        }
    }
}

pub struct AppState {
    pub(crate) mobile: Option<crate::settings::Mobile>,
    pub pack_imports: Mutex<Option<crate::project::PackImportSession>>,
    pub quick: Mutex<crate::doc::quick::Store>,
    pub rules: Mutex<Option<zeroize::Zeroizing<Vec<u8>>>>,
    pub ner_status: Arc<Mutex<crate::settings::Ner>>,
    prefs_write: Mutex<()>,
    pub boot: Mutex<Boot>,
    pub session: Mutex<Option<Session>>,
    pub bulk_imports: Mutex<Option<Arc<crate::doc::BulkSession>>>,
    pub merge_previews: Mutex<Option<crate::doc::quick::MergeSession>>,
    pub scans: Mutex<HashMap<String, Scan>>,
    pub restores: Mutex<HashMap<String, RestoreJob>>,
    pub tasks: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub outputs: Mutex<BTreeSet<PathBuf>>,
    /// 窗口只订阅一次。通道不保存项目数据，锁定或切换项目时仍须保留。
    pub drops: Mutex<Option<Channel<DropEventDto>>>,
    /// 关闭被拦下时经命令通道告知界面（不开放事件监听权限）。
    pub close_blocked: Mutex<Option<Channel<CommandError>>>,
    /// 按扫描会话缓存的预览结果；提交时复用同一份输出与缩放系数，绝不序列化给界面。
    pub previews: Mutex<HashMap<String, (String, MaskPreview)>>,
}

/// 某个命令中途崩溃不应让其他命令永久不可用。
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn valid_dir_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && !name.starts_with('.')
        && name != ".."
        && name.chars().count() <= 80
        && !name.ends_with('.')
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

impl AppState {
    pub fn new(boot: Boot) -> Self {
        Self {
            mobile: None,
            pack_imports: Default::default(),
            quick: Default::default(),
            rules: Default::default(),
            ner_status: Default::default(),
            prefs_write: Default::default(),
            boot: Mutex::new(boot),
            session: Mutex::new(None),
            bulk_imports: Default::default(),
            merge_previews: Default::default(),
            scans: Mutex::new(HashMap::new()),
            restores: Mutex::new(HashMap::new()),
            tasks: Mutex::new(HashMap::new()),
            outputs: Mutex::new(BTreeSet::new()),
            drops: Mutex::new(None),
            close_blocked: Mutex::new(None),
            previews: Mutex::new(HashMap::new()),
        }
    }

    pub fn data_dir(&self) -> CmdResult<PathBuf> {
        let boot = lock(&self.boot);
        if !boot.self_check {
            return Err(CommandError::with(
                Code::Internal,
                "本地自检未通过，已暂停使用",
                "内置样例核对失败，为避免损坏您的文件，已禁止读写文档。请重新下载完整安装包，或联系提供安装包的技术人员。",
            ));
        }
        boot.data.clone()
    }

    pub fn projects_dir(&self) -> CmdResult<PathBuf> {
        let dir = self.data_dir()?.join("projects");
        match fs::create_dir(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        let meta = fs::symlink_metadata(&dir)?;
        if meta.is_symlink() || !meta.is_dir() {
            return Err(CommandError::new(Code::IoFailed));
        }
        Ok(dir)
    }

    pub fn project_path(&self, dir_name: &str) -> CmdResult<PathBuf> {
        if !valid_dir_name(dir_name) {
            return Err(CommandError::new(Code::InvalidInput));
        }
        Ok(self.projects_dir()?.join(dir_name))
    }

    pub fn prefs(&self) -> Prefs {
        self.checked_prefs().unwrap_or_default()
    }

    /// 涉及持久化和销毁时禁止把损坏的设置当作默认值。
    pub fn checked_prefs(&self) -> CmdResult<Prefs> {
        if let Some(mobile) = &self.mobile {
            return Ok(Prefs {
                quick_settings: lock(&mobile.settings).clone(),
                ..Default::default()
            });
        }
        let path = self.data_dir()?.join("ui-state.json");
        if !veildraft_core::storage::check_optional_file(&path)? {
            return Ok(Prefs::default());
        }
        serde_json::from_slice(&veildraft_core::storage::read_file(&path)?).map_err(|_| {
            CommandError::with(
                Code::InvalidInput,
                "无法读取本机设置",
                "为保护内存模式下的记录，已暂停写入。请恢复本机设置文件。",
            )
        })
    }

    pub fn update_prefs(&self, f: impl FnOnce(&mut Prefs)) -> CmdResult<()> {
        let _write = lock(&self.prefs_write);
        let mut prefs = self.checked_prefs()?;
        f(&mut prefs);
        if let Some(mobile) = &self.mobile {
            if !prefs.quick_settings.memory_only_mode {
                let bytes = serde_json::to_vec(&prefs.quick_settings)
                    .map_err(|_| CommandError::new(Code::Internal))?;
                write_replace(&self.data_dir()?.join("mobile-settings.json"), &bytes)?;
            }
            *lock(&mobile.settings) = prefs.quick_settings;
            return Ok(());
        }
        let json =
            serde_json::to_vec_pretty(&prefs).map_err(|_| CommandError::new(Code::Internal))?;
        write_replace(&self.data_dir()?.join("ui-state.json"), &json)
    }

    pub fn snapshot_of(&self, s: &Session) -> ProjectSnapshotDto {
        let ack = self.prefs().scale_acknowledged.contains(&s.dir_name);
        snapshot(&s.dir_name, s.vault.revision(), s.vault.project(), ack)
    }

    /// 清空会话与所有含原文的缓存。
    pub fn lock_session(&self, guard: &mut Option<Session>) {
        *guard = None;
        lock(&self.pack_imports).take();
        lock(&self.bulk_imports).take();
        lock(&self.merge_previews).take();
        lock(&self.scans).clear();
        lock(&self.restores).clear();
        lock(&self.previews).clear();
        lock(&self.outputs).clear();
    }

    /// 在副本上验证后保存，业务冲突不会使会话失效。
    pub fn mutate_locked<T>(
        &self,
        guard: &mut Option<Session>,
        f: impl FnOnce(&mut Project) -> veildraft_core::Result<T>,
    ) -> CmdResult<(T, MutationResult)> {
        let s = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        let mut next = s.vault.project().clone();
        let value = f(&mut next)?;
        *s.vault.project_mut() = next;
        let cleanup_warning = self.save(guard)?;
        let s = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        Ok((
            value,
            MutationResult {
                snapshot: self.snapshot_of(s),
                cleanup_warning,
            },
        ))
    }

    /// 映射本保存。旧备份清理失败只是告警；其余失败一律锁定会话。
    pub fn save(&self, guard: &mut Option<Session>) -> CmdResult<Option<CommandError>> {
        let s = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        match s.vault.save() {
            Ok(()) => Ok(None),
            Err(CoreError::Cleanup) => Ok(Some(CommandError::new(Code::VaultCleanupWarn))),
            Err(e) => {
                self.lock_session(guard);
                Err(CommandError::from(e).detail("sessionLocked", true.into()))
            }
        }
    }

    pub fn remember_output(&self, path: &Path) {
        lock(&self.outputs).insert(path.to_owned());
    }
}

/// 只用于本机界面偏好：同目录临时文件后改名。
pub fn write_replace(path: &Path, data: &[u8]) -> CmdResult<()> {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| CommandError::new(Code::InvalidInput))?,
    )?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_names_are_single_safe_components() {
        for ok in ["并购项目", "project-1", "2026 尽调"] {
            assert!(valid_dir_name(ok), "{ok}");
        }
        for bad in [
            "", " ", ".", "..", ".hidden", "a/b", "a\\b", "x:y", " lead", "trail.", "a\u{0}b",
        ] {
            assert!(!valid_dir_name(bad), "{bad:?}");
        }
    }
}
