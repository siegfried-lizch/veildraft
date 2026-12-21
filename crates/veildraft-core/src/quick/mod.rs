//! 极速批次。明文只在处理期间和清零缓冲区内使用，磁盘侧仅公开调度字段。
mod disk;
mod matching;
pub mod merge;
use crate::{
    Error, Result,
    document::{self, Format, Input},
    model::{self, AmountMode, Project, State},
    vault::{self, ExposeSecret, SecretString},
};
pub use disk::*;
pub use matching::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};
use zeroize::Zeroizing;

const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
fn short_code() -> Result<String> {
    let mut code = String::new();
    while code.len() < 4 {
        for byte in model::random_id()? {
            if byte < 248 {
                code.push(ALPHABET[byte as usize % ALPHABET.len()] as char);
            }
            if code.len() == 4 {
                break;
            }
        }
    }
    Ok(code)
}
pub(crate) fn valid_code(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|c| ALPHABET.contains(&c))
}
pub fn parse_code(path: &Path) -> Option<String> {
    let (_, tail) = path.file_stem()?.to_str()?.rsplit_once("_脱敏_")?;
    let code = tail
        .split(['_', ' ', '(', '（', '-', '.'])
        .next()?
        .to_ascii_uppercase();
    valid_code(&code).then_some(code)
}
fn hex(id: model::Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn now() -> u64 {
    model::now()
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retention {
    OnExit,
    #[default]
    Days7,
    Days30,
    Manual,
}
impl Retention {
    pub fn deadline(self, created: u64) -> Option<u64> {
        let days = match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
            _ => return None,
        };
        Some(created.saturating_add(days * 86400))
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputKind {
    Text,
    Files,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Meta {
    schema_version: u8,
    pub batch_id: String,
    pub short_code: String,
    pub created_at: u64,
    pub expires_at: Option<u64>,
    pub file_count: usize,
    pub input_kind: InputKind,
    host_id: String,
}
impl Meta {
    pub fn expired(&self, at: u64, current: Retention) -> bool {
        [self.expires_at, current.deadline(self.created_at)]
            .into_iter()
            .flatten()
            .any(|t| t <= at)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickBatchPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_summary: Option<crate::report::BatchAuditSummary>,
    pub meta: Meta,
    pub retention: Retention,
    pub display_title: String,
    pub exported_paths: Vec<String>,
    pub exported_key_file: bool,
    project: State,
    masked: Vec<String>,
}
pub fn quick_format(name: &str) -> Result<Format> {
    if Path::new(name).extension().is_none() {
        return Err(Error::Document);
    }
    match Format::parse(name)? {
        Format::Pdf => Err(Error::Document),
        f => Ok(f),
    }
}
pub fn masked_content(input: Input<'_>) -> Result<String> {
    if input.format == Format::Pdf {
        return Err(Error::Document);
    }
    document::quick_content(input)
}
impl QuickBatchPayload {
    pub fn new(
        project: Project,
        export: &document::Export,
        kind: InputKind,
        title: String,
        retention: Retention,
    ) -> Result<Self> {
        let created = now();
        let meta = Meta {
            schema_version: project.0.exchange_version(),
            batch_id: hex(export.batch),
            short_code: short_code()?,
            created_at: created,
            expires_at: retention.deadline(created),
            file_count: if kind == InputKind::Text {
                0
            } else {
                export.files.len()
            },
            input_kind: kind,
            host_id: hex(model::random_id()?),
        };
        let masked = export
            .files
            .iter()
            .map(|file| {
                masked_content(Input {
                    format: file.format,
                    data: &file.data,
                    policy: &Default::default(),
                })
            })
            .collect::<Result<_>>()?;
        let payload = Self {
            audit_summary: project
                .batches()
                .last()
                .and_then(|b| b.audit_summary.clone()),
            meta,
            retention,
            display_title: title,
            exported_paths: vec![],
            exported_key_file: false,
            project: project.0,
            masked,
        };
        payload.validate()?;
        Ok(payload)
    }
    pub fn audit_names(&mut self, names: &[(String, String)]) {
        let mut p = self.project();
        p.audit_names(names);
        self.audit_summary = p.batches().last().and_then(|b| b.audit_summary.clone());
        self.project = p.0;
    }
    pub fn project(&self) -> Project {
        Project(self.project.clone())
    }
    pub fn convert(&self, name: String) -> Result<Project> {
        self.project().duplicate_as(name)
    }
    /// 便携目录可能同时含有同批次的不可解副本。仅换内存记录 ID，保留项目的外发批次 ID。
    pub fn separate_import(&mut self) -> Result<()> {
        if !self.exported_key_file || self.retention != Retention::OnExit {
            return Err(Error::Invalid);
        }
        self.meta.batch_id = hex(model::random_id()?);
        Ok(())
    }
    pub fn mode(&self) -> AmountMode {
        self.project().batches()[0].mode
    }
    /// 无代号的原样回传按外发指纹判流。仅登记确实改过金额的文件。
    pub fn scaled_outputs(&self) -> Vec<model::Fingerprint> {
        let project = self.project();
        let batch = &project.batches()[0];
        let files: BTreeSet<_> = batch
            .amounts
            .iter()
            .filter(|a| a.mode == AmountMode::Scale && a.exported != a.original)
            .map(|a| a.file)
            .collect();
        self.project
            .documents
            .iter()
            .filter(|r| files.contains(&r.file))
            .map(|r| r.output)
            .collect()
    }
    fn validate(&self) -> Result<()> {
        let p = self.project();
        p.validate()?;
        let [batch] = p.batches() else {
            return Err(Error::Invalid);
        };
        if !valid_id(&self.meta.batch_id)
            || self.meta.schema_version != self.project.exchange_version()
            || !valid_code(&self.meta.short_code)
            || !valid_id(&self.meta.host_id)
            || self.masked.len() != batch.files.len()
            || self.meta.expires_at != self.retention.deadline(self.meta.created_at)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub fn memory(&self) -> Result<Zeroizing<Vec<u8>>> {
        encode(self)
    }
    pub fn from_memory(bytes: &[u8]) -> Result<Self> {
        vault::check_version(bytes)?;
        let p: Self = decode(bytes)?;
        p.validate()?;
        Ok(p)
    }
    pub fn export_key(&self, password: SecretString) -> Result<Vec<u8>> {
        if password.expose_secret().trim().is_empty() {
            return Err(Error::Invalid);
        }
        let mut recipient = age::scrypt::Recipient::new(password);
        recipient.set_work_factor(vault::WORK_FACTOR);
        vault::encrypted(&self.memory()?, &[&recipient])
    }
    pub fn import_key(bytes: &[u8], password: SecretString) -> Result<Self> {
        if password.expose_secret().trim().is_empty() {
            return Err(Error::Invalid);
        }
        let mut key = age::scrypt::Identity::new(password);
        key.set_max_work_factor(vault::WORK_FACTOR);
        let plain = Zeroizing::new(age::decrypt(&key, bytes).map_err(|_| Error::Crypto)?);
        let mut p = Self::from_memory(&plain)?;
        // 外部钥匙中的路径不是本机写出的文件，不能进入打开路径白名单。
        p.exported_paths.clear();
        p.exported_key_file = true;
        p.retention = Retention::OnExit;
        p.meta.expires_at = None;
        p.meta.created_at = now();
        Ok(p)
    }
}
fn encode(value: &impl Serialize) -> Result<Zeroizing<Vec<u8>>> {
    serde_json::to_vec(value)
        .map(Zeroizing::new)
        .map_err(|_| Error::Invalid)
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Error::Invalid)
}

#[cfg(test)]
mod tests;
