use super::*;
use crate::{
    model::GlobalRules,
    remember::{Scope, system},
    storage,
};
use age::pq::Identity;
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Host {
    host_id: String,
}

fn host(data: &Path, create: bool) -> Result<String> {
    storage::check_directory(data)?;
    let path = data.join("host-id.json");
    if !storage::check_optional_file(&path)? && create {
        let h = Host {
            host_id: hex(model::random_id()?),
        };
        storage::write_new(&path, &encode(&h)?)?;
    }
    let h: Host = decode(&storage::read_file(&path)?)?;
    if !valid_id(&h.host_id) {
        return Err(Error::Invalid);
    }
    Ok(h.host_id)
}

// age 原生 PQ 身份封装独立的 32 字节随机私钥。只交由系统账号保存。
fn key(scope: Scope, dir: &Path, id: &str, create: bool) -> Result<Identity> {
    match system::load(scope, dir, id) {
        Ok(bytes) => std::str::from_utf8(&bytes)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(Error::Credentials),
        Err(_) if create => {
            let identity = Identity::generate();
            system::save(
                scope,
                dir,
                id,
                identity.to_string().expose_secret().as_bytes(),
            )
            .map_err(|_| Error::Credentials)?;
            Ok(identity)
        }
        Err(_) => Err(Error::Credentials),
    }
}
fn seal(id: &Identity, plain: &[u8]) -> Result<Vec<u8>> {
    vault::encrypted(plain, &[&id.to_public()])
}
fn open(id: &Identity, path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    age::decrypt(id, &storage::read_file(path)?)
        .map(Zeroizing::new)
        .map_err(|_| Error::Crypto)
}

pub fn save_rules(data: &Path, rules: &GlobalRules) -> Result<()> {
    Project::new("词表".into())?.apply_rules(rules)?;
    let path = data.join("global-rules.age");
    let exists = storage::check_optional_file(&path)?;
    let id = key(Scope::Rules, data, &host(data, !exists)?, !exists)?;
    if exists {
        open(&id, &path)?;
    }
    storage::atomic_write(&path, &seal(&id, &encode(rules)?)?, exists)?;
    Ok(())
}

pub fn load_rules(data: &Path, migrate: bool) -> Result<GlobalRules> {
    storage::check_directory(data)?;
    let path = data.join("global-rules.age");
    let old = data.join("global-rules.json");
    let legacy = if storage::check_optional_file(&old)? {
        Some(decode::<GlobalRules>(&Zeroizing::new(storage::read_file(
            &old,
        )?))?)
    } else {
        None
    };
    let current = if storage::check_optional_file(&path)? {
        let id = key(Scope::Rules, data, &host(data, false)?, false)?;
        decode::<GlobalRules>(&open(&id, &path)?)?
    } else if let Some(rules) = &legacy {
        if migrate {
            save_rules(data, rules)?;
            // 确认系统密钥可重新读取、解密且词条完整后才允许移除明文。
            let id = key(Scope::Rules, data, &host(data, false)?, false)?;
            let verified: GlobalRules = decode(&open(&id, &path)?)?;
            if verified.allow != rules.allow || verified.block != rules.block {
                return Err(Error::Crypto);
            }
        }
        rules.clone()
    } else {
        return Ok(Default::default());
    };
    if let Some(previous) = legacy
        && migrate
    {
        if previous.allow != current.allow || previous.block != current.block {
            return Err(Error::conflict(crate::ConflictKind::Batch));
        }
        fs::remove_file(old)?;
    }
    Ok(current)
}

fn root(data: &Path, create: bool) -> Result<PathBuf> {
    storage::check_directory(data)?;
    let root = data.join("quick");
    if create {
        check_destination(data)?;
        if !root.try_exists()? {
            fs::create_dir(&root)?;
        }
    }
    storage::check_directory(&root)?;
    Ok(root)
}
pub fn check_destination(data: &Path) -> Result<()> {
    storage::check_directory(data)?;
    let real = data.canonicalize()?;
    if [std::env::temp_dir(), PathBuf::from("/tmp")]
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .any(|temp| real.starts_with(temp))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
fn directory(data: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err(Error::Invalid);
    }
    let dir = root(data, false)?.join(id);
    storage::check_directory(&dir)?;
    Ok(dir)
}
fn remove_after_key(dir: &Path) -> Result<()> {
    for name in ["payload.age", "meta.json"] {
        let path = dir.join(name);
        if storage::check_optional_file(&path)? {
            fs::remove_file(path)?;
        }
    }
    fs::remove_dir(dir)?;
    Ok(())
}
pub fn save_batch(data: &Path, p: &mut QuickBatchPayload) -> Result<()> {
    p.validate()?;
    if hex(p.project().batches()[0].id) != p.meta.batch_id {
        return Err(Error::Invalid);
    }
    let dir = root(data, true)?.join(&p.meta.batch_id);
    p.meta.host_id = host(data, true)?;
    fs::create_dir(&dir)?;
    let result = (|| -> Result<()> {
        let id = key(Scope::Batch, &dir, &p.meta.batch_id, true)?;
        storage::write_new(&dir.join("payload.age"), &seal(&id, &p.memory()?)?)?;
        storage::write_new(&dir.join("meta.json"), &encode(&p.meta)?)?;
        Ok(())
    })();
    if result.is_err()
        && (system::forget(Scope::Batch, &dir, &p.meta.batch_id).is_ok()
            || !dir.join("payload.age").exists())
    {
        let _ = remove_after_key(&dir);
    }
    result
}
pub fn mark_exported(data: &Path, meta: &Meta) -> Result<()> {
    let mut p = load_batch(data, meta)?;
    p.exported_key_file = true;
    let dir = directory(data, &meta.batch_id)?;
    let id = key(Scope::Batch, &dir, &meta.batch_id, false)?;
    storage::atomic_write(&dir.join("payload.age"), &seal(&id, &p.memory()?)?, true)?;
    Ok(())
}
pub fn load_batch(data: &Path, meta: &Meta) -> Result<QuickBatchPayload> {
    if meta.host_id != host(data, false)? {
        return Err(Error::Credentials);
    }
    let dir = directory(data, &meta.batch_id)?;
    let id = key(Scope::Batch, &dir, &meta.batch_id, false)?;
    let p = QuickBatchPayload::from_memory(&open(&id, &dir.join("payload.age"))?)?;
    if p.meta != *meta || hex(p.project().batches()[0].id) != meta.batch_id {
        return Err(Error::Invalid);
    }
    Ok(p)
}
pub fn list(data: &Path) -> Result<Vec<Meta>> {
    if !data.join("quick").try_exists()? {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for entry in fs::read_dir(root(data, false)?)? {
        let id = entry?.file_name().to_string_lossy().into_owned();
        let Ok(dir) = directory(data, &id) else {
            continue;
        };
        let Ok(bytes) = storage::read_file(&dir.join("meta.json")) else {
            continue;
        };
        let Ok(meta) = decode::<Meta>(&bytes) else {
            continue;
        };
        if meta.schema_version > 3 && meta.batch_id == id {
            return Err(Error::NewerVersion);
        }
        if matches!(meta.schema_version, 1..=3)
            && meta.batch_id == id
            && valid_code(&meta.short_code)
            && valid_id(&meta.host_id)
        {
            out.push(meta)
        }
    }
    Ok(out)
}
/// 不信任明文调度字段，先核对密文和本机身份，禁止误删跨机记录。
pub fn shred(data: &Path, meta: &Meta) -> Result<()> {
    load_batch(data, meta)?;
    let dir = directory(data, &meta.batch_id)?;
    system::forget(Scope::Batch, &dir, &meta.batch_id)?;
    remove_after_key(&dir).map_err(|_| Error::Cleanup)
}
pub fn purge(data: &Path, at: u64, policy: Retention, exit: bool) -> Result<usize> {
    let mut n = 0;
    for meta in list(data)? {
        if (meta.expired(at, policy)
            || exit && (policy == Retention::OnExit || meta.expires_at.is_none()))
            && let Ok(p) = load_batch(data, &meta)
            && (meta.expired(at, policy)
                || policy == Retention::OnExit
                || p.retention == Retention::OnExit)
        {
            shred(data, &meta)?;
            n += 1;
        }
    }
    Ok(n)
}

fn pack_path(root: &Path, id: &str) -> Result<PathBuf> {
    storage::check_directory(root)?;
    if !valid_id(id) {
        return Err(Error::Invalid);
    }
    Ok(root.join(format!("{id}.age")))
}

/// Re-encrypt a validated handover without creating a writable vault.
pub fn save_readonly(root: &Path, pack: &vault::InspectedPack, replace: bool) -> Result<()> {
    let (_, project) = pack.decode()?;
    let path = pack_path(root, &hex(project.id()))?;
    let exists = storage::check_optional_file(&path)?;
    let identity = key(Scope::Rules, root, "readonly-packs", !exists)?;
    if exists {
        open(&identity, &path)?;
    }
    storage::atomic_write(&path, &seal(&identity, &pack.0)?, replace)?;
    Ok(())
}
pub fn load_readonly(root: &Path, id: &str) -> Result<(vault::ProjectHandoverPackage, Project)> {
    let path = pack_path(root, id)?;
    let identity = key(Scope::Rules, root, "readonly-packs", false)?;
    let decoded = vault::InspectedPack(open(&identity, &path)?).decode()?;
    if hex(decoded.1.id()) != id {
        return Err(Error::Invalid);
    }
    Ok(decoded)
}
