use super::*;
use crate::{
    doc::{sha2_of, target_path},
    dto::hex,
    state::{Progress, ProgressDto, valid_dir_name},
};
use serde_json::{Value, json};
use std::io::Read;
use tauri::ipc::Channel;
use veildraft_core::{
    folder, storage,
    vault::{InspectedPack, MAX_PACK},
};

pub struct PackImportSession {
    id: String,
    pack: InspectedPack,
    password: SecretString,
    conflict: Option<String>,
}
#[derive(Deserialize)]
enum PasswordMode {
    DedicatedPassphrase,
    ReuseMasterPassword,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPack {
    task_id: String,
    password_mode: PasswordMode,
    password: SecretField,
    output_dir: String,
    auto_suffix_on_exists: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectPack {
    task_id: String,
    path: String,
    password: SecretField,
}
#[derive(Deserialize, Serialize, PartialEq)]
enum Strategy {
    CreateNew,
    OverwriteExisting,
}
#[derive(Deserialize)]
enum LocalMode {
    ReusePackPassword,
    SetNewPassword,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPack {
    pack_session_id: String,
    conflict_strategy: Strategy,
    target_dir_name: String,
    target_project_name: Option<String>,
    local_password_mode: Option<LocalMode>,
    local_password: Option<SecretField>,
    remember_mode: Option<RememberMode>,
    confirm_overwrite: Option<bool>,
    existing_project_password: Option<SecretField>,
}
fn decode_error(e: veildraft_core::Error) -> CommandError {
    match e {
        veildraft_core::Error::NewerVersion => e.into(),
        _ => invalid(),
    }
}
fn invalid() -> CommandError {
    CommandError::new(Code::PackInvalid)
}
pub fn export_pack(
    state: &AppState,
    r: ExportPack,
    ch: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    let mut progress = Progress::new(state, &r.task_id, ch);
    let guard = lock(&state.session);
    let active = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let pass = r.password.0;
    reject_recovery_as_password(pass.expose_secret())?;
    let dir = folder::directory(Path::new(&r.output_dir))
        .map_err(|_| CommandError::new(Code::InvalidInput))?;
    let path = target_path(
        &dir,
        &active.dir_name,
        "交接",
        "veildraft-pack",
        r.auto_suffix_on_exists.unwrap_or(true),
        &Default::default(),
    )?;
    progress.send("PackingProject", 0, 1, "正在加密项目交接包", true);
    if matches!(r.password_mode, PasswordMode::ReuseMasterPassword) {
        active.vault.verify_master(pass.clone())?
    }
    progress.check()?;
    let time = veildraft_core::quick::now();
    let bytes = active
        .vault
        .export_pack(&active.dir_name, env!("CARGO_PKG_VERSION"), time, pass)
        .map_err(|e| match e {
            veildraft_core::Error::Invalid => invalid(),
            _ => e.into(),
        })?;
    progress.check()?;
    storage::write_new(&path, &bytes)?;
    state.remember_output(&path);
    let p = active.vault.project();
    progress.send("PackingProject", 1, 1, "已写出加密交接包", false);
    Ok(
        json!({"outputPath":path,"fileName":path.file_name().and_then(|s|s.to_str()),"sizeBytes":bytes.len(),"sha256":hex(&sha2_of(&bytes)),"exportedAt":time,"entityCount":p.entities().len(),"batchCount":p.batches().len()}),
    )
}
pub fn inspect_pack(
    state: &AppState,
    r: InspectPack,
    ch: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    let mut progress = Progress::new(state, &r.task_id, ch);
    let active = lock(&state.session);
    let mut slot = lock(&state.pack_imports);
    slot.take();
    let password = r.password.0;
    reject_recovery_as_password(password.expose_secret())?;
    let path = folder::checked(Path::new(&r.path)).map_err(|_| invalid())?;
    let m = fs::symlink_metadata(&path)?;
    if path.extension().is_none_or(|s| s != "veildraft-pack") || !m.is_file() || m.len() > MAX_PACK
    {
        return Err(invalid());
    }
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(MAX_PACK + 1)
        .read_to_end(&mut bytes)?;
    progress.send("UnpackingProject", 0, 1, "正在验证交接包", true);
    progress.check()?;
    let pack = InspectedPack::open(&bytes, password.clone()).map_err(|e| match e {
        veildraft_core::Error::Crypto => e.into(),
        _ => invalid(),
    })?;
    let (pkg, p) = pack.decode().map_err(decode_error)?;
    let name = pkg.source_dir_name;
    if !valid_dir_name(&name) {
        return Err(invalid());
    }
    let base = state.data_dir()?.join("projects");
    if base.try_exists()? {
        folder::directory(&base)?;
    }
    let exists = |s: &str| fs::symlink_metadata(base.join(s)).is_ok();
    let conflict = exists(&name).then(|| name.clone());
    let is_active = conflict.is_some() && active.as_ref().is_some_and(|s| s.dir_name == name);
    let mut suggested = name.clone();
    if conflict.is_some() {
        let prefix: String = name.chars().take(70).collect();
        suggested = (1..10000)
            .map(|n| {
                if n == 1 {
                    format!("{prefix}_导入")
                } else {
                    format!("{prefix}_导入_{n}")
                }
            })
            .find(|s| !exists(s))
            .ok_or_else(|| CommandError::new(Code::Conflict))?;
    }
    let id = InspectedPack::session_id()?;
    let count = p.entities().iter().filter(|e| e.active).count();
    let out = json!({"packSessionId":id,"projectId":hex(&p.id()),"projectName":p.name(),"sourceDirName":name,"suggestedNewDirName":suggested,"sourceRevision":pkg.source_revision,"exportedAt":pkg.exported_at,"exportedByAppVersion":pkg.app_version,"entityCount":p.entities().len(),"activeEntityCount":count,"retiredEntityCount":p.entities().len()-count,"batchCount":p.batches().len(),"conflictKind":if is_active{"SameActiveProject"}else if conflict.is_some(){"DirNameExists"}else{"None"},"conflictingDirName":conflict,"conflictingProjectIsActive":is_active});
    progress.check()?;
    *slot = Some(PackImportSession {
        id,
        pack,
        password,
        conflict,
    });
    progress.send("UnpackingProject", 1, 1, "交接包核验通过", false);
    Ok(out)
}
pub fn import_pack(state: &AppState, r: ImportPack) -> CmdResult<Value> {
    // 与锁定及退出保持相同锁序。调用 lock_session/save 前释放预检锁。
    let mut quick = lock(&state.quick);
    let mut guard = lock(&state.session);
    let slot = lock(&state.pack_imports);
    let s = slot
        .as_ref()
        .filter(|s| s.id == r.pack_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    let name = r.target_dir_name;
    let path = state.project_path(&name)?;
    folder::directory(path.parent().ok_or(veildraft_core::Error::Invalid)?)?;
    let (_, p) = s.pack.decode().map_err(decode_error)?;
    let mut out = json!({"appliedStrategy":r.conflict_strategy,"rememberSaved":false});
    match r.conflict_strategy {
        Strategy::CreateNew => {
            if fs::symlink_metadata(&path).is_ok() {
                return Err(CommandError::new(Code::Conflict));
            }
            let pass = match r
                .local_password_mode
                .ok_or(veildraft_core::Error::Invalid)?
            {
                LocalMode::ReusePackPassword => s.password.clone(),
                LocalMode::SetNewPassword => {
                    r.local_password.ok_or(veildraft_core::Error::Invalid)?.0
                }
            };
            reject_recovery_as_password(pass.expose_secret())?;
            let (vault, code) = Vault::create(
                &path,
                p.imported_as(r.target_project_name, None)?,
                pass.clone(),
            )?;
            out["recoveryCode"] = json!(SecretField(code));
            if r.remember_mode == Some(RememberMode::PersonalDevice) {
                let warning = remember(state, &name, &path, pass);
                out["rememberSaved"] = json!(warning.is_none());
                out["rememberWarning"] = json!(warning);
            }
            drop(slot);
            state.lock_session(&mut guard);
            *guard = Some(Session {
                dir_name: name,
                path,
                vault,
            });
        }
        Strategy::OverwriteExisting => {
            let auth = || CommandError::new(Code::PackAuth);
            if r.confirm_overwrite != Some(true) || s.conflict.as_ref() != Some(&name) {
                return Err(auth());
            }
            folder::directory(&path)?;
            let vault = if guard.as_ref().is_some_and(|a| a.dir_name == name) {
                let local = guard.as_ref().ok_or_else(auth)?;
                let new = p.imported_as(r.target_project_name, Some(local.vault.project()))?;
                let mut v = guard.take().ok_or_else(auth)?.vault;
                *v.project_mut() = new;
                v
            } else {
                let pass = r.existing_project_password.ok_or_else(auth)?.0;
                let mut v = Vault::open(&path, pass)?;
                *v.project_mut() = p.imported_as(r.target_project_name, Some(v.project()))?;
                v
            };
            drop(slot);
            state.lock_session(&mut guard);
            *guard = Some(Session {
                dir_name: name,
                path,
                vault,
            });
            quick.clear_views();
            out["cleanupWarning"] = json!(state.save(&mut guard)?);
        }
    }
    quick.clear_views();
    out["snapshot"] =
        json!(state.snapshot_of(guard.as_ref().ok_or(veildraft_core::Error::Invalid)?));
    Ok(out)
}
