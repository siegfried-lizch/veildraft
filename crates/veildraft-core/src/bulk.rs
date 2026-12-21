//! 词表预检。预检结果只读，提交按相同顺序在副本上重放。
use crate::{
    Error, Result, document,
    model::{Kind, Project, normalized},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use zeroize::{Zeroize, Zeroizing};
pub const MAX_BYTES: usize = 4 << 20;
#[derive(Serialize, Copy, Clone, PartialEq, Eq)]
pub enum Status {
    WillAdd,
    WillAppendAliases,
    SkippedDuplicate,
    ConflictOrInvalid,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub line_number: usize,
    pub status: Status,
    pub kind: Option<Kind>,
    pub full: String,
    pub aliases: Vec<String>,
    pub existing_tag: Option<String>,
    pub has_short_alias_needing_confirm: bool,
    pub reason: &'static str,
}
impl Drop for Row {
    fn drop(&mut self) {
        self.full.zeroize();
        self.aliases.zeroize();
        self.existing_tag.zeroize();
    }
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total_lines: usize,
    pub will_add_count: usize,
    pub will_append_alias_count: usize,
    pub skipped_duplicate_count: usize,
    pub conflict_count: usize,
    pub short_alias_review_count: usize,
}
#[derive(Default)]
pub struct Preview {
    pub header_skipped: bool,
    pub summary: Summary,
    rows: Vec<Row>,
}
impl Preview {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}
fn kind(s: &str, default: Kind) -> Option<Kind> {
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "" => default,
        "公司" | "企业" | "company" => Kind::Company,
        "机构" | "组织" | "organization" => Kind::Organization,
        "人员" | "人名" | "姓名" | "person" => Kind::Person,
        "标识" | "编号" | "证件" | "identifier" => Kind::Identifier,
        "地区" | "地区名" | "region" => Kind::Region,
        "地址" | "住所" | "address" => Kind::Address,
        "敏感词" | "其他" | "sensitive" => Kind::Sensitive,
        _ => return None,
    })
}
fn header(c: &csv::StringRecord) -> bool {
    matches!(
        c.get(0).unwrap_or_default().to_ascii_lowercase().as_str(),
        "原文" | "全称" | "名称" | "词条" | "original" | "full"
    ) && c.iter().skip(1).any(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "类别" | "类型" | "简称" | "kind" | "aliases" | "alias"
        )
    })
}
fn reader(data: &str, sep: u8) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .delimiter(sep)
        .from_reader(data.as_bytes())
}
impl Project {
    pub fn preview_bulk(&self, bytes: &[u8], csv: bool, default: Kind) -> Result<Preview> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::BulkLimit);
        }
        let data = Zeroizing::new(document::decode_text(bytes)?);
        let mut preview = Preview::default();
        let mut owners = BTreeMap::new();
        let mut tags = BTreeMap::new();
        let mut blocked = BTreeSet::new();
        for e in self.entities().iter().filter(|e| e.active) {
            let full = normalized(&e.aliases[0].original);
            tags.insert(full.clone(), e.aliases[0].tag.clone());
            if e.from_blocklist() {
                blocked.insert(full.clone());
            }
            let owner = Rc::new(full);
            for a in &e.aliases {
                owners.insert(normalized(&a.original), owner.clone());
            }
        }
        let mut row = |line_number: usize, c: csv::StringRecord| -> Result<()> {
            if c.len() == 1 && c[0].is_empty() {
                return Ok(());
            }
            if preview.rows.is_empty() && !preview.header_skipped && header(&c) {
                preview.header_skipped = true;
                return Ok(());
            }
            if preview.rows.len() >= 5000 {
                return Err(Error::BulkLimit);
            }
            let full = c.get(0).unwrap_or_default().trim().to_owned();
            let key = normalized(&full);
            let mut seen = BTreeSet::from([key.clone()]);
            let mut aliases: Vec<String> = c
                .get(2)
                .unwrap_or_default()
                .split([';', '；', '、', '|'])
                .map(str::trim)
                .filter(|a| !a.is_empty() && seen.insert(normalized(a)))
                .map(String::from)
                .collect();
            let kind = kind(c.get(1).unwrap_or_default(), default);
            let mut existing_tag = None;
            let mut short = 0;
            let summary = &mut preview.summary;
            summary.total_lines += 1;
            let problem = if c.len() > 3 || kind.is_none() || key.is_empty() {
                Some("请核对列数、原文和类别")
            } else if std::iter::once(&full).chain(&aliases).any(|v| {
                v.chars().any(char::is_control) || self.rules().allowed(v) || document::collision(v)
            }) {
                Some("含控制字符、角色词、放行词或已有代号")
            } else if seen
                .iter()
                .any(|k| owners.get(k).is_some_and(|owner| **owner != key))
            {
                Some("原文或简称已归属其他词条")
            } else if blocked.contains(&key) && !aliases.is_empty() {
                Some("总是替换词不能追加简称")
            } else {
                None
            };
            let (status, reason) = if let Some(reason) = problem {
                summary.conflict_count += 1;
                (Status::ConflictOrInvalid, reason)
            } else {
                aliases.retain(|a| !owners.contains_key(&normalized(a)));
                short = aliases
                    .iter()
                    .filter(|a| normalized(a).chars().count() <= 2)
                    .count();
                summary.short_alias_review_count += short;
                let exists = owners.contains_key(&key);
                let owner = Rc::new(key.clone());
                for k in seen {
                    owners.insert(k, owner.clone());
                }
                if !exists {
                    summary.will_add_count += 1;
                    (Status::WillAdd, "将新增词条")
                } else {
                    existing_tag = tags.get(&key).cloned().flatten();
                    if aliases.is_empty() {
                        summary.skipped_duplicate_count += 1;
                        (Status::SkippedDuplicate, "已有相同词条")
                    } else {
                        summary.will_append_alias_count += 1;
                        (Status::WillAppendAliases, "将追加未登记的简称")
                    }
                }
            };
            preview.rows.push(Row {
                line_number,
                status,
                kind,
                full,
                aliases,
                existing_tag,
                has_short_alias_needing_confirm: short > 0,
                reason,
            });
            Ok(())
        };
        if csv {
            let mut line = 1;
            let mut cursor = 0;
            let mut reader = reader(&data, b',');
            while let Some(result) = reader.records().next() {
                let record = result.map_err(|_| Error::Invalid)?;
                let end = reader.position().byte() as usize;
                let chunk = &data[cursor..end];
                row(
                    line + chunk
                        .chars()
                        .take_while(|c| matches!(c, '\r' | '\n'))
                        .filter(|c| *c == '\n')
                        .count(),
                    record,
                )?;
                line += chunk.matches('\n').count();
                cursor = end;
            }
        } else {
            for (n, line) in data.lines().enumerate() {
                if line.trim().is_empty() || line.trim_start().starts_with('#') {
                    continue;
                }
                let sep = if line.contains('\t') { b'\t' } else { b',' };
                if let Some(record) = reader(line, sep).records().next() {
                    row(n + 1, record.map_err(|_| Error::Invalid)?)?
                }
            }
        }
        Ok(preview)
    }
    pub fn commit_bulk(&mut self, p: &Preview, skip: bool) -> Result<usize> {
        if !skip && p.summary.conflict_count > 0 {
            return Err(Error::conflict(crate::ConflictKind::Duplicate));
        }
        if p.summary.will_add_count + p.summary.will_append_alias_count == 0 {
            return Err(Error::Invalid);
        }
        let mut next = Self(self.0.clone());
        next.append_bulk(&p.rows)?;
        *self = next;
        Ok(p.rows
            .iter()
            .filter(|r| r.status == Status::WillAppendAliases)
            .map(|r| r.aliases.len())
            .sum())
    }
}
