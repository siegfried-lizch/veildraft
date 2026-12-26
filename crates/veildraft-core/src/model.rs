//! 项目内只追加分配记录。停用实体保留全部旧标签，供历史批次还原。
use crate::{Error, Result};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};
use unicode_normalization::UnicodeNormalization;

pub type Id = [u8; 16];
pub type Fingerprint = [u8; 32];

pub(crate) fn random_id() -> Result<Id> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| Error::Random)?;
    Ok(id)
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(crate) fn ignored(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{ad}'
        )
}
pub fn normalized(s: &str) -> String {
    s.nfkc().filter(|c| !ignored(*c)).collect()
}

fn valid_word(word: &str) -> bool {
    !normalized(word).is_empty() && !word.chars().any(char::is_control)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Company,
    Organization,
    Person,
    Identifier,
    Address,
    Sensitive,
    Region,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Company => "公司",
            Self::Organization => "机构",
            Self::Person => "人员",
            Self::Identifier => "标识",
            Self::Address => "地址",
            Self::Region => "地区",
            Self::Sensitive => "敏感词",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Form {
    Full,
    Short,
    English,
    EnglishShort,
    Former,
    Role,
}

impl Form {
    fn label(self) -> &'static str {
        match self {
            Self::Full => "",
            Self::Short => "简称",
            Self::English => "英文名",
            Self::EnglishShort => "英文简称",
            Self::Former => "曾用名",
            Self::Role => "角色",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Alias {
    pub form: Form,
    pub original: String,
    pub tag: Option<String>,
    pub confirmed: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: Id,
    pub kind: Kind,
    pub serial: usize,
    pub aliases: Vec<Alias>,
    pub active: bool,
    from_blocklist: bool,
    // 沿用旧序列化字段名，公共机构和地区只在本次导出的副本中激活，保留原代号供跨批还原与再次勾选。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) batch_public: bool,
}

impl Entity {
    pub fn from_blocklist(&self) -> bool {
        self.from_blocklist
    }
}

fn letters(mut n: usize) -> String {
    let mut result = String::new();
    while n > 0 {
        n -= 1;
        result.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    result
}

fn tag(kind: Kind, serial: usize, form: Form, index: usize, numbered: bool) -> Option<String> {
    let suffix = if numbered {
        index.to_string()
    } else {
        String::new()
    };
    (form != Form::Role).then(|| {
        format!(
            "[{}{}{}{}]",
            kind.label(),
            letters(serial),
            form.label(),
            suffix
        )
    })
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GlobalRules {
    pub allow: BTreeSet<String>,
    pub block: BTreeSet<String>,
}

impl GlobalRules {
    pub(crate) fn role(term: &str) -> bool {
        matches!(
            normalized(term).as_str(),
            "甲方"
                | "乙方"
                | "丙方"
                | "丁方"
                | "发行人"
                | "公司"
                | "本公司"
                | "标的公司"
                | "目标公司"
                | "保荐机构"
                | "主承销商"
                | "管理人"
                | "托管人"
        )
    }

    pub fn blocked(&self, term: &str) -> bool {
        if self.block.is_empty() {
            return false;
        }
        let key = normalized(term);
        self.block.iter().any(|s| normalized(s) == key)
    }
    pub fn allowed(&self, term: &str) -> bool {
        Self::role(term) || self.allow.iter().any(|s| normalized(s) == normalized(term))
    }

    fn validate(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for word in self.allow.iter().chain(&self.block) {
            if !valid_word(word) || !seen.insert(normalized(word)) {
                return Err(Error::conflict(crate::ConflictKind::Rules));
            }
        }
        if self.block.iter().any(|s| self.allowed(s)) {
            return Err(Error::conflict(crate::ConflictKind::Rules));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AmountMode {
    Pass,
    Mask,
    Scale,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AmountEntry {
    pub file: Fingerprint,
    pub location: String,
    pub original: String,
    pub exported: String,
    pub mode: AmountMode,
    pub public_anchor: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Batch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit_summary: Option<crate::report::BatchAuditSummary>,
    pub id: Id,
    pub files: BTreeSet<Fingerprint>,
    pub mode: AmountMode,
    pub factor: Option<Decimal>,
    pub amounts: Vec<AmountEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indicators: Vec<crate::document::NumericEntry>,
    pub exported_at: u64,
    pub recipient_note: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy_tags: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_short_code: Option<String>,
}

/// 草稿只能由项目产生，冻结随机编号、模式和系数，导出后再写入映射本。
#[derive(Clone)]
pub struct BatchDraft {
    project: Id,
    batch: Batch,
}

impl BatchDraft {
    pub fn batch(&self) -> &Batch {
        &self.batch
    }
    pub fn add_file(&mut self, file: Fingerprint) {
        self.batch.files.insert(file);
    }
    pub fn add_amount(&mut self, entry: AmountEntry) {
        self.batch.amounts.push(entry);
    }
}

impl Batch {
    fn validate(&self) -> Result<()> {
        if self
            .legacy_short_code
            .as_deref()
            .is_some_and(|c| !crate::quick::valid_code(c))
            || (self.legacy_short_code.is_none() && !self.legacy_tags.is_empty())
            || self
                .legacy_tags
                .iter()
                .any(|(k, v)| !k.starts_with('[') || !k.ends_with(']') || v.is_empty())
            || self.files.is_empty()
            || (self.mode == AmountMode::Scale) != self.factor.is_some()
            || self.factor.is_some_and(|k| {
                !(Decimal::new(113, 2)..=Decimal::new(189, 2)).contains(&k)
                    || k == Decimal::new(15, 1)
            })
        {
            return Err(Error::Invalid);
        }
        let mut tags = BTreeSet::new();
        for n in &self.indicators {
            if !self.files.contains(&n.file)
                || n.location.trim().is_empty()
                || n.original.trim().is_empty()
                || !tags.insert(&n.exported)
                || !["[比率", "[数值"].iter().any(|prefix| {
                    n.exported
                        .strip_prefix(prefix)
                        .and_then(|s| s.strip_suffix(']'))
                        .is_some_and(|s| {
                            !s.starts_with('0')
                                && s.bytes().all(|c| c.is_ascii_digit())
                                && s.parse::<usize>().is_ok()
                        })
                })
            {
                return Err(Error::Invalid);
            }
        }
        let mut positions = BTreeSet::new();
        for entry in &self.amounts {
            if !self.files.contains(&entry.file)
                || entry.location.trim().is_empty()
                || !positions.insert((entry.file, &entry.location))
                || entry.original.trim().is_empty()
                || entry.exported.trim().is_empty()
                || (entry.public_anchor && entry.mode != AmountMode::Mask)
                || (entry.mode != AmountMode::Mask && entry.mode != self.mode)
                || (entry.mode == AmountMode::Pass && entry.original != entry.exported)
                || (entry.mode == AmountMode::Mask && entry.original == entry.exported)
            {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Operation {
    Created,
    RulesUpdated,
    Added(Id),
    AliasAdded(Id),
    Confirmed(Id),
    Retired(Id),
    Exported(Id),
    Restored,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Event {
    pub at: u64,
    pub action: Operation,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct State {
    id: Id,
    name: String,
    entities: Vec<Entity>,
    // 同一标签的 NFKC 等价原文按出现顺序追加。空键专用于原文自带的标签。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) spellings: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) documents: Vec<crate::document::Record>,
    rules: GlobalRules,
    batches: Vec<Batch>,
    events: Vec<Event>,
}

#[derive(Clone)]
pub struct Project(pub(crate) State);

impl Project {
    pub fn new(name: String) -> Result<Self> {
        if !valid_word(&name) {
            return Err(Error::Invalid);
        }
        let mut project = Self(State {
            id: random_id()?,
            name,
            entities: vec![],
            spellings: BTreeMap::new(),
            documents: vec![],
            rules: GlobalRules::default(),
            batches: vec![],
            events: vec![],
        });
        project.record(Operation::Created);
        Ok(project)
    }

    pub(crate) fn duplicate_as(&self, name: String) -> Result<Self> {
        let mut copy = Self(self.0.clone());
        let fresh = Self::new(name)?;
        copy.0.name = fresh.0.name;
        copy.0.id = fresh.0.id;
        copy.validate()?;
        Ok(copy)
    }
    pub(crate) fn set_audit(&mut self, summary: crate::report::BatchAuditSummary) {
        if let Some(b) = self.0.batches.last_mut() {
            b.audit_summary = Some(summary)
        }
    }
    pub fn audit_names(&mut self, names: &[(String, String)]) {
        if let Some(mut summary) = self.batches().last().and_then(|b| b.audit_summary.clone()) {
            summary.names(self, names);
            self.set_audit(summary)
        }
    }
    pub fn copy_for_restore(&self) -> Self {
        Self(self.0.clone())
    }
    pub fn id(&self) -> Id {
        self.0.id
    }
    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn entities(&self) -> &[Entity] {
        &self.0.entities
    }
    pub fn batches(&self) -> &[Batch] {
        &self.0.batches
    }
    pub fn rules(&self) -> &GlobalRules {
        &self.0.rules
    }
    // 仅用于导出事务的私有副本，在提交前恢复项目词表。
    pub(crate) fn batch_allow(&mut self, words: BTreeSet<String>) {
        self.0.rules.allow = words;
    }

    pub fn events(&self) -> &[Event] {
        &self.0.events
    }

    pub(crate) fn record(&mut self, action: Operation) {
        self.0.events.push(Event { at: now(), action });
    }

    fn active_mut(&mut self, id: Id) -> Result<&mut Entity> {
        self.0
            .entities
            .iter_mut()
            .find(|e| e.id == id && e.active)
            .ok_or(Error::Invalid)
    }

    /// 全局词表由调用方共享，项目保存应用时的快照。黑名单词也必须有可还原的永久标签。
    pub fn apply_rules(&mut self, rules: &GlobalRules) -> Result<()> {
        rules.validate()?;
        let mut next = Self(self.0.clone());
        next.0.rules = rules.clone();
        for e in &mut next.0.entities {
            if e.from_blocklist {
                e.active = rules.blocked(&e.aliases[0].original);
            }
        }
        for term in &rules.block {
            if let Some(alias) = next
                .0
                .entities
                .iter_mut()
                .filter(|e| e.active)
                .flat_map(|e| &mut e.aliases)
                .find(|a| a.tag.is_some() && normalized(&a.original) == normalized(term))
            {
                alias.confirmed = true;
                continue;
            }
            let id = next.add(Kind::Sensitive, term.clone(), vec![])?;
            next.active_mut(id)?.from_blocklist = true;
        }
        next.validate()?;
        next.record(Operation::RulesUpdated);
        *self = next;
        Ok(())
    }

    pub fn add(
        &mut self,
        kind: Kind,
        full: String,
        mut aliases: Vec<(Form, String)>,
    ) -> Result<Id> {
        if aliases.iter().any(|(form, _)| *form == Form::Full) {
            return Err(Error::Invalid);
        }
        let id = random_id()?;
        let serial = self
            .entities()
            .iter()
            .rev()
            .find(|e| e.kind == kind)
            .map_or(0, |e| e.serial)
            .checked_add(1)
            .ok_or(Error::Invalid)?;
        aliases.insert(0, (Form::Full, full));
        let mut entity = Entity {
            id,
            kind,
            serial,
            active: true,
            from_blocklist: false,
            batch_public: false,
            aliases: vec![],
        };
        self.append(&mut entity, aliases)?;
        self.0.entities.push(entity);
        self.record(Operation::Added(id));
        Ok(id)
    }

    pub(crate) fn activate_optional(&mut self, kind: Kind, word: &str) -> Result<()> {
        let key = normalized(word);
        if let Some(e) =
            self.0.entities.iter_mut().find(|e| {
                e.batch_public && e.kind == kind && normalized(&e.aliases[0].original) == key
            })
        {
            e.active = true;
        } else {
            let id = self.add(kind, word.to_owned(), vec![])?;
            self.active_mut(id)?.batch_public = true;
        }
        Ok(())
    }

    /// 排除项不能变成永久停用词。保留编号间隙，确保后续实体和预览一致。
    pub(crate) fn finish_plan(&mut self, base: &Project) {
        let rules = self.rules().clone();
        for e in self.0.entities.iter_mut().rev() {
            let prior = base.entities().iter().find(|old| old.id == e.id);

            while let Some(a) = e.aliases.last() {
                if e.aliases.len() <= 1
                    || prior.is_some_and(|old| old.aliases.len() >= e.aliases.len())
                    || !rules.allowed(&a.original)
                    || a.form == Form::Role
                {
                    break;
                }
                e.aliases.pop();
            }
            if prior.is_none()
                && e.aliases
                    .iter()
                    .filter(|a| a.tag.is_some())
                    .all(|a| rules.allowed(&a.original))
            {
                e.aliases.clear();
            }
        }
        self.0.entities.retain(|e| !e.aliases.is_empty());
        let tags = self
            .entities()
            .iter()
            .flat_map(|e| &e.aliases)
            .filter_map(|a| a.tag.clone())
            .collect::<BTreeSet<_>>();
        self.0
            .spellings
            .retain(|k, _| k.is_empty() || tags.contains(k));
        let ids = self
            .0
            .entities
            .iter()
            .map(|e| e.id)
            .collect::<BTreeSet<_>>();
        self.0.events.retain(|e| match e.action {
            Operation::Added(id)
            | Operation::Confirmed(id)
            | Operation::AliasAdded(id)
            | Operation::Retired(id) => ids.contains(&id),
            _ => true,
        });
    }
    pub(crate) fn finish_public(&mut self) {
        for e in &mut self.0.entities {
            if e.batch_public {
                e.active = false;
            }
        }
    }

    pub fn add_aliases(&mut self, id: Id, items: Vec<(Form, String)>) -> Result<()> {
        if items.is_empty() || items.iter().any(|(f, _)| *f == Form::Full) {
            return Err(Error::Invalid);
        }
        let mut entity = self.active_mut(id)?.clone();
        if entity.from_blocklist {
            return Err(Error::conflict(crate::ConflictKind::Mandatory));
        }
        self.append(&mut entity, items)?;
        *self.active_mut(id)? = entity;
        self.record(Operation::AliasAdded(id));
        Ok(())
    }

    fn append(&self, entity: &mut Entity, items: Vec<(Form, String)>) -> Result<()> {
        let mut seen: BTreeSet<_> = self
            .entities()
            .iter()
            .filter(|e| e.active)
            .flat_map(|e| &e.aliases)
            .filter(|a| a.tag.is_some())
            .map(|a| normalized(&a.original))
            .collect();
        Self::append_unique(entity, items, &mut seen)
    }
    fn append_unique(
        entity: &mut Entity,
        items: Vec<(Form, String)>,
        seen: &mut BTreeSet<String>,
    ) -> Result<()> {
        let mut counts = BTreeMap::new();
        for (form, term) in &items {
            if !GlobalRules::role(term) {
                *counts.entry(*form).or_insert(0) += 1;
            }
        }
        let mut indices = BTreeMap::new();
        for a in &entity.aliases {
            *indices.entry(a.form).or_insert(0usize) += 1;
        }
        for (form, original) in items {
            if !valid_word(&original) {
                return Err(Error::Invalid);
            }
            let key = normalized(&original);
            let role = GlobalRules::role(&original);
            if role && form == Form::Full || !role && form == Form::Role {
                return Err(Error::Invalid);
            }
            if !role && !seen.insert(key.clone()) {
                return Err(Error::conflict(crate::ConflictKind::Duplicate));
            }
            let form = if role { Form::Role } else { form };
            let previous = indices.entry(form).or_default();
            *previous += 1;
            let index = *previous;
            let numbered = index > 1 || counts.get(&form).is_some_and(|&n| n > 1);
            entity.aliases.push(Alias {
                form,
                original,
                tag: tag(entity.kind, entity.serial, form, index, numbered),
                confirmed: !matches!(form, Form::Short | Form::EnglishShort)
                    || key.chars().count() > 2,
            });
        }
        Ok(())
    }

    pub fn confirm(&mut self, id: Id, original: &str) -> Result<()> {
        let alias = self
            .active_mut(id)?
            .aliases
            .iter_mut()
            .find(|a| normalized(&a.original) == normalized(original) && !a.confirmed)
            .ok_or(Error::Invalid)?;
        alias.confirmed = true;
        self.record(Operation::Confirmed(id));
        Ok(())
    }

    /// 已输出的标签不能改变含义。旧文档另存历史全称，新文档继续使用同一编号。
    pub fn rename_entity_full(&mut self, id: Id, full: String, kind: Kind) -> Result<()> {
        let mut next = self.copy_for_restore();
        let old = next.active_mut(id)?.clone();
        if old.from_blocklist
            || old
                .aliases
                .iter()
                .any(|a| self.rules().blocked(&a.original))
        {
            return Err(Error::conflict(crate::ConflictKind::Mandatory));
        }
        if self.rules().allowed(&full) || !valid_word(&full) {
            return Err(Error::Invalid);
        }
        if old.kind != kind {
            // 已封存的编号不可重排。跨类别改动保留旧卡供历史还原，分配新类别的下一编号。
            next.retire(id)?;
            let target = next.add(kind, full, vec![])?;
            next.transfer_aliases(&old, target, None)?;
            // 新类别的卡继续用原实体 ID，历史标签仍指向停用卡。
            for e in &mut next.0.entities {
                if e.id == id {
                    e.id = target
                } else if e.id == target {
                    e.id = id
                }
            }
            for event in &mut next.0.events[self.0.events.len()..] {
                match &mut event.action {
                    Operation::Retired(x) => *x = target,
                    Operation::Added(x) | Operation::AliasAdded(x) => *x = id,
                    _ => {}
                }
            }
        } else {
            let base = old.aliases[0].tag.as_ref().ok_or(Error::Invalid)?;
            let prior_batches: BTreeSet<_> = next
                .0
                .batches
                .iter()
                .filter(|b| {
                    b.legacy_short_code.is_none()
                        && b.audit_summary
                            .as_ref()
                            .is_none_or(|summary| summary.uses_tag(base))
                })
                .map(|b| b.id)
                .collect();
            for record in &mut next.0.documents {
                if !prior_batches.contains(&record.batch) || old.aliases[0].original == full {
                    continue;
                }
                record
                    .previous
                    .entry(base.clone())
                    .or_insert_with(|| old.aliases[0].original.clone());
            }
            if prior_batches.is_empty() && old.aliases[0].original != full {
                next.0.spellings.remove(base);
            }
            next.active_mut(id)?.aliases[0].original = full;
            next.record(Operation::AliasAdded(id));
        }
        next.validate()?;
        *self = next;
        Ok(())
    }
    // 改错词时只继承绑定关系。旧卡停用，旧标签仍可还原历史回传件。
    pub(crate) fn absorb_correction(&mut self, source: Id, target: Id) -> Result<()> {
        let src = self.active_mut(source)?.clone();
        if src.from_blocklist {
            return Err(Error::conflict(crate::ConflictKind::Mandatory));
        }
        self.retire(source)?;
        self.transfer_aliases(&src, target, None)?;
        self.validate()
    }
    fn transfer_aliases(&mut self, src: &Entity, target: Id, full: Option<Form>) -> Result<()> {
        let mut items = vec![];
        for a in &src.aliases {
            let form = if a.form == Form::Full {
                let Some(f) = full else { continue };
                f
            } else {
                a.form
            };
            items.push((form, a.original.clone()));
        }
        if !items.is_empty() {
            self.add_aliases(target, items)?;
        }
        for a in &mut self.active_mut(target)?.aliases {
            if src
                .aliases
                .iter()
                .skip(1)
                .any(|old| old.original == a.original && old.confirmed)
            {
                a.confirmed = true
            }
        }
        Ok(())
    }
    pub fn merge_entities(&mut self, source: Id, target: Id, form: Form) -> Result<()> {
        if source == target || matches!(form, Form::Full | Form::Role) {
            return Err(Error::Invalid);
        }
        let mut next = self.copy_for_restore();
        let src = next.active_mut(source)?.clone();
        next.retire(source)?;
        next.transfer_aliases(&src, target, Some(form))?;
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub fn retire(&mut self, id: Id) -> Result<()> {
        let rules = self.rules();
        if self
            .entities()
            .iter()
            .any(|e| e.id == id && e.aliases.iter().any(|a| rules.blocked(&a.original)))
        {
            return Err(Error::conflict(crate::ConflictKind::Mandatory));
        }
        self.active_mut(id)?.active = false;
        self.record(Operation::Retired(id));
        Ok(())
    }

    pub fn begin_batch(&self, mode: AmountMode, recipient_note: String) -> Result<BatchDraft> {
        let factor = if mode == AmountMode::Scale {
            let used: BTreeSet<_> = self.batches().iter().filter_map(|b| b.factor).collect();
            // 拒绝采样，不使用浮点数。六位精度下有 760000 个可用值。
            if used.len() >= 760000 {
                return Err(Error::Invalid);
            }
            loop {
                let n = getrandom::u32().map_err(|_| Error::Random)? & 0xfffff;
                if n > 760000 || n == 370000 {
                    continue;
                }
                let k = Decimal::new(1130000 + i64::from(n), 6);
                if !used.contains(&k) {
                    break Some(k);
                }
            }
        } else {
            None
        };
        Ok(BatchDraft {
            project: self.id(),
            batch: Batch {
                audit_summary: None,
                id: random_id()?,
                files: BTreeSet::new(),
                mode,
                factor,
                amounts: vec![],
                indicators: vec![],
                exported_at: 0,
                recipient_note,
                legacy_tags: BTreeMap::new(),
                legacy_short_code: None,
            },
        })
    }

    pub fn export(&mut self, draft: BatchDraft) -> Result<()> {
        if draft.project != self.id() {
            return Err(Error::conflict(crate::ConflictKind::Batch));
        }
        let mut batch = draft.batch;
        batch.validate()?;
        if self
            .batches()
            .iter()
            .any(|b| b.id == batch.id || (batch.factor.is_some() && b.factor == batch.factor))
        {
            return Err(Error::conflict(crate::ConflictKind::Batch));
        }
        batch.exported_at = now();
        self.record(Operation::Exported(batch.id));
        self.0.batches.push(batch);
        Ok(())
    }

    pub(crate) fn attach_indicators(
        &mut self,
        entries: Vec<crate::document::NumericEntry>,
    ) -> Result<()> {
        let batch = self.0.batches.last_mut().ok_or(Error::Invalid)?;
        batch.indicators = entries;
        batch.validate()
    }
    pub(crate) fn validate(&self) -> Result<()> {
        self.rules().validate()?;
        for doc in &self.0.documents {
            if !self
                .batches()
                .iter()
                .any(|b| b.id == doc.batch && b.files.contains(&doc.file))
            {
                return Err(Error::Invalid);
            }
        }
        if !valid_word(self.name())
            || !matches!(
                self.events().first().map(|e| e.action),
                Some(Operation::Created)
            )
        {
            return Err(Error::Invalid);
        }
        let mut ids = BTreeSet::new();
        let mut serials = BTreeMap::new();
        let mut terms = BTreeSet::new();
        let mut confirmed = BTreeSet::new();
        for e in self.entities() {
            let serial = serials.entry(e.kind).or_insert(0);
            if !ids.insert(e.id)
                || e.serial <= *serial
                || e.serial == usize::MAX
                || e.aliases.is_empty()
            {
                return Err(Error::Invalid);
            }
            *serial = e.serial;
            let mut counts = BTreeMap::new();
            for (pos, a) in e.aliases.iter().enumerate() {
                let index = counts.entry(a.form).or_insert(0);
                *index += 1;
                if !valid_word(&a.original)
                    || GlobalRules::role(&a.original) != (a.form == Form::Role)
                    || (pos == 0) != (a.form == Form::Full)
                    || (a.tag != tag(e.kind, e.serial, a.form, *index, *index > 1)
                        && !(a.form != Form::Full
                            && a.tag == tag(e.kind, e.serial, a.form, *index, true)))
                {
                    return Err(Error::Invalid);
                }
                if e.active && a.tag.is_some() {
                    if !terms.insert(normalized(&a.original)) {
                        return Err(Error::conflict(crate::ConflictKind::Duplicate));
                    }
                    if a.confirmed {
                        confirmed.insert(normalized(&a.original));
                    }
                }
            }
        }
        if self
            .rules()
            .block
            .iter()
            .any(|word| !confirmed.contains(&normalized(word)))
        {
            return Err(Error::Invalid);
        }
        self.validate_spellings()?;
        let mut factors = BTreeSet::new();
        for batch in self.batches() {
            batch.validate()?;
            if !ids.insert(batch.id) || batch.factor.is_some_and(|k| !factors.insert(k)) {
                return Err(Error::conflict(crate::ConflictKind::Batch));
            }
        }
        Ok(())
    }
}

// 格式 2 增加异体表，格式 3 增加文档指纹、列和原单元格类型，格式 4 隔离并入批次。防止旧版回写丢表。
impl State {
    // 只有实际依赖逐文档还原表的数据才阻止旧版回写。
    pub(crate) fn exchange_version(&self) -> u8 {
        if self.batches.iter().any(|b| !b.indicators.is_empty()) {
            return 3;
        }
        if self
            .documents
            .iter()
            .any(|r| !r.previous.is_empty() || !r.variants.is_empty())
        {
            2
        } else {
            1
        }
    }
    pub(crate) fn schema(&self) -> u32 {
        let version = self.exchange_version();
        if version == 3 {
            6
        } else if version == 2 {
            5
        } else if self.batches.iter().any(|b| b.legacy_short_code.is_some()) {
            4
        } else if !self.documents.is_empty() {
            3
        } else if self.spellings.is_empty() {
            1
        } else {
            2
        }
    }
}

impl Project {
    // 一次构建索引，避免 5000 行逐条重扫项目词表。仅在事务副本上追加。
    pub(crate) fn append_bulk(&mut self, rows: &[crate::bulk::Row]) -> Result<()> {
        use crate::bulk::Status;
        let mut seen = BTreeSet::new();
        let mut owners = BTreeMap::new();
        let mut serials = BTreeMap::new();
        for (i, e) in self.entities().iter().enumerate() {
            serials.insert(e.kind, e.serial);
            if e.active {
                owners.insert(normalized(&e.aliases[0].original), i);
                seen.extend(
                    e.aliases
                        .iter()
                        .filter(|a| a.tag.is_some())
                        .map(|a| normalized(&a.original)),
                );
            }
        }
        for row in rows {
            let mut items: Vec<_> = row
                .aliases
                .iter()
                .map(|a| (Form::Short, a.clone()))
                .collect();
            let key = normalized(&row.full);
            let action = match row.status {
                Status::WillAdd => {
                    let kind = row.kind.ok_or(Error::Invalid)?;
                    let serial = serials.entry(kind).or_default();
                    *serial += 1;
                    let id = random_id()?;
                    let mut e = Entity {
                        id,
                        kind,
                        serial: *serial,
                        active: true,
                        from_blocklist: false,
                        batch_public: false,
                        aliases: vec![],
                    };
                    items.insert(0, (Form::Full, row.full.clone()));
                    Self::append_unique(&mut e, items, &mut seen)?;
                    owners.insert(key, self.entities().len());
                    self.0.entities.push(e);
                    Operation::Added(id)
                }
                Status::WillAppendAliases => {
                    let e = &mut self.0.entities[*owners
                        .get(&key)
                        .ok_or(Error::conflict(crate::ConflictKind::Alias))?];
                    if e.from_blocklist {
                        return Err(Error::conflict(crate::ConflictKind::Alias));
                    }
                    Self::append_unique(e, items, &mut seen)?;
                    Operation::AliasAdded(e.id)
                }
                _ => continue,
            };
            self.record(action);
        }
        self.validate()
    }
    pub(crate) fn inherit_batch(&mut self, batch: Batch, source: &Project) -> Result<()> {
        self.0.documents.extend(source.0.documents.iter().cloned());
        self.record(Operation::Exported(batch.id));
        self.0.batches.push(batch);
        self.validate()
    }
}

impl Project {
    /// 覆盖保留本机项目 ID，使旧恢复码与历史链仍属于原项目。
    pub fn imported_as(mut self, name: Option<String>, local: Option<&Self>) -> Result<Self> {
        if let Some(name) = name {
            self.0.name = name
        }
        if let Some(existing) = local {
            self.0.id = existing.id()
        }
        self.validate()?;
        Ok(self)
    }
}
