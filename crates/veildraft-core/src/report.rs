//! 留痕数据只持久化代号、脱敏文件名、计数与摘要。即使源于历史项目，最终字节也必须复检。
use crate::{
    Error, Result,
    document::{Images, Output, Policy, Revisions, WorkbookPolicy},
    model::*,
};
use aho_corasick::{AhoCorasick, MatchKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct BatchAuditSummary {
    files: Vec<FileAudit>,
    tags: BTreeMap<String, usize>,
    categories: BTreeMap<String, (usize, usize)>,
    released: Vec<String>,
    passed: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct FileAudit {
    source: String,
    output: String,
    format: String,
    before: Fingerprint,
    after: Fingerprint,
    replacements: usize,
    amounts: usize,
    anchors: usize,
    actions: Vec<String>,
}
#[derive(Serialize, Deserialize, Clone, Copy)]
pub enum ReportFormat {
    Markdown,
    Text,
}
fn folded(s: &str) -> String {
    crate::model::normalized(s)
}
struct Mask {
    raw: Option<AhoCorasick>,
    fold: Option<AhoCorasick>,
    tags: Vec<String>,
}
impl Mask {
    fn new(p: &Project) -> Result<Self> {
        let mut dict = BTreeMap::new();
        for e in p.entities() {
            for a in &e.aliases {
                if let Some(tag) = &a.tag
                    && !p.rules().allowed(&a.original)
                    && (!e.batch_public
                        || p.batches().iter().any(|b| {
                            b.audit_summary
                                .as_ref()
                                .is_some_and(|s| s.tags.contains_key(tag))
                        })
                        || e.active)
                {
                    dict.insert(a.original.clone(), tag.clone());
                }
            }
        }
        for b in p.batches() {
            for (tag, word) in &b.legacy_tags {
                dict.insert(word.clone(), tag.clone());
            }
            for n in &b.indicators {
                dict.insert(n.original.clone(), n.exported.clone());
            }
            for a in &b.amounts {
                if a.mode != AmountMode::Pass && a.original != a.exported {
                    dict.insert(
                        a.original.clone(),
                        if a.mode == AmountMode::Mask {
                            a.exported.clone()
                        } else {
                            "[缩放金额]".into()
                        },
                    );
                }
            }
        }
        dict.retain(|w, _| !folded(w).is_empty());
        let build = |keys: Vec<String>| -> Result<Option<AhoCorasick>> {
            if keys.is_empty() {
                return Ok(None);
            }
            Ok(Some(
                AhoCorasick::builder()
                    .match_kind(MatchKind::LeftmostLongest)
                    .build(keys)
                    .map_err(|_| Error::Residue)?,
            ))
        };
        Ok(Self {
            raw: build(dict.keys().cloned().collect())?,
            fold: build(dict.keys().map(|s| folded(s)).collect())?,
            tags: dict.into_values().collect(),
        })
    }
    fn clean(&self, s: &str) -> String {
        let mut out = self
            .raw
            .as_ref()
            .map_or_else(|| s.into(), |m| m.replace_all(s, &self.tags));
        if let Some(m) = &self.fold
            && m.is_match(&folded(&out))
        {
            out = m.replace_all(&folded(&out), &self.tags)
        }
        out.replace(['\n', '\r', '|', '<', '>'], " ")
    }
    fn scan_report_zero_leak(&self, data: &str) -> Result<()> {
        if self
            .raw
            .as_ref()
            .is_some_and(|m| m.is_match(data.as_bytes()))
            || self
                .fold
                .as_ref()
                .is_some_and(|m| m.is_match(&folded(data)))
        {
            return Err(Error::Residue);
        }
        Ok(())
    }
}
impl BatchAuditSummary {
    pub(crate) fn uses_tag(&self, base: &str) -> bool {
        let variant = format!("{}异体", base.trim_end_matches(']'));
        self.tags.contains_key(base) || self.tags.keys().any(|t| t.starts_with(&variant))
    }
    pub(crate) fn capture(
        p: &Project,
        files: &[Output],
        policies: &[&Policy],
        public: &BTreeSet<String>,
    ) -> Self {
        let mut summary = Self {
            passed: true,
            ..Default::default()
        };
        for (f, policy) in files.iter().zip(policies) {
            for d in &f.diff {
                for tag in crate::ner::LITERAL.find_iter(&d.after) {
                    *summary.tags.entry(tag.as_str().into()).or_default() += 1;
                }
            }
            let mut actions = vec![];
            if f.anchors > 0 {
                actions.push(format!("公开基准金额强制遮罩 {} 处", f.anchors))
            }
            if matches!(f.format, Docx | Xlsx | Pptx | Pdf)
                && let Some(images) = policy.images
            {
                actions.push(
                    match images {
                        Images::Remove => "移除图片",
                        Images::KeepConfirmed => "已确认保留图片",
                    }
                    .into(),
                )
            }
            if f.format == Docx
                && let Some(rev) = policy.revisions
            {
                actions.push(
                    match rev {
                        Revisions::Mask => "保留并脱敏修订",
                        Revisions::Strip => "清除修订及作者",
                    }
                    .into(),
                )
            }
            if policy.strip_ole {
                actions.push("移除内嵌对象".into())
            }
            if policy.workbooks == Some(WorkbookPolicy::Mask) {
                actions.push("联动脱敏内嵌表格".into())
            }
            use crate::document::Format::*;
            actions.push(
                match f.format {
                    Csv => "已检查单元格公式注入",
                    Pptx => "已清理批注作者、图表缓存与文档属性",
                    Xlsx => "已清理公式缓存与文档属性",
                    Docx => "已清理文档属性",
                    _ => "已复查原文残留",
                }
                .into(),
            );
            summary.files.push(FileAudit {
                source: String::new(),
                output: String::new(),
                format: format!("{:?}", f.format).to_lowercase(),
                before: f.file,
                after: Sha256::digest(&f.data).into(),
                replacements: f.diff.iter().map(|d| d.count).sum(),
                amounts: f.amounts,
                anchors: f.anchors,
                actions,
            });
        }
        for e in p.entities() {
            for a in &e.aliases {
                if let Some(tag) = &a.tag {
                    if let Some(n) = summary.tags.get(tag) {
                        let v = summary.categories.entry(e.kind.label().into()).or_default();
                        v.0 += 1;
                        v.1 += n;
                    }
                    if public.contains(&normalized(&a.original)) {
                        summary.released.push(tag.clone())
                    }
                }
            }
        }
        summary
    }
    pub(crate) fn names(&mut self, p: &Project, names: &[(String, String)]) {
        if let Ok(mask) = Mask::new(p) {
            for (file, (src, dst)) in self.files.iter_mut().zip(names) {
                file.source = mask.clean(src);
                file.output = mask.clean(dst)
            }
        }
    }
}
fn fingerprint(bytes: &Fingerprint) -> String {
    bytes[..8].iter().map(|b| format!("{b:02x}")).collect()
}
impl Project {
    pub fn audit_report(
        &self,
        id: Id,
        format: ReportFormat,
        short: Option<&str>,
        time: u64,
        version: &str,
    ) -> Result<(Vec<u8>, bool)> {
        let b = self
            .batches()
            .iter()
            .find(|b| b.id == id)
            .ok_or(Error::Invalid)?;
        let mask = Mask::new(self)?;
        let md = matches!(format, ReportFormat::Markdown);
        let h = if md { "## " } else { "" };
        let title = if md { "# " } else { "" };
        let mut lines = vec![
            format!("{title}脱敏处理核对单"),
            format!("素稿 · VeilDraft {version}（纯离线本地处理）"),
            format!("处理时间 {} · 生成时间 {time}（Unix 秒）", b.exported_at),
            match short {
                Some(code) => format!("极速模式 · 批次 #{code}"),
                None => format!(
                    "项目模式 · {} · 批次 #{}",
                    mask.clean(self.name()),
                    b.id[..4]
                        .iter()
                        .map(|v| format!("{v:02x}"))
                        .collect::<String>()
                ),
            },
            format!(
                "外发备注 {}\n",
                if b.recipient_note.is_empty() {
                    "无".into()
                } else {
                    mask.clean(&b.recipient_note)
                }
            ),
            format!("{h}一、核验结论"),
        ];
        let legacy = "该批次由早期版本生成，未保存单文件级风险处置明细。";
        let summary = b.audit_summary.as_ref();
        if let Some(s) = summary {
            if !s.passed {
                return Err(Error::Residue);
            }
            lines.push("原文残留复查通过".into());
            lines.push(format!(
                "公开信息人工放行记录 {}",
                if s.released.is_empty() {
                    "无".into()
                } else {
                    s.released.join("、")
                }
            ));
        } else {
            lines.push("历史记录未保存复查明细".into())
        }
        lines.push(format!("\n{h}二、处理文件清单"));
        lines.push("文件名 | 输出文件 | 格式 | 处理前校验指纹（SHA-256 前16位） | 处理后校验指纹 | 替换词次 | 处理金额数".into());
        if md {
            lines.push("---|---|---|---|---|---|---".into())
        }
        if let Some(s) = summary {
            for f in &s.files {
                lines.push(format!(
                    "{} | {} | {} | {} | {} | {} | {}",
                    mask.clean(&f.source),
                    mask.clean(&f.output),
                    f.format,
                    fingerprint(&f.before),
                    fingerprint(&f.after),
                    f.replacements,
                    f.amounts
                ))
            }
        } else {
            lines.push(legacy.into());
            lines.extend(b.files.iter().map(fingerprint))
        }
        lines.push(format!("\n{h}三、按类别替换统计"));
        if let Some(s) = summary {
            for (k, (words, n)) in &s.categories {
                lines.push(format!("{k} {words} 条，共 {n} 次"))
            }
        }
        lines.push(format!(
            "金额 {}，公开基准金额强制遮罩 {} 处",
            match b.mode {
                AmountMode::Pass => "保留",
                AmountMode::Mask => "占位符遮罩",
                AmountMode::Scale => "等比例缩放（弱保护）",
            },
            b.amounts.iter().filter(|a| a.public_anchor).count()
        ));
        lines.push(format!("\n{h}四、使用代号清单"));
        if let Some(s) = summary {
            for (tag, n) in &s.tags {
                lines.push(format!("{tag} × {n}"))
            }
        } else {
            lines.extend(b.legacy_tags.keys().cloned())
        }
        lines.push(format!("\n{h}五、文档隐藏风险与安全处置记录"));
        if let Some(s) = summary {
            for (i, f) in s.files.iter().enumerate() {
                lines.push(format!("文件 {} · {}", i + 1, f.actions.join("、")))
            }
        } else {
            lines.push(legacy.into())
        }
        let report = lines.join("\n");
        mask.scan_report_zero_leak(&report)?;
        Ok((report.into_bytes(), summary.is_none()))
    }
}
