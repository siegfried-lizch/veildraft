//! 组 A/B/C：启动信息、项目与映射本、实体与全局规则。只透传 veildraft-core。
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::UNIX_EPOCH};
use veildraft_core::{
    model::{Form, GlobalRules, Project},
    remember::Remember,
    vault::{ExposeSecret, SecretString, Vault},
};

use crate::{
    dto::{FormDto, GlobalRulesDto, KindDto, MutationResult, ProjectSnapshotDto, unhex},
    error::{CmdResult, Code, CommandError},
    state::{AppState, Session, StorageMode, lock},
};

// ---------- 组 A ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveProject {
    pub dir_name: String,
    pub name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapDto {
    pub app_version: &'static str,
    pub self_check_passed: bool,
    pub storage_mode: StorageMode,
    pub data_dir_display: Option<String>,
    pub portable_error: Option<CommandError>,
    pub remember_supported: bool,
    pub active_project: Option<ActiveProject>,
    pub offline_only: bool,
    #[serde(flatten)]
    pub extension: serde_json::Value,
}

/// `fresh` 为重新检测到的启动状态：仅在原状态有阻断错误时替换，已可用的目录不会被切换。
pub fn app_get_bootstrap(state: &AppState, fresh: Option<crate::state::Boot>) -> BootstrapDto {
    let session = lock(&state.session);
    let mut boot = lock(&state.boot);
    if let Some(f) = fresh
        && (boot.data.is_err() || !boot.self_check)
    {
        *boot = f;
    }
    let active = session.as_ref().map(|s| ActiveProject {
        dir_name: s.dir_name.clone(),
        name: s.vault.project().name().into(),
    });
    let mut dto = BootstrapDto {
        extension: serde_json::Value::Null,
        app_version: env!("CARGO_PKG_VERSION"),
        self_check_passed: boot.self_check,
        storage_mode: boot.mode,
        data_dir_display: boot.data.as_ref().ok().map(|p| p.display().to_string()),
        portable_error: boot.data.as_ref().err().cloned(),
        remember_supported: cfg!(any(target_os = "macos", windows)),
        active_project: active,
        offline_only: true,
    };
    drop(boot);
    drop(session);
    dto.extension = crate::settings::bootstrap(state);
    dto
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticesDto {
    pub license_text: &'static str,
    pub third_party_notices_text: &'static str,
}

pub fn app_read_notices() -> NoticesDto {
    NoticesDto {
        license_text: include_str!("../../../../LICENSE"),
        third_party_notices_text: include_str!("../../../../THIRD_PARTY_NOTICES"),
    }
}

// ---------- 组 B ----------

fn reject_recovery_as_password(password: &str) -> CmdResult<()> {
    if password.trim().is_empty() {
        return Err(CommandError::with(
            Code::InvalidInput,
            "请设置主口令",
            "请设置主口令，不能只输入空格。",
        ));
    }
    if password
        .trim_start()
        .to_ascii_uppercase()
        .starts_with("AGE-SECRET-KEY-")
    {
        return Err(CommandError::with(
            Code::InvalidInput,
            "这里请设置主口令",
            "这里请设置日常使用的主口令，不要把恢复码填作主口令。",
        ));
    }
    Ok(())
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum RememberMode {
    Disabled,
    PersonalDevice,
}

pub struct SecretField(pub SecretString);
impl<'de> Deserialize<'de> for SecretField {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(|s| Self(s.into()))
    }
}
impl Serialize for SecretField {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0.expose_secret())
    }
}

/// 不派生 Debug，防止口令被意外格式化进日志。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultCreateRequest {
    pub dir_name: String,
    pub name: String,
    pub password: SecretField,
    pub remember_mode: RememberMode,
    pub apply_global_rules: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultCreateResponse {
    pub snapshot: ProjectSnapshotDto,
    pub recovery_code: SecretField,
    pub remember_saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_warning: Option<CommandError>,
}

fn remember(
    state: &AppState,
    dir_name: &str,
    path: &Path,
    pass: SecretString,
) -> Option<CommandError> {
    match Remember::PersonalDevice.save(path, pass) {
        Ok(()) => state
            .update_prefs(|p| {
                p.remembered.insert(dir_name.into());
            })
            .err(),
        Err(e) => Some(e.into()),
    }
}

fn open_session(state: &AppState, dir_name: &str, path: &Path, vault: Vault) -> ProjectSnapshotDto {
    let mut guard = lock(&state.session);
    state.lock_session(&mut guard);
    let session = Session {
        dir_name: dir_name.into(),
        path: path.into(),
        vault,
    };
    let snap = state.snapshot_of(&session);
    *guard = Some(session);
    snap
}

pub fn vault_create(state: &AppState, req: VaultCreateRequest) -> CmdResult<VaultCreateResponse> {
    let mut quick = lock(&state.quick);
    let output = create_from(state, req, None)?;
    quick.clear_views();
    Ok(output)
}
pub fn create_from(
    state: &AppState,
    req: VaultCreateRequest,
    source: Option<&veildraft_core::quick::QuickBatchPayload>,
) -> CmdResult<VaultCreateResponse> {
    let pass = req.password.0;
    reject_recovery_as_password(pass.expose_secret())?;
    let path = state.project_path(&req.dir_name)?;
    if fs::symlink_metadata(&path).is_ok() {
        return Err(CommandError::with(
            Code::Conflict,
            "项目文件夹名称已被占用",
            "数据目录里已有同名文件夹，请换一个项目文件夹名称后再创建。",
        ));
    }
    let mut project = match source {
        Some(p) => p.convert(req.name)?,
        None => Project::new(req.name)?,
    };
    if req.apply_global_rules {
        let rules: GlobalRules = read_global_rules(state)?.into();
        if !rules.allow.is_empty() || !rules.block.is_empty() {
            project.apply_rules(&rules)?;
        }
    }
    let (vault, recovery) = Vault::create(&path, project, pass.clone())?;
    let (remember_saved, remember_warning) = if req.remember_mode == RememberMode::PersonalDevice {
        let w = remember(state, &req.dir_name, &path, pass);
        (w.is_none(), w)
    } else {
        (false, None)
    };
    let snapshot = open_session(state, &req.dir_name, &path, vault);
    Ok(VaultCreateResponse {
        snapshot,
        // 只此一次交给界面；壳层不保留副本。
        recovery_code: SecretField(recovery),
        remember_saved,
        remember_warning,
    })
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all_fields = "camelCase")]
pub enum VaultUnlockRequest {
    Password {
        dir_name: String,
        password: SecretField,
        #[serde(default)]
        remember_on_personal_device: bool,
    },
    RecoveryCode {
        dir_name: String,
        recovery_code: SecretField,
    },
    Remembered {
        dir_name: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultUnlockResponse {
    pub snapshot: ProjectSnapshotDto,
    pub unlocked_by: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_warning: Option<CommandError>,
}

fn unlock_error(e: veildraft_core::Error, method: &str) -> CommandError {
    use veildraft_core::Error as E;
    match e {
        E::Crypto => CommandError::with(
            Code::CryptoUnlockFailed,
            "口令不正确或加密文件损坏",
            if method == "RecoveryCode" {
                "恢复码不正确，或该项目加密文件已损坏。请核对是否完整粘贴了以 AGE-SECRET-KEY- 开头的整串恢复码。"
            } else {
                "口令不正确，或该项目加密文件已损坏。请核对大小写与输入法后重试；若忘记主口令，可切换到「纸面恢复码解锁」。"
            },
        ),
        E::Credentials => CommandError::with(
            Code::CredentialsUnavailable,
            "无法使用本机记住的口令",
            "本机记住的口令已失效或无法读取，请手动输入主口令重新解锁。",
        ),
        E::Io(_) | E::Invalid => CommandError::with(
            Code::IoFailed,
            "项目文件不完整或路径异常",
            "项目文件不完整或路径异常，无法打开。如近期误删过文件，可查看「恢复指南」。",
        ),
        other => other.into(),
    }
}

pub fn vault_unlock(state: &AppState, req: VaultUnlockRequest) -> CmdResult<VaultUnlockResponse> {
    let (dir_name, method) = match &req {
        VaultUnlockRequest::Password { dir_name, .. } => (dir_name.clone(), "Password"),
        VaultUnlockRequest::RecoveryCode { dir_name, .. } => (dir_name.clone(), "RecoveryCode"),
        VaultUnlockRequest::Remembered { dir_name } => (dir_name.clone(), "Remembered"),
    };
    let path = state.project_path(&dir_name)?;
    let mut warning = None;
    let vault = match req {
        VaultUnlockRequest::Password {
            password,
            remember_on_personal_device,
            ..
        } => {
            let pass = password.0;
            reject_recovery_as_password(pass.expose_secret())?;
            let vault = Vault::open(&path, pass.clone()).map_err(|e| unlock_error(e, method))?;
            if remember_on_personal_device {
                warning = remember(state, &dir_name, &path, pass);
            }
            vault
        }
        VaultUnlockRequest::RecoveryCode { recovery_code, .. } => {
            Vault::recover(&path, recovery_code.0).map_err(|e| unlock_error(e, method))?
        }
        VaultUnlockRequest::Remembered { .. } => Remember::PersonalDevice
            .open(&path)
            .map_err(|e| unlock_error(e, method))?,
    };
    let mut quick = lock(&state.quick);
    quick.clear_views();
    Ok(VaultUnlockResponse {
        snapshot: open_session(state, &dir_name, &path, vault),
        unlocked_by: method,
        remember_warning: warning,
    })
}

pub fn vault_lock(state: &AppState) {
    let mut quick = lock(&state.quick);
    quick.clear_views();
    let mut guard = lock(&state.session);
    state.lock_session(&mut guard);
}

pub fn vault_get_snapshot(state: &AppState) -> CmdResult<ProjectSnapshotDto> {
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    if let Some(scan) = lock(&state.scans).values().find(|s| s.staging) {
        return Ok(pending(state, s, scan.plan.project()).snapshot);
    }
    Ok(state.snapshot_of(s))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectListItemDto {
    pub dir_name: String,
    pub updated_at: u64,
    pub has_master_key: bool,
    pub has_project_file: bool,
    pub has_remembered_password: bool,
    pub is_active: bool,
}

fn modified(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

pub fn vault_list_projects(state: &AppState) -> CmdResult<Vec<ProjectListItemDto>> {
    let root = state.projects_dir()?;
    let prefs = state.prefs();
    let active = lock(&state.session).as_ref().map(|s| s.dir_name.clone());
    let mut items = vec![];
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !meta.is_dir() || meta.is_symlink() || name.starts_with('.') {
            continue;
        }
        let p = entry.path();
        let project = modified(&p.join("project.age"));
        let remembered = if cfg!(windows) {
            modified(&p.join("password.dpapi")).is_some()
        } else {
            prefs.remembered.contains(&name)
        };
        items.push(ProjectListItemDto {
            updated_at: project.unwrap_or(0),
            has_master_key: modified(&p.join("master.age")).is_some(),
            has_project_file: project.is_some(),
            has_remembered_password: remembered,
            is_active: active.as_deref() == Some(name.as_str()),
            dir_name: name,
        });
    }
    items.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(a.dir_name.cmp(&b.dir_name))
    });
    Ok(items)
}

pub fn vault_forget_remembered(state: &AppState, dir_name: &str) -> CmdResult<()> {
    let path = state.project_path(dir_name)?;
    Remember::forget(&path).map_err(|e| unlock_error(e, "Remembered"))?;
    state.update_prefs(|p| {
        p.remembered.remove(dir_name);
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryBackupDto {
    pub file_name: String,
    pub revision: u64,
    pub size_bytes: u64,
    pub modified_at: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultHistoryResponse {
    pub dir_name: String,
    pub current_revision: u64,
    pub max_keep: u8,
    pub backups: Vec<HistoryBackupDto>,
}

pub fn vault_list_history(
    state: &AppState,
    dir_name: Option<String>,
) -> CmdResult<VaultHistoryResponse> {
    let (dir_name, current) = {
        let guard = lock(&state.session);
        match (dir_name, guard.as_ref()) {
            (Some(d), s) => {
                let rev = s
                    .filter(|s| s.dir_name == d)
                    .map(|s| s.vault.revision())
                    .unwrap_or(0);
                (d, rev)
            }
            (None, Some(s)) => (s.dir_name.clone(), s.vault.revision()),
            (None, None) => return Err(CommandError::new(Code::ProjectLocked)),
        }
    };
    let path = state.project_path(&dir_name)?;
    let mut backups = vec![];
    for entry in fs::read_dir(&path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rev) = name
            .strip_prefix("history-")
            .and_then(|s| s.strip_suffix(".age"))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            continue;
        };
        let meta = fs::symlink_metadata(entry.path())?;
        if !meta.is_file() {
            continue;
        }
        backups.push(HistoryBackupDto {
            file_name: name,
            revision: rev,
            size_bytes: meta.len(),
            modified_at: modified(&entry.path()).unwrap_or(0),
        });
    }
    backups.sort_by_key(|a| std::cmp::Reverse(a.revision));
    Ok(VaultHistoryResponse {
        dir_name,
        current_revision: current,
        max_keep: 10,
        backups,
    })
}

pub fn vault_acknowledge_scale_warning(state: &AppState) -> CmdResult<()> {
    let dir = lock(&state.session)
        .as_ref()
        .map(|s| s.dir_name.clone())
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    state.update_prefs(|p| {
        p.scale_acknowledged.insert(dir);
    })
}

// ---------- 组 C ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasInput {
    pub form: FormDto,
    pub original: String,
}

fn aliases(items: Vec<AliasInput>) -> CmdResult<Vec<(Form, String)>> {
    items
        .into_iter()
        .map(|a| {
            if a.form == FormDto::Full {
                Err(CommandError::new(Code::InvalidInput))
            } else {
                Ok((a.form.into(), a.original))
            }
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityAddRequest {
    pub kind: KindDto,
    pub full: String,
    #[serde(default)]
    pub aliases: Vec<AliasInput>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityAddResponse {
    #[serde(flatten)]
    pub result: MutationResult,
    pub entity_id: String,
}

pub fn entity_add(state: &AppState, req: EntityAddRequest) -> CmdResult<EntityAddResponse> {
    let items = aliases(req.aliases)?;
    let (id, result) = edit_entity(state, |p| p.add(req.kind.into(), req.full, items))?;
    Ok(EntityAddResponse {
        result,
        entity_id: crate::dto::hex(&id),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityAddAliasesRequest {
    pub entity_id: String,
    pub aliases: Vec<AliasInput>,
}

pub fn entity_add_aliases(
    state: &AppState,
    req: EntityAddAliasesRequest,
) -> CmdResult<MutationResult> {
    let id = unhex::<16>(&req.entity_id)?;
    let items = aliases(req.aliases)?;
    Ok(edit_entity(state, |p| p.add_aliases(id, items))?.1)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityConfirmRequest {
    pub entity_id: String,
    pub original: String,
}

pub fn entity_confirm_alias(
    state: &AppState,
    req: EntityConfirmRequest,
) -> CmdResult<MutationResult> {
    let id = unhex::<16>(&req.entity_id)?;
    Ok(edit_entity(state, |p| p.confirm(id, &req.original))?.1)
}

pub fn entity_retire(state: &AppState, entity_id: &str) -> CmdResult<MutationResult> {
    let id = unhex::<16>(entity_id)?;
    edit_entity(state, |p| p.retire(id)).map(|r| r.1)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityMergeRequest {
    pub source_entity_id: String,
    pub target_entity_id: String,
    pub target_form: FormDto,
}

/// 停用源实体，再把它的可替换写法挂到目标实体下；单次保存。
pub fn entity_merge(state: &AppState, req: EntityMergeRequest) -> CmdResult<MutationResult> {
    let source = unhex::<16>(&req.source_entity_id)?;
    let target = unhex::<16>(&req.target_entity_id)?;
    if source == target || matches!(req.target_form, FormDto::Full | FormDto::Role) {
        return Err(CommandError::new(Code::InvalidInput));
    }
    let form: Form = req.target_form.into();
    Ok(edit_entity(state, |p| p.merge_entities(source, target, form))?.1)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterDetectedRequest {
    pub scan_session_id: Option<String>,
    pub text: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterDetectedResponse {
    #[serde(flatten)]
    pub result: MutationResult,
    pub new_entity_ids: Vec<String>,
    /// 旧版兼容字段，冲突由结构化 CommandError 立即返回。
    pub conflicts: usize,
}

/// 契约增补：把本次识别结果登记为实体卡（短简称保持待确认），供第 2 步核对。
pub fn entity_register_detected(
    state: &AppState,
    req: RegisterDetectedRequest,
) -> CmdResult<RegisterDetectedResponse> {
    let mut guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let before = s
        .vault
        .project()
        .entities()
        .iter()
        .map(|e| e.id)
        .collect::<Vec<_>>();
    let added = |p: &Project| {
        p.entities()
            .iter()
            .filter(|e| !before.contains(&e.id))
            .map(|e| crate::dto::hex(&e.id))
            .collect()
    };
    let (ids, result) = match (req.scan_session_id, req.text) {
        (Some(id), None) => {
            let mut scans = lock(&state.scans);
            let scan = scans
                .get_mut(&id)
                .ok_or_else(|| CommandError::new(Code::Expired))?;
            scan.staging = true;
            (
                added(scan.plan.project()),
                pending(state, s, scan.plan.project()),
            )
        }
        (None, Some(t)) => state.mutate_locked(&mut guard, |p| {
            p.register_detected(&t)?;
            Ok(added(p))
        })?,
        _ => return Err(CommandError::new(Code::InvalidInput)),
    };
    Ok(RegisterDetectedResponse {
        result,
        new_entity_ids: ids,
        conflicts: 0,
    })
}

fn pending(state: &AppState, s: &Session, p: &Project) -> MutationResult {
    MutationResult {
        snapshot: crate::dto::snapshot(
            &s.dir_name,
            s.vault.revision(),
            p,
            state.prefs().scale_acknowledged.contains(&s.dir_name),
        ),
        cleanup_warning: None,
    }
}
/// 兼容 的先登记再改词。词表管理在没有待核对扫描时仍即时持久化。
fn edit_entity<T>(
    state: &AppState,
    f: impl FnOnce(&mut Project) -> veildraft_core::Result<T>,
) -> CmdResult<(T, MutationResult)> {
    let mut guard = lock(&state.session);
    let mut scans = lock(&state.scans);
    if let Some((key, scan)) = scans.iter_mut().find(|(_, v)| v.staging) {
        let s = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        let value = scan.plan.mutate(f)?;
        scan.reset_review();
        scan.refresh();
        lock(&state.previews).remove(key);
        return Ok((value, pending(state, s, scan.plan.project())));
    }
    drop(scans);
    let result = state.mutate_locked(&mut guard, f)?;
    if let Some(s) = guard.as_ref() {
        let mut scans = lock(&state.scans);
        scans.retain(|_, scan| scan.plan.can_rebase(s.vault.project()));
        for scan in scans.values_mut() {
            scan.plan.rebase(s.vault.project())?;
            scan.refresh();
            scan.reset_review();
        }
    }
    Ok(result)
}

pub fn read_global_rules(state: &AppState) -> CmdResult<GlobalRulesDto> {
    read_locked(state, &lock(&state.rules))
}
pub fn read_locked(
    state: &AppState,
    overlay: &Option<zeroize::Zeroizing<Vec<u8>>>,
) -> CmdResult<GlobalRulesDto> {
    let memory = state.checked_prefs()?.quick_settings.memory_only_mode;
    if memory && let Some(bytes) = overlay {
        return serde_json::from_slice(bytes).map_err(|_| CommandError::new(Code::Internal));
    }
    match veildraft_core::quick::load_rules(&state.data_dir()?, !memory) {
        Ok(r) => Ok((&r).into()),
        Err(veildraft_core::Error::Credentials) if memory => Ok(GlobalRulesDto::default()),
        Err(e) => Err(e.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesSaveRequest {
    pub rules: GlobalRulesDto,
    pub apply_to_active_project: bool,
    #[serde(default)]
    pub project_only: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesSaveResponse {
    pub rules: GlobalRulesDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ProjectSnapshotDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_warning: Option<CommandError>,
}

pub fn rules_save_and_apply(
    state: &AppState,
    req: RulesSaveRequest,
) -> CmdResult<RulesSaveResponse> {
    save_locked(state, req, &mut lock(&state.rules))
}
pub fn save_locked(
    state: &AppState,
    req: RulesSaveRequest,
    overlay: &mut Option<zeroize::Zeroizing<Vec<u8>>>,
) -> CmdResult<RulesSaveResponse> {
    let rules: GlobalRules = req.rules.into();
    Project::new("规则校验".into())?.apply_rules(&rules)?;
    let dto = GlobalRulesDto::from(&rules);
    if req.project_only && !req.apply_to_active_project {
        return Err(CommandError::new(Code::InvalidInput));
    }
    if !req.project_only {
        read_locked(state, overlay)?;
    }
    let mut guard = lock(&state.session);
    let mutation = if req.apply_to_active_project {
        Some(
            state
                .mutate_locked(&mut guard, |p| p.apply_rules(&rules))?
                .1,
        )
    } else {
        None
    };
    if !req.project_only {
        if state.checked_prefs()?.quick_settings.memory_only_mode {
            *overlay = Some(zeroize::Zeroizing::new(
                serde_json::to_vec(&dto).map_err(|_| CommandError::new(Code::Internal))?,
            ));
        } else if let Err(e) = veildraft_core::quick::save_rules(&state.data_dir()?, &rules) {
            if mutation.is_some() {
                state.lock_session(&mut guard);
                return Err(CommandError::from(e).detail("sessionLocked", true.into()));
            }
            return Err(e.into());
        }
    }
    Ok(RulesSaveResponse {
        rules: dto,
        cleanup_warning: mutation.as_ref().and_then(|m| m.cleanup_warning.clone()),
        snapshot: mutation.map(|m| m.snapshot),
    })
}
mod pack;
pub use pack::*;
