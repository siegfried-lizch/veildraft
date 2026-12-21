//! 两个独立的标准 age 文件。主身份只在创建与口令解锁时短暂存在。
//! 仅保留两个公钥用于后续写入，恢复路径不依赖主身份文件。
use crate::{
    Error, Result,
    model::{Id, Project, State},
    storage,
};
pub use age::secrecy::{ExposeSecret, SecretString};
use age::{pq, scrypt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const CURRENT: &str = "project.age";
const MASTER: &str = "master.age";
const HISTORY: u64 = 10;
pub(crate) const WORK_FACTOR: u8 = 18;

/// 先只读版本头，未来版本即使带未知字段也应提示升级，不能误报口令错误。
pub(crate) fn check_version(bytes: &[u8]) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Header {
        schema: Option<u64>,
        pack_version: Option<u64>,
        meta: Option<QuickHeader>,
    }
    #[derive(Deserialize)]
    struct QuickHeader {
        #[serde(rename = "schemaVersion")]
        version: u64,
    }
    let h: Header = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
    if h.schema.is_some_and(|v| v > 6)
        || h.pack_version.is_some_and(|v| v > 3)
        || h.meta.is_some_and(|m| m.version > 3)
    {
        return Err(Error::NewerVersion);
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Contents {
    schema: u32,
    revision: u64,
    primary: String,
    recovery: String,
    history: Vec<[u8; 32]>,
    project: State,
}

pub struct Vault {
    directory: PathBuf,
    primary: pq::Recipient,
    recovery: pq::Recipient,
    revision: u64,
    digest: [u8; 32],
    history: Vec<[u8; 32]>,
    project_id: Id,
    project: Project,
}

pub(crate) fn encrypted(plain: &[u8], recipients: &[&dyn age::Recipient]) -> Result<Vec<u8>> {
    let encryptor =
        age::Encryptor::with_recipients(recipients.iter().copied()).map_err(|_| Error::Crypto)?;
    let mut output = encryptor.wrap_output(Vec::new())?;
    output.write_all(plain)?;
    Ok(output.finish()?)
}

fn parse_key(value: &str) -> Result<pq::Identity> {
    value.trim().parse().map_err(|_| Error::Crypto)
}

fn unlock(bytes: &[u8], password: SecretString) -> Result<pq::Identity> {
    let mut key = scrypt::Identity::new(password);
    key.set_max_work_factor(WORK_FACTOR);
    let secret = Zeroizing::new(age::decrypt(&key, bytes).map_err(|_| Error::Crypto)?);
    parse_key(std::str::from_utf8(&secret).map_err(|_| Error::Crypto)?)
}

impl Vault {
    /// 在新目录中创建。调用方只接收一次恢复码，须立即交给用户。
    pub fn create(
        directory: &Path,
        project: Project,
        password: SecretString,
    ) -> Result<(Self, SecretString)> {
        if password.expose_secret().trim().is_empty() {
            return Err(Error::Invalid);
        }
        project.validate()?;
        let primary = pq::Identity::generate();
        let recovery = pq::Identity::generate();
        let mut recipient = scrypt::Recipient::new(password);
        recipient.set_work_factor(WORK_FACTOR);
        let wrapped = encrypted(
            primary.to_string().expose_secret().as_bytes(),
            &[&recipient],
        )?;
        let mut vault = Self {
            directory: directory.to_owned(),
            primary: primary.to_public(),
            recovery: recovery.to_public(),
            revision: 1,
            digest: [0; 32],
            history: vec![],
            project_id: project.id(),
            project,
        };
        let data = vault.seal(1, vec![])?;
        fs::create_dir(directory)?;
        storage::atomic_write(&directory.join(MASTER), &wrapped, false)?;
        storage::atomic_write(&directory.join(CURRENT), &data, false)?;
        vault.digest = Sha256::digest(data).into();
        Ok((vault, recovery.to_string()))
    }

    pub fn open(directory: &Path, password: SecretString) -> Result<Self> {
        storage::check_directory(directory)?;
        let key = unlock(&storage::read_file(&directory.join(MASTER))?, password)?;
        Self::load(directory, &key, false)
    }

    pub fn recover(directory: &Path, code: SecretString) -> Result<Self> {
        Self::load(directory, &parse_key(code.expose_secret())?, true)
    }

    fn load(directory: &Path, identity: &pq::Identity, recovery: bool) -> Result<Self> {
        storage::check_directory(directory)?;
        let bytes = storage::read_file(&directory.join(CURRENT))?;
        let data = Zeroizing::new(age::decrypt(identity, &bytes).map_err(|_| Error::Crypto)?);
        check_version(&data)?;
        let c: Contents = serde_json::from_slice(&data).map_err(|_| Error::Invalid)?;
        let expected = if recovery { &c.recovery } else { &c.primary };
        if c.schema != c.project.schema()
            || c.revision == 0
            || c.history.len() as u64 != (c.revision - 1).min(HISTORY + 1)
            || c.primary == c.recovery
            || identity.to_public().to_string() != *expected
        {
            return Err(Error::Invalid);
        }
        let project = Project(c.project);
        project.validate()?;
        Ok(Self {
            directory: directory.to_owned(),
            primary: c.primary.parse().map_err(|_| Error::Invalid)?,
            recovery: c.recovery.parse().map_err(|_| Error::Invalid)?,
            revision: c.revision,
            digest: Sha256::digest(bytes).into(),
            history: c.history,
            project_id: project.id(),
            project,
        })
    }

    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn project_mut(&mut self) -> &mut Project {
        &mut self.project
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn seal(&self, revision: u64, history: Vec<[u8; 32]>) -> Result<Vec<u8>> {
        if self.project_id != self.project.id() {
            return Err(Error::conflict(crate::ConflictKind::VaultIdentity));
        }
        self.project.validate()?;
        let plain = Zeroizing::new(
            serde_json::to_vec(&Contents {
                schema: self.project.0.schema(),
                history,
                revision,
                primary: self.primary.to_string(),
                recovery: self.recovery.to_string(),
                project: self.project.0.clone(),
            })
            .map_err(|_| Error::Invalid)?,
        );
        encrypted(&plain, &[&self.primary, &self.recovery])
    }

    /// 先同步历史密文，再原子替换当前版。独立锁避免改名后锁住旧 inode。
    pub fn save(&mut self) -> Result<()> {
        self.save_and_publish(|| Ok(()))
    }
    /// 写锁覆盖外发发布窗口。发布方仅在没有已发布文件遗留时返回错误。
    pub fn save_and_publish(
        &mut self,
        publish: impl FnOnce() -> std::io::Result<()>,
    ) -> Result<()> {
        let next = self.revision.checked_add(1).ok_or(Error::Invalid)?;
        // 新到旧排列，多带一个待淘汰版本的摘要，崩溃后仍可安全重试清理。
        let mut history = vec![self.digest];
        history.extend(self.history.iter().take(HISTORY as usize));
        let data = self.seal(next, history.clone())?;
        storage::check_directory(&self.directory)?;
        let lock_path = self.directory.join("write.lock");
        storage::check_optional_file(&lock_path)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        lock.lock()?;
        let current = self.directory.join(CURRENT);
        let old = storage::read_file(&current)?;
        if Sha256::digest(&old).as_slice() != self.digest {
            return Err(Error::Stale);
        }
        self.prune()?;
        let backup = self
            .directory
            .join(format!("history-{:020}.age", self.revision));
        if storage::check_optional_file(&backup)? {
            if storage::read_file(&backup)? != old {
                return Err(Error::conflict(crate::ConflictKind::History));
            }
        } else {
            storage::atomic_write(&backup, &old, false)?;
        }
        storage::atomic_write(&current, &data, true)?;
        if let Err(e) = publish() {
            storage::atomic_write(&current, &old, true)?;
            return Err(e.into());
        }
        self.history = history;
        self.revision = next;
        self.digest = Sha256::digest(data).into();
        self.prune().map_err(|_| Error::Cleanup)
    }

    fn prune(&self) -> Result<()> {
        let Some(expected) = self.history.get(HISTORY as usize) else {
            return Ok(());
        };
        let expired = self.revision - HISTORY - 1;
        let path = self.directory.join(format!("history-{expired:020}.age"));
        if storage::check_optional_file(&path)?
            && Sha256::digest(storage::read_file(&path)?).as_slice() == expected
        {
            fs::remove_file(path)?;
            storage::sync_directory(&self.directory)?;
        }
        Ok(())
    }
}

pub const MAX_PACK: u64 = 64 << 20;
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectHandoverPackage {
    magic: String,
    pack_version: u32,
    pub exported_at: u64,
    pub app_version: String,
    source_project_id: String,
    source_project_name: String,
    pub source_dir_name: String,
    pub source_revision: u64,
    project: State,
}
fn project_hex(id: Id) -> String {
    id.iter().map(|v| format!("{v:02x}")).collect()
}
/// 预检期间只留可清零的 JSON 缓冲，提交时重新验证。
pub struct InspectedPack(pub(crate) Zeroizing<Vec<u8>>);
impl InspectedPack {
    pub fn session_id() -> Result<String> {
        Ok(project_hex(crate::model::random_id()?))
    }
    pub fn open(bytes: &[u8], pass: SecretString) -> Result<Self> {
        if bytes.len() as u64 > MAX_PACK || !bytes.starts_with(b"age-encryption.org/v1\n-> scrypt ")
        {
            return Err(Error::Invalid);
        }
        let mut key = scrypt::Identity::new(pass);
        key.set_max_work_factor(WORK_FACTOR);
        let data = age::decrypt(&key, bytes).map_err(|e| match e {
            age::DecryptError::DecryptionFailed => Error::Crypto,
            _ => Error::Invalid,
        })?;
        Ok(Self(Zeroizing::new(data)))
    }
    pub fn decode(&self) -> Result<(ProjectHandoverPackage, Project)> {
        check_version(&self.0)?;
        let pkg: ProjectHandoverPackage =
            serde_json::from_slice(&self.0).map_err(|_| Error::Invalid)?;
        let project = Project(pkg.project.clone());
        if pkg.magic != "veildraft-project-pack"
            || pkg.pack_version != u32::from(pkg.project.exchange_version())
            || pkg.source_revision == 0
            || pkg.source_project_id != project_hex(project.id())
            || pkg.source_project_name != project.name()
            || pkg.app_version.is_empty()
        {
            return Err(Error::Invalid);
        }
        project.validate()?;
        Ok((pkg, project))
    }
}
impl Vault {
    pub fn export_pack(
        &self,
        dir: &str,
        version: &str,
        time: u64,
        password: SecretString,
    ) -> Result<Vec<u8>> {
        self.project.validate()?;
        let mut recipient = scrypt::Recipient::new(password);
        recipient.set_work_factor(WORK_FACTOR);
        let mut plain = Zeroizing::new(Vec::new());
        serde_json::to_writer(
            &mut *plain,
            &ProjectHandoverPackage {
                magic: "veildraft-project-pack".into(),
                pack_version: u32::from(self.project.0.exchange_version()),
                exported_at: time,
                app_version: version.into(),
                source_project_id: project_hex(self.project.id()),
                source_project_name: self.project.name().into(),
                source_dir_name: dir.into(),
                source_revision: self.revision,
                project: self.project.0.clone(),
            },
        )
        .map_err(|_| Error::Invalid)?;
        if plain.len() as u64 > MAX_PACK {
            return Err(Error::Invalid);
        }
        let bytes = encrypted(&plain, &[&recipient])?;
        if bytes.len() as u64 > MAX_PACK {
            return Err(Error::Invalid);
        }
        Ok(bytes)
    }
    pub fn verify_master(&self, password: SecretString) -> Result<()> {
        let key = unlock(&storage::read_file(&self.directory.join(MASTER))?, password)?;
        if key.to_public().to_string() != self.primary.to_string() {
            return Err(Error::Crypto);
        }
        Ok(())
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;
    use crate::{
        document::{Format, Input, Options, Selection},
        model::Kind,
        quick::{InputKind, QuickBatchPayload, Retention},
    };
    use serde_json::{Value, json};

    fn payload(source: &str) -> QuickBatchPayload {
        let mut p = Project::new("合成版本".into()).unwrap();
        let e = p
            .doc_export_masked(
                &[Input {
                    format: Format::Txt,
                    data: source.as_bytes(),
                    policy: &Default::default(),
                }],
                &Options {
                    ratio_mode: crate::document::NumericMode::Mask,
                    quantity_mode: crate::document::NumericMode::Mask,
                    ..Options::default()
                },
            )
            .unwrap();
        QuickBatchPayload::new(p, &e, InputKind::Text, "合成".into(), Retention::default()).unwrap()
    }

    #[test]
    fn quick_version_only_advances_with_position_table() {
        let plain = "合成星屿科技有限公司";
        let variant = "苏州市星屿零号置业发展有限公司（以下简称“星屿置业”）拟开展整合。苏州星屿零号置业发展有限公司（以下简称“星屿置业”）负责实施。";
        for (source, version) in [(plain, 1), (variant, 2), ("31.27%和34万人", 3)] {
            let batch = payload(source);
            let bytes = batch.memory().unwrap();
            let mut body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["meta"]["schemaVersion"], version);
            let read = QuickBatchPayload::from_memory(&bytes).unwrap();
            assert_eq!(read.memory().unwrap().as_slice(), bytes.as_slice());
            let mut p = read.project();
            let masked = if version == 3 {
                "[比率1]和[数值1]"
            } else if version == 2 {
                "[公司A]（以下简称“[公司A简称]”）拟开展整合。[公司A]（以下简称“[公司A简称]”）负责实施。"
            } else {
                "[公司A]"
            };
            let restored = p
                .text_restore_inline(masked, Selection::default(), false)
                .unwrap();
            assert_eq!(restored.data, source.as_bytes());
            body["meta"]["schemaVersion"] = json!(if version == 3 { 2 } else { 3 - version });
            assert!(QuickBatchPayload::from_memory(&serde_json::to_vec(&body).unwrap()).is_err());
            body["meta"]["schemaVersion"] = json!(4);
            body["futureField"] = json!(true);
            assert!(matches!(
                QuickBatchPayload::from_memory(&serde_json::to_vec(&body).unwrap()),
                Err(Error::NewerVersion)
            ));
        }
    }

    #[test]
    fn vault_and_pack_preserve_legacy_or_require_history_schema() {
        let temp = tempfile::tempdir().unwrap();
        let password = || SecretString::from("合成版次测试口令");
        let source = "合成晴屿有限公司";
        for schema in [3, 4, 5, 6] {
            let source = if schema == 6 {
                "31.27%和34万人"
            } else {
                source
            };
            let batch = payload(source);
            let mut p = batch.project();
            if schema == 4 {
                p = Project::new("合成并入".into()).unwrap();
                p.apply_merge_quick_batch(&batch, &[], None).unwrap();
            } else if schema == 5 {
                p.rename_entity_full(p.entities()[0].id, "合成雪屿有限公司".into(), Kind::Company)
                    .unwrap();
            }
            let exchange = if schema == 6 {
                3
            } else if schema == 5 {
                2
            } else {
                1
            };
            let dir = temp.path().join(schema.to_string());
            let (_, key) = Vault::create(&dir, p, password()).unwrap();
            let mut v = Vault::recover(&dir, key.clone()).unwrap();
            v.save().unwrap();
            let path = dir.join(CURRENT);
            let id = parse_key(key.expose_secret()).unwrap();
            let mut obj: Value =
                serde_json::from_slice(&age::decrypt(&id, &fs::read(&path).unwrap()).unwrap())
                    .unwrap();
            assert_eq!(obj["schema"], schema);
            let pack = v.export_pack("合成", "1.0.0", 0, password()).unwrap();
            let opened = InspectedPack::open(&pack, password()).unwrap();
            let (pkg, mut imported) = opened.decode().unwrap();
            assert_eq!(pkg.pack_version, exchange);
            assert_eq!(imported.0.schema(), schema);
            let restored = imported
                .text_restore_inline(
                    if schema == 6 {
                        "[比率1]和[数值1]"
                    } else {
                        "[公司A]"
                    },
                    Selection::default(),
                    false,
                )
                .unwrap();
            assert_eq!(restored.data, source.as_bytes());
            let mut pack_body: Value = serde_json::from_slice(&opened.0).unwrap();
            let unpack = |value: &Value| {
                InspectedPack(Zeroizing::new(serde_json::to_vec(value).unwrap())).decode()
            };
            pack_body["packVersion"] = json!(if exchange == 3 { 2 } else { 3 - exchange });
            assert!(unpack(&pack_body).is_err());
            pack_body["packVersion"] = json!(4);
            pack_body["futureField"] = json!(true);
            assert!(matches!(unpack(&pack_body), Err(Error::NewerVersion)));
            let rewrite = |obj: &Value| {
                let data = encrypted(
                    &serde_json::to_vec(obj).unwrap(),
                    &[&v.primary, &v.recovery],
                )
                .unwrap();
                fs::write(&path, data).unwrap();
                Vault::recover(&dir, key.clone())
            };
            obj["schema"] = json!(if schema == 5 { 3 } else { 5 });
            assert!(rewrite(&obj).is_err());
            obj["schema"] = json!(7);
            obj["futureField"] = json!(true);
            assert!(matches!(rewrite(&obj), Err(Error::NewerVersion)));
        }
    }
}
