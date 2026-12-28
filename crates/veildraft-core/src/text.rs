//! UTF-8 回归。显式登记和自动识别共用区间替换、残留检查和逐字节还原。
use crate::{
    Error, Result,
    model::{AmountMode, Operation, Project, normalized},
};
use aho_corasick::{AhoCorasick, MatchKind};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

pub(crate) struct ReplacementIndex {
    pub(crate) detection: crate::ner::DetectionIndex,
    aliases: BTreeMap<String, (String, String)>,
}

impl ReplacementIndex {
    // 交叉区间需要自己的可逆代号。保持检测索引冻结，不扩展到未确认的位置。
    pub(crate) fn register_overlap(&mut self, project: &mut Project, raw: &str) -> Result<()> {
        if project.rules().allowed(raw) {
            return Err(Error::conflict(crate::ConflictKind::Selection));
        }
        let key = normalized(raw);
        if let std::collections::btree_map::Entry::Vacant(entry) = self.aliases.entry(key) {
            // 词表禁止控制字符。索引保留实际登记的词形，让 replace_hits
            // 把含换行或制表符的原文记录为异体，供逐字还原。
            let word = raw.chars().filter(|c| !c.is_control()).collect();
            project.add(crate::model::Kind::Sensitive, word, vec![])?;
            let alias = &project.entities().last().ok_or(Error::Invalid)?.aliases[0];
            entry.insert((
                alias.tag.clone().ok_or(Error::Invalid)?,
                alias.original.clone(),
            ));
        }
        Ok(())
    }

    pub(crate) fn new(project: &Project) -> Self {
        let aliases: BTreeMap<_, _> = project
            .entities()
            .iter()
            .filter(|e| e.active)
            .flat_map(|e| &e.aliases)
            .filter_map(|a| {
                Some((
                    normalized(&a.original),
                    (a.tag.clone()?, a.original.clone()),
                ))
            })
            .collect();
        Self {
            detection: crate::ner::DetectionIndex::new(project),
            aliases,
        }
    }
}

pub(crate) fn variant_tag(base: &str, index: usize) -> String {
    if base.is_empty() {
        format!("[原文{index}]")
    } else {
        format!("{}异体{index}]", base.trim_end_matches(']'))
    }
}

fn replace(input: &str, pairs: &[(&str, &str)]) -> Result<String> {
    if pairs.is_empty() {
        return Ok(input.to_owned());
    }
    let matcher = AhoCorasick::builder()
        .match_kind(MatchKind::LeftmostLongest)
        .build(pairs.iter().map(|p| p.0))
        .map_err(|_| Error::Invalid)?;
    Ok(matcher.replace_all(input, &pairs.iter().map(|p| p.1).collect::<Vec<_>>()))
}

fn text(data: &[u8]) -> Result<&str> {
    let input = std::str::from_utf8(data).map_err(|_| Error::Invalid)?;
    if input.contains('\0') || data.starts_with(b"PK\x03\x04") || data.starts_with(b"%PDF-") {
        return Err(Error::Invalid);
    }
    Ok(input)
}

impl Project {
    pub fn check_residue(&self, data: &[u8]) -> Result<()> {
        let raw = text(data)?;
        let input = normalized(raw);
        let mut protected = None;
        let mut areas = None;
        for e in self.entities().iter().filter(|e| e.active) {
            for a in &e.aliases {
                if a.tag.is_none() || self.rules().allowed(&a.original) {
                    continue;
                }
                let key = normalized(&a.original);
                if !input.contains(&key) {
                    continue;
                }
                let exemptions = if crate::ner::protect::eligible(e, a, self.rules()) {
                    Some(
                        protected
                            .get_or_insert_with(|| crate::document::prefix_ranges(raw, &input)),
                    )
                } else if e.kind == crate::model::Kind::Region && !self.rules().blocked(&a.original)
                {
                    Some(areas.get_or_insert_with(|| crate::document::region_ranges(raw, &input)))
                } else {
                    None
                };
                if let Some(ranges) = exemptions
                    && input.match_indices(&key).all(|(at, _)| {
                        ranges
                            .get(ranges.partition_point(|r| r.end <= at))
                            .is_some_and(|r| r.start <= at && at + key.len() <= r.end)
                    })
                {
                    continue;
                }
                return Err(if a.confirmed {
                    Error::Residue
                } else {
                    Error::Review
                });
            }
        }
        Ok(())
    }

    pub(crate) fn validate_spellings(&self) -> Result<()> {
        let tags: BTreeMap<_, _> = self
            .entities()
            .iter()
            .flat_map(|e| &e.aliases)
            .filter_map(|a| Some((a.tag.as_deref()?, a.original.as_str())))
            .collect();
        for (base, words) in &self.0.spellings {
            let mut seen = BTreeSet::new();
            for word in words {
                let value: String = word.nfkc().collect();
                let valid = if base.is_empty() {
                    crate::ner::LITERAL
                        .find(&value)
                        .is_some_and(|m| m.as_str() == value)
                } else {
                    tags.get(base.as_str()).is_some_and(|s| {
                        *s != word
                            && (normalized(s) == normalized(word)
                                || self.0.documents.iter().any(|r| {
                                    r.previous
                                        .get(base)
                                        .is_some_and(|old| normalized(old) == normalized(word))
                                }))
                    })
                };
                if !valid || !seen.insert(word) {
                    return Err(Error::Invalid);
                }
            }
        }
        Ok(())
    }

    /// 旧入口只使用已登记实体，原文已有标签时仍按原约定拦截。
    pub fn mask(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        self.mask_inner(data, false)
    }

    /// 识别、批量登记、替换和记录为一个事务。短称未确认时使用 register_detected 后确认。
    pub fn mask_detected(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        self.mask_inner(data, true)
    }

    fn mask_inner(&mut self, data: &[u8], detect: bool) -> Result<Vec<u8>> {
        let input = text(data)?;
        let mut next = Self(self.0.clone());
        if detect {
            next.register(input, next.detect(input))?;
        }
        let result = next.render(input, detect)?;
        *self = next;
        Ok(result)
    }

    fn render(&mut self, input: &str, escape: bool) -> Result<Vec<u8>> {
        let masked = self.entity_text(input, escape)?;
        self.check_residue(masked.as_bytes())?;
        if self.unmask(&masked)? != input {
            return Err(Error::conflict(crate::ConflictKind::Literal));
        }
        let mut batch = self.begin_batch(AmountMode::Pass, String::new())?;
        batch.add_file(Sha256::digest(input.as_bytes()).into());
        self.export(batch)?;
        Ok(masked.into_bytes())
    }

    pub(crate) fn entity_text(&mut self, input: &str, escape: bool) -> Result<String> {
        let index = ReplacementIndex::new(self);
        let hits = index.detection.registered_hits(input);
        self.replace_hits(input, escape, &index, &hits)
    }

    pub(crate) fn replace_hits(
        &mut self,
        input: &str,
        escape: bool,
        index: &ReplacementIndex,
        hits: &[crate::ner::Hit],
    ) -> Result<String> {
        let mut masked = String::with_capacity(input.len());
        let mut cursor = 0;
        for h in hits {
            if h.review {
                return Err(Error::Review);
            }
            masked.push_str(&input[cursor..h.start]);
            cursor = h.end;
            let raw = &input[h.start..h.end];
            let base = if h.kind == "literal" {
                if !escape {
                    masked.push_str(raw);
                    continue;
                }
                ""
            } else {
                let (tag, original) = index.aliases.get(&normalized(raw)).ok_or(Error::Invalid)?;
                if original == raw {
                    masked.push_str(tag);
                    continue;
                }
                tag.as_str()
            };
            // NFKC 只用于命中。不同原始写法和原生标签必须能在无文档上下文时精确还原。
            let words = self.0.spellings.entry(base.to_owned()).or_default();
            let i = words.iter().position(|s| s == raw).unwrap_or_else(|| {
                words.push(raw.to_owned());
                words.len() - 1
            });
            masked.push_str(&variant_tag(base, i + 1));
        }
        masked.push_str(&input[cursor..]);
        Ok(masked)
    }

    fn unmask(&self, input: &str) -> Result<String> {
        let mut pairs: Vec<_> = self
            .entities()
            .iter()
            .flat_map(|e| &e.aliases)
            .filter_map(|a| Some((a.tag.as_deref()?, a.original.as_str())))
            .collect();
        let mut variants = vec![];
        for (base, words) in &self.0.spellings {
            for (i, word) in words.iter().enumerate() {
                variants.push((variant_tag(base, i + 1), word.as_str()));
            }
        }
        pairs.extend(variants.iter().map(|(tag, word)| (tag.as_str(), *word)));
        replace(input, &pairs)
    }

    pub fn restore(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        // 并入后的项目有多套标签命名空间，旧文本入口也必须先核对批次。
        if self.batches().iter().any(|b| b.legacy_short_code.is_some()) {
            return self
                .text_restore_inline(text(data)?, Default::default(), true)
                .map(|r| r.data);
        }
        let output = self.unmask(text(data)?)?;
        self.record(Operation::Restored);
        Ok(output.into_bytes())
    }
}
