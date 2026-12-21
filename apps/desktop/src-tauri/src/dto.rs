//! 只做编码转换：定长字节转小写十六进制，十进制保持字符串，批次不透出缩放系数。
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use veildraft_core::model::{
    AmountMode, Batch, Entity, Event, Form, GlobalRules, Id, Kind, Operation, Project,
};

use crate::error::{CmdResult, Code, CommandError};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex<const N: usize>(s: &str) -> CmdResult<[u8; N]> {
    let bad = || CommandError::new(Code::InvalidInput);
    if !s.is_ascii() || s.len() != N * 2 {
        return Err(bad());
    }
    let mut out = [0; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum KindDto {
    Company,
    Organization,
    Person,
    Identifier,
    Address,
    Sensitive,
    Region,
}

impl From<Kind> for KindDto {
    fn from(k: Kind) -> Self {
        match k {
            Kind::Company => Self::Company,
            Kind::Organization => Self::Organization,
            Kind::Person => Self::Person,
            Kind::Identifier => Self::Identifier,
            Kind::Address => Self::Address,
            Kind::Region => Self::Region,
            Kind::Sensitive => Self::Sensitive,
        }
    }
}

impl From<KindDto> for Kind {
    fn from(k: KindDto) -> Self {
        match k {
            KindDto::Company => Self::Company,
            KindDto::Organization => Self::Organization,
            KindDto::Person => Self::Person,
            KindDto::Identifier => Self::Identifier,
            KindDto::Address => Self::Address,
            KindDto::Region => Self::Region,
            KindDto::Sensitive => Self::Sensitive,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormDto {
    Full,
    Short,
    English,
    EnglishShort,
    Former,
    Role,
}

impl From<Form> for FormDto {
    fn from(f: Form) -> Self {
        match f {
            Form::Full => Self::Full,
            Form::Short => Self::Short,
            Form::English => Self::English,
            Form::EnglishShort => Self::EnglishShort,
            Form::Former => Self::Former,
            Form::Role => Self::Role,
        }
    }
}

impl From<FormDto> for Form {
    fn from(f: FormDto) -> Self {
        match f {
            FormDto::Full => Self::Full,
            FormDto::Short => Self::Short,
            FormDto::English => Self::English,
            FormDto::EnglishShort => Self::EnglishShort,
            FormDto::Former => Self::Former,
            FormDto::Role => Self::Role,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModeDto {
    Pass,
    Mask,
    Scale,
}

impl From<AmountMode> for ModeDto {
    fn from(m: AmountMode) -> Self {
        match m {
            AmountMode::Pass => Self::Pass,
            AmountMode::Mask => Self::Mask,
            AmountMode::Scale => Self::Scale,
        }
    }
}

impl From<ModeDto> for AmountMode {
    fn from(m: ModeDto) -> Self {
        match m {
            ModeDto::Pass => Self::Pass,
            ModeDto::Mask => Self::Mask,
            ModeDto::Scale => Self::Scale,
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AliasDto {
    pub form: FormDto,
    pub original: String,
    pub tag: Option<String>,
    pub confirmed: bool,
    pub allowed: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EntityDto {
    pub id: String,
    pub kind: KindDto,
    pub serial: usize,
    pub aliases: Vec<AliasDto>,
    pub active: bool,
    pub from_blocklist: bool,
}

impl EntityDto {
    fn new(e: &Entity, rules: &GlobalRules) -> Self {
        Self {
            id: hex(&e.id),
            kind: e.kind.into(),
            serial: e.serial,
            aliases: e
                .aliases
                .iter()
                .map(|a| AliasDto {
                    form: a.form.into(),
                    original: a.original.clone(),
                    tag: a.tag.clone(),
                    confirmed: a.confirmed,
                    allowed: rules.allowed(&a.original),
                })
                .collect(),
            active: e.active,
            from_blocklist: e.from_blocklist()
                || e.aliases.iter().any(|a| rules.blocked(&a.original)),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalRulesDto {
    pub allow: Vec<String>,
    pub block: Vec<String>,
}

impl From<&GlobalRules> for GlobalRulesDto {
    fn from(r: &GlobalRules) -> Self {
        Self {
            allow: r.allow.iter().cloned().collect(),
            block: r.block.iter().cloned().collect(),
        }
    }
}

impl From<GlobalRulesDto> for GlobalRules {
    fn from(r: GlobalRulesDto) -> Self {
        Self {
            allow: r.allow.into_iter().collect::<BTreeSet<_>>(),
            block: r.block.into_iter().collect::<BTreeSet<_>>(),
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchSummaryDto {
    pub id: String,
    pub file_count: usize,
    pub files: Vec<String>,
    pub mode: ModeDto,
    /// 只透出是否存在系数，界面和日志都拿不到倍数本身。
    pub has_factor: bool,
    pub amount_count: usize,
    pub exported_at: u64,
    pub recipient_note: String,
}

impl From<&Batch> for BatchSummaryDto {
    fn from(b: &Batch) -> Self {
        Self {
            id: hex(&b.id),
            file_count: b.files.len(),
            files: b.files.iter().map(|f| hex(f)).collect(),
            mode: b.mode.into(),
            has_factor: b.factor.is_some(),
            amount_count: b.amounts.len(),
            exported_at: b.exported_at,
            recipient_note: b.recipient_note.clone(),
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum OperationDto {
    Created,
    RulesUpdated,
    Added { entity_id: String },
    AliasAdded { entity_id: String },
    Confirmed { entity_id: String },
    Retired { entity_id: String },
    Exported { batch_id: String },
    Restored,
}

fn operation(op: Operation) -> OperationDto {
    let id = |i: Id| hex(&i);
    match op {
        Operation::Created => OperationDto::Created,
        Operation::RulesUpdated => OperationDto::RulesUpdated,
        Operation::Added(i) => OperationDto::Added { entity_id: id(i) },
        Operation::AliasAdded(i) => OperationDto::AliasAdded { entity_id: id(i) },
        Operation::Confirmed(i) => OperationDto::Confirmed { entity_id: id(i) },
        Operation::Retired(i) => OperationDto::Retired { entity_id: id(i) },
        Operation::Exported(i) => OperationDto::Exported { batch_id: id(i) },
        Operation::Restored => OperationDto::Restored,
    }
}

#[derive(Serialize, Clone)]
pub struct EventDto {
    pub at: u64,
    pub action: OperationDto,
}

impl From<&Event> for EventDto {
    fn from(e: &Event) -> Self {
        Self {
            at: e.at,
            action: operation(e.action),
        }
    }
}

pub const BUILTIN_ROLES: [&str; 13] = [
    "甲方",
    "乙方",
    "丙方",
    "丁方",
    "发行人",
    "公司",
    "本公司",
    "标的公司",
    "目标公司",
    "保荐机构",
    "主承销商",
    "管理人",
    "托管人",
];

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshotDto {
    pub dir_name: String,
    pub id: String,
    pub name: String,
    pub revision: u64,
    pub entities: Vec<EntityDto>,
    pub rules: GlobalRulesDto,
    pub batches: Vec<BatchSummaryDto>,
    pub events: Vec<EventDto>,
    pub builtin_roles: Vec<&'static str>,
    pub scale_warning_acknowledged: bool,
}

pub fn snapshot(dir_name: &str, revision: u64, p: &Project, scale_ack: bool) -> ProjectSnapshotDto {
    ProjectSnapshotDto {
        dir_name: dir_name.into(),
        id: hex(&p.id()),
        name: p.name().into(),
        revision,
        entities: p
            .entities()
            .iter()
            .map(|e| EntityDto::new(e, p.rules()))
            .collect(),
        rules: p.rules().into(),
        batches: p.batches().iter().map(Into::into).collect(),
        events: p.events().iter().map(Into::into).collect(),
        builtin_roles: BUILTIN_ROLES.to_vec(),
        scale_warning_acknowledged: scale_ack,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutationResult {
    pub snapshot: ProjectSnapshotDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_warning: Option<CommandError>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip_and_rejects_bad_input() {
        let id = [0xab; 16];
        assert_eq!(unhex::<16>(&hex(&id)).unwrap(), id);
        assert!(unhex::<16>("zz").is_err());
        assert!(unhex::<16>(&"é".repeat(16)).is_err());
    }

    #[test]
    fn operation_shape_matches_contract() {
        let v = serde_json::to_value(operation(Operation::Added([1; 16]))).unwrap();
        assert_eq!(v["type"], "Added");
        assert_eq!(v["entityId"], hex(&[1; 16]));
        let v = serde_json::to_value(operation(Operation::Restored)).unwrap();
        assert_eq!(v, serde_json::json!({"type": "Restored"}));
    }
}
