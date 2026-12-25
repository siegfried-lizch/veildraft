use super::*;
use crate::model::{Batch, Operation};
use regex::Regex;
use std::{borrow::Cow, sync::LazyLock};

// 仅识别 for_ai 生成的完整前置段落。正文的缩进、尾部空白及引用均原样保留。
fn ai_body(text: &str) -> Option<&str> {
    let rest = text
        .trim_start()
        .strip_prefix(AI_NOTICE)?
        .trim_start_matches([' ', '\t']);
    rest.strip_prefix("\n\n")
        .or_else(|| rest.strip_prefix("\r\n\r\n"))
}

// 快速匹配、指纹选批和保存时重验确认区间都基于同一份正文。
// 常用的无 BOM UTF-8 可直接借用原字节，其他编码沿用文档编解码器。
pub(super) fn returned_data(input: Input<'_>) -> Result<Cow<'_, [u8]>> {
    let data = input.data;
    if !matches!(input.format, Format::Txt | Format::Md) {
        return Ok(Cow::Borrowed(data));
    }
    if data.len() > MAX_INPUT_BYTES {
        return Err(Error::Document);
    }
    if matches!(input.policy.encoding, None | Some(Encoding::Utf8))
        && let Ok(text) = std::str::from_utf8(data)
        && !text.starts_with('\u{feff}')
    {
        return Ok(Cow::Borrowed(ai_body(text).unwrap_or(text).as_bytes()));
    }
    let (codec, text) = codec::decode(data, input.policy.encoding)?;
    match ai_body(&text) {
        Some(content) => Ok(Cow::Owned(codec.encode(content)?)),
        None => Ok(Cow::Borrowed(data)),
    }
}

static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"[\[［【][^\]］】\n\r\[［【:：]{1,128}[\]］】]|(?:公司|机构|人员|地址|地区|标识|敏感词)[A-Z]+(?:(?:的?简称|英文简称|英文名|曾用名)[0-9]*|(?:[、,，/]\s*[A-Z]+)*)|(?:金额|比率|数值)[0-9]+|(?i:Company|Person|Organization|Amount|Ratio|Quantity)\s+[a-zA-Z0-9]+"
).unwrap()
});
fn canonical(raw: &str) -> String {
    let normalized = normalized(raw).replace('【', "[").replace('】', "]");
    normalized.replace("的简称", "简称")
}
pub fn labels(text: &str) -> BTreeSet<String> {
    LABEL
        .find_iter(text)
        .map(|m| canonical(m.as_str()))
        .filter(|c| crate::ner::PLACEHOLDER.is_match(c))
        .collect()
}
pub fn collision(text: &str) -> bool {
    LABEL.find_iter(text).any(|m| {
        let c = canonical(m.as_str());
        crate::ner::PLACEHOLDER.is_match(&c)
    })
}
#[derive(Default, Clone, Copy)]
pub struct Selection {
    pub batch: Option<Id>,
    pub file: Option<Fingerprint>,
}
#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
pub enum Kind {
    Exact,
    Variant,
    BareLabel,
    MergedLabels,
    TranslatedLabel,
    UnknownBracketTag,
    ScaledAmountInferred,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub location: String,
    pub range: Range<usize>,
    pub kind: Kind,
    pub matched_text: String,
    pub canonical_tag: Option<String>,
    pub restored_to: Option<String>,
    pub is_amount: bool,
    pub inferred_value: Option<String>,
    pub hint: String,
    #[serde(flatten)]
    pub suggestion: Suggestion,
    pub index: usize,
}
#[derive(Default, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub exact_items: Vec<Item>,
    pub variant_items: Vec<Item>,
    pub suspect_items: Vec<Item>,
    pub confirmed_suspect_items: Vec<Item>,
    pub word_revisions_preserved: Option<bool>,
    pub total_exact_count: usize,
    pub total_variant_count: usize,
    pub total_suspect_count: usize,
}
pub struct Restored {
    pub data: Vec<u8>,
    pub report: Report,
}
impl Block {
    fn item(&self, range: Range<usize>, kind: Kind) -> Item {
        Item {
            location: self.location.clone(),
            matched_text: self.text[range.clone()].into(),
            range,
            kind,
            canonical_tag: None,
            restored_to: None,
            is_amount: false,
            inferred_value: None,
            hint: String::new(),
            suggestion: Default::default(),
            index: 0,
        }
    }
    fn restore(
        &mut self,
        tags: &BTreeMap<String, (String, bool)>,
        source: Option<(&Batch, Fingerprint)>,
        report: &mut Report,
    ) -> Result<()> {
        let first = report.suspect_items.len();
        let mut probe = self.text.clone();
        for m in LABEL.find_iter(&self.text) {
            let raw = m.as_str();
            let tag = canonical(raw);
            let mut item = self.item(m.range(), Kind::Exact);
            let paired = matches!(
                (raw.chars().next(), raw.chars().last()),
                (Some('['), Some(']')) | (Some('［'), Some('］')) | (Some('【'), Some('】'))
            );
            if paired && let Some((value, is_amount)) = tags.get(&tag) {
                // 等字节分隔符让变体代号也截断金额前缀，保留普通括注与后续字节偏移。
                probe.replace_range(m.range(), &";".repeat(m.len()));
                self.edits.push((m.range(), value.clone()));
                item.canonical_tag = Some(tag.clone());
                item.restored_to = Some(value.clone());
                item.is_amount = *is_amount;
                if raw == tag {
                    report.exact_items.push(item)
                } else {
                    item.kind = Kind::Variant;
                    report.variant_items.push(item)
                }
            } else {
                item.kind = if !raw.starts_with(['[', '［', '【'])
                    && raw.contains(['、', ',', '，', '/'])
                {
                    Kind::MergedLabels
                } else if raw.starts_with(['[', '［', '【']) {
                    Kind::UnknownBracketTag
                } else if raw.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    Kind::TranslatedLabel
                } else {
                    Kind::BareLabel
                };
                item.hint = "未替换，请核对代号及所属项目".into();
                report.suspect_items.push(item);
            }
        }
        if let Some((batch, file)) = source
            && batch.factor.is_some()
        {
            let preview = batch.preview_scaled(Segment {
                file,
                location: &self.location,
                text: &probe,
                context: self.context(),
            })?;
            for (range, value) in preview.exact.into_iter().zip(preview.originals) {
                let mut item = self.item(range.clone(), Kind::Exact);
                item.restored_to = Some(value.clone());
                item.is_amount = true;
                report.exact_items.push(item);
                self.edits.push((range, value));
            }
            for review in preview.review {
                let mut item = self.item(review.range, Kind::ScaledAmountInferred);
                item.is_amount = true;
                item.inferred_value = Some(review.inferred_value.to_string());
                item.hint = format!(
                    "标黄复核，推算为 {}，请核对尾数与合计，未改动原值",
                    review.suggestion
                );
                report.suspect_items.push(item);
            }
        }
        for (index, item) in report.suspect_items.iter_mut().enumerate().skip(first) {
            item.index = index;
            item.suggestion = infer(&self.text, item, tags);
        }
        self.edits.sort_by_key(|e| e.0.start);
        Ok(())
    }
}
impl Project {
    pub fn batch_for_filename(&self, name: &str, input: Input<'_>) -> Result<Option<Id>> {
        let Some(code) = crate::quick::parse_code(std::path::Path::new(name)) else {
            return Ok(None);
        };
        let data = returned_data(input)?;
        let hash = Input {
            data: &data,
            ..input
        }
        .hash();
        let mut ids: Vec<_> = self
            .batches()
            .iter()
            .filter(|b| b.legacy_short_code.as_ref() == Some(&code))
            .map(|b| b.id)
            .collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let exact: Vec<_> = self
            .0
            .documents
            .iter()
            .filter(|d| d.output == hash)
            .map(|d| d.batch)
            .collect();
        if !exact.is_empty() {
            let common: Vec<_> = ids
                .iter()
                .copied()
                .filter(|id| exact.contains(id))
                .collect();
            if common.is_empty() {
                ids.extend(exact)
            } else {
                ids = common
            }
        }
        ids.sort();
        ids.dedup();
        if ids.len() > 1 {
            return Err(Error::Selection(ids));
        }
        Ok(ids.pop())
    }
    fn select_source(
        &self,
        input: Input<'_>,
        choice: Selection,
    ) -> Result<Option<(&Batch, Fingerprint)>> {
        let hash = input.hash();
        let records = &self.0.documents;
        let mut candidates = vec![];
        let mut exact = vec![];
        // 回传另存会改变哈希。唯一金额代号比猜测最近一次缩放批次可靠。
        let matching = records.iter().find(|r| r.output == hash && r.csv.is_some());
        let mut initial = Plan::read(input, Stage::Restore, matching)?;
        let labels: BTreeSet<_> = initial
            .blocks
            .iter()
            .flat_map(|b| LABEL.find_iter(&b.text))
            .map(|m| canonical(m.as_str()))
            .collect();
        // 另存后指纹变化，曾改名的代号需要绑定历史批次，不能套用当前全称。
        let changed_label = records
            .iter()
            .any(|r| r.previous.keys().any(|k| labels.contains(k)));
        let tokens: BTreeSet<_> = labels
            .into_iter()
            .filter(|t| crate::ner::NUMERIC_TAG.is_match(t))
            .collect();
        let mut tagged = vec![];
        let mut numeric = false;
        for b in &initial.blocks {
            if !b.numeric && !amount::detect(&b.text, b.context()).is_ok_and(|a| a.is_empty()) {
                numeric = true;
                break;
            }
        }
        for batch in self
            .batches()
            .iter()
            .filter(|b| choice.batch.is_none_or(|id| id == b.id))
        {
            for &file in &batch.files {
                if choice.file.is_some_and(|f| file != f) {
                    continue;
                }
                if records
                    .iter()
                    .any(|r| r.batch == batch.id && r.file == file && r.output == hash)
                {
                    exact.push((batch, file));
                }
                if batch
                    .indicators
                    .iter()
                    .any(|n| n.file == file && tokens.contains(&n.exported))
                    || batch.amounts.iter().any(|a| {
                        a.file == file && a.mode == AmountMode::Mask && tokens.contains(&a.exported)
                    })
                {
                    tagged.push((batch, file));
                }
                let sheet = records.iter().any(|r| {
                    r.batch == batch.id
                        && r.file == file
                        && matches!(input.format, Format::Xlsx | Format::Csv)
                        && (!r.columns.is_empty() || !r.names.is_empty())
                });
                if choice.batch.is_some()
                    || choice.file.is_some()
                    || sheet
                    || changed_label
                    || (numeric && batch.factor.is_some())
                {
                    candidates.push((batch, file))
                }
            }
        }
        if !exact.is_empty() {
            // 不同原件可能只在已剥离的属性、作者或图片上有区别。
            if matches!(input.format, Format::Pptx | Format::Csv)
                && exact.iter().any(|(_, f)| *f != exact[0].1)
            {
                return Err(Error::Selection(exact.iter().map(|(b, _)| b.id).collect()));
            }
            // 同一代号改过全称时，新旧源文件可以生成完全相同的字节。不可按先后猜归属。
            let mut maps = exact.iter().filter_map(|(b, f)| {
                records
                    .iter()
                    .find(|r| r.batch == b.id && r.file == *f)
                    .map(|r| (&r.previous, &r.variants))
            });
            if let Some(first) = maps.next()
                && maps.any(|m| m != first)
            {
                return Err(Error::Selection(exact.iter().map(|(b, _)| b.id).collect()));
            }
            if exact.iter().all(|(b, _)| b.legacy_short_code.is_none()) {
                return Ok(Some(exact[0]));
            }
            candidates = exact;
        } else {
            if choice.batch.is_none()
                && choice.file.is_none()
                && self.batches().iter().any(|b| b.legacy_short_code.is_some())
            {
                // 回传另存可能丢失指纹。只在碰到极速批次能解释的代号时要求选择。
                // 仅检测是否命中，合并后的键集合绝不能作为写回映射。
                let mut keys = BTreeMap::new();
                for batch in self
                    .batches()
                    .iter()
                    .filter(|b| b.legacy_short_code.is_some())
                {
                    for k in batch
                        .legacy_tags
                        .keys()
                        .chain(batch.indicators.iter().map(|n| &n.exported))
                        .chain(
                            batch
                                .amounts
                                .iter()
                                .filter(|a| a.mode == AmountMode::Mask)
                                .map(|a| &a.exported),
                        )
                    {
                        keys.insert(k.clone(), (String::new(), false));
                    }
                }
                for block in &mut initial.blocks {
                    let mut probe = Report::default();
                    block.restore(&keys, None, &mut probe)?;
                    if !block.edits.is_empty()
                        || probe
                            .suspect_items
                            .iter()
                            .any(|i| i.suggestion.suggested_tag.is_some())
                    {
                        return Err(Error::Selection(
                            self.batches().iter().map(|b| b.id).collect(),
                        ));
                    }
                }
            }
            if !tagged.is_empty() {
                candidates = tagged;
            }
        }
        if let Some((b, _)) = candidates.first()
            && b.legacy_short_code.is_some()
            && candidates.iter().all(|(other, _)| other.id == b.id)
            && !matches!(input.format, Format::Xlsx | Format::Csv)
        {
            return Ok(Some(candidates[0]));
        }
        match candidates.as_slice() {
            [] if choice.batch.is_none() && choice.file.is_none() => Ok(None),
            [] => Err(Error::Invalid),
            [one] => Ok(Some(*one)),
            _ => Err(Error::Selection(
                candidates.into_iter().map(|(b, _)| b.id).collect(),
            )),
        }
    }
    pub fn doc_preview_restore(&self, input: Input<'_>, choice: Selection) -> Result<Restored> {
        self.restore_confirmed(input, choice, &[])
    }

    pub fn restore_confirmed(
        &self,
        input: Input<'_>,
        choice: Selection,
        checks: &[ConfirmedSuspect],
    ) -> Result<Restored> {
        let data = returned_data(input)?;
        let input = Input {
            data: &data,
            ..input
        };
        let source = self.select_source(input, choice)?;
        let record = source.and_then(|(b, f)| {
            self.0
                .documents
                .iter()
                .find(|r| r.batch == b.id && r.file == f)
        });
        let mut plan = Plan::read(input, Stage::Restore, record)?;
        let legacy = source
            .map(|(b, _)| b)
            .filter(|b| b.legacy_short_code.is_some());
        let mut tags = legacy
            .map_or_else(|| self.restore_tags(), |b| b.legacy_tags.clone())
            .into_iter()
            .map(|(k, v)| (k, (v, false)))
            .collect::<BTreeMap<_, _>>();
        for b in self.batches() {
            if b.legacy_short_code.is_some() != legacy.is_some()
                || legacy.is_some_and(|l| l.id != b.id)
            {
                continue;
            }
            for n in &b.indicators {
                if choice.batch.is_none_or(|id| b.id == id)
                    && choice.file.is_none_or(|f| n.file == f)
                    && tags
                        .insert(n.exported.clone(), (n.original.clone(), false))
                        .is_some()
                {
                    return Err(Error::conflict(crate::ConflictKind::AmountTag));
                }
            }
            for a in &b.amounts {
                if a.mode == AmountMode::Mask
                    && choice.batch.is_none_or(|id| b.id == id)
                    && choice.file.is_none_or(|f| a.file == f)
                    && tags
                        .insert(a.exported.clone(), (a.original.clone(), true))
                        .is_some()
                {
                    return Err(Error::conflict(crate::ConflictKind::AmountTag));
                }
            }
        }
        if let Some(r) = record {
            for (tag, value) in &r.previous {
                tags.insert(tag.clone(), (value.clone(), false));
            }
        }
        let mut report = Report {
            word_revisions_preserved: (input.format == Format::Docx)
                .then_some(plan.risks.revisions > 0),
            ..Default::default()
        };
        let exact_record = record.filter(|r| !r.variants.is_empty() && r.output == input.hash());
        for b in &mut plan.blocks {
            let start = report.exact_items.len();
            b.restore(&tags, source, &mut report)?;
            if let Some(variants) = exact_record.and_then(|r| r.variants.get(&b.location)) {
                let mut indices = BTreeMap::new();
                for ((_, value), item) in b.edits.iter_mut().zip(&mut report.exact_items[start..]) {
                    if let Some(tag) = item.canonical_tag.as_deref()
                        && let Some(values) = variants.get(tag)
                    {
                        let i = indices.entry(tag).or_insert(0);
                        *value = values.get(*i).ok_or(Error::Invalid)?.clone();
                        item.restored_to = Some(value.clone());
                        *i += 1;
                    }
                }
            }
        }
        // 只接受本次重新解析也能唯一推断的区间。位置不唯一时禁止猜测。
        let mut used = BTreeSet::new();
        for check in checks {
            let item = report
                .suspect_items
                .get(check.index)
                .ok_or(Error::SuspectMismatch)?;
            let mut blocks = plan
                .blocks
                .iter_mut()
                .filter(|b| b.location == check.location);
            let block = blocks.next().ok_or(Error::SuspectMismatch)?;
            if blocks.next().is_some()
                || !used.insert(check.index)
                || item.location != check.location
                || item.kind != check.kind
                || item.range != check.range
                || !item.suggestion.confirmable
                || item.suggestion.suggested_replacement.as_ref() != Some(&check.replacement)
                || block.text.get(check.range.clone()) != Some(check.matched_text.as_str())
                || block
                    .edits
                    .iter()
                    .any(|(r, _)| r.start < check.range.end && check.range.start < r.end)
            {
                return Err(Error::SuspectMismatch);
            }
            block
                .edits
                .push((check.range.clone(), check.replacement.clone()));
        }
        if !used.is_empty() {
            for b in &mut plan.blocks {
                b.edits.sort_by_key(|e| e.0.start);
            }
            (report.confirmed_suspect_items, report.suspect_items) = report
                .suspect_items
                .into_iter()
                .partition(|i| used.contains(&i.index));
        }
        report.total_exact_count = report.exact_items.len();
        report.total_variant_count = report.variant_items.len();
        report.total_suspect_count = report.suspect_items.len();
        let data = if let Some(r) = record.filter(|r| checks.is_empty() && r.output == input.hash())
        {
            match (input.format, &r.pptx) {
                (Format::Pptx, Some(archive)) => archive.restore(input.data, r.file)?,
                (Format::Csv, _) => {
                    let bytes = plan.write(input)?.1;
                    if Fingerprint::from(Sha256::digest(&bytes)) != r.file {
                        return Err(Error::conflict(crate::ConflictKind::Overlap));
                    }
                    bytes
                }
                _ => plan.write(input)?.1,
            }
        } else {
            plan.write(input)?.1
        };
        Ok(Restored { data, report })
    }
    pub fn doc_save_restored(&mut self, input: Input<'_>, choice: Selection) -> Result<Restored> {
        self.save_confirmed(input, choice, &[])
    }
    pub fn text_restore_inline(
        &mut self,
        text: &str,
        choice: Selection,
        record: bool,
    ) -> Result<Restored> {
        let input = Input {
            format: Format::Txt,
            data: text.as_bytes(),
            policy: &Policy::default(),
        };
        if record {
            self.doc_save_restored(input, choice)
        } else {
            self.doc_preview_restore(input, choice)
        }
    }
}

impl Project {
    pub(crate) fn restore_tags(&self) -> BTreeMap<String, String> {
        let mut tags = BTreeMap::new();
        for a in self.entities().iter().flat_map(|e| &e.aliases) {
            if let Some(t) = &a.tag {
                tags.insert(t.clone(), a.original.clone());
            }
        }
        for (base, words) in &self.0.spellings {
            for (i, word) in words.iter().enumerate() {
                tags.insert(crate::text::variant_tag(base, i + 1), word.clone());
            }
        }

        tags
    }
    pub fn save_confirmed(
        &mut self,
        input: Input<'_>,
        choice: Selection,
        checks: &[ConfirmedSuspect],
    ) -> Result<Restored> {
        let result = self.restore_confirmed(input, choice, checks)?;
        self.record(Operation::Restored);
        Ok(result)
    }
}

#[derive(Default, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub context_snippet: String,
    pub highlight_start: usize,
    pub highlight_end: usize,
    pub suggested_tag: Option<String>,
    pub suggested_replacement: Option<String>,
    pub confirmable: bool,
    pub unconfirmable_reason: Option<String>,
    pub ambiguous_candidates: Vec<String>,
}
#[derive(Clone)]
pub struct ConfirmedSuspect {
    pub index: usize,
    pub location: String,
    pub range: Range<usize>,
    pub matched_text: String,
    pub kind: Kind,
    pub replacement: String,
}
impl Drop for ConfirmedSuspect {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.location.zeroize();
        self.matched_text.zeroize();
        self.replacement.zeroize();
    }
}
impl Item {
    pub fn confirmation(&self) -> Option<ConfirmedSuspect> {
        self.suggestion.confirmable.then(|| self.suspect_record())
    }
    pub fn suspect_record(&self) -> ConfirmedSuspect {
        ConfirmedSuspect {
            index: self.index,
            location: self.location.clone(),
            range: self.range.clone(),
            matched_text: self.matched_text.clone(),
            kind: self.kind,
            replacement: self
                .suggestion
                .suggested_replacement
                .clone()
                .unwrap_or_default(),
        }
    }
}

fn infer(text: &str, item: &Item, tags: &BTreeMap<String, (String, bool)>) -> Suggestion {
    let raw = &item.matched_text;
    let start = text[..item.range.start]
        .char_indices()
        .rev()
        .nth(31)
        .map_or(0, |(i, _)| i);
    let end = text[item.range.end..]
        .char_indices()
        .nth(32)
        .map_or(text.len(), |(i, _)| item.range.end + i);
    let highlight_start = text[start..item.range.start].encode_utf16().count();
    let mut s = Suggestion {
        context_snippet: text[start..end].replace(['\r', '\n'], " "),
        highlight_start,
        highlight_end: highlight_start + raw.encode_utf16().count(),
        unconfirmable_reason: Some("当前项目/记录中未登记该代号".into()),
        ..Default::default()
    };
    let (tag, value) = match item.kind {
        Kind::BareLabel => {
            let k = format!("[{}]", canonical(raw));
            let Some((v, _)) = tags.get(&k) else { return s };
            (k, v.clone())
        }
        Kind::TranslatedLabel => {
            let mut words = raw.split_whitespace();
            let prefix = match words
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "company" => "公司",
                "organization" => "机构",
                "person" => "人员",
                "amount" => "金额",
                "ratio" => "比率",
                "quantity" => "数值",
                _ => return s,
            };
            let base = format!(
                "{prefix}{}",
                words.next().unwrap_or_default().to_ascii_uppercase()
            );
            let k = format!("[{base}]");
            let Some((v, _)) = tags.get(&k) else { return s };
            let english = format!("[{base}英文名");
            let names: Vec<_> = tags
                .range(english.clone()..)
                .take_while(|(t, _)| t.starts_with(&english))
                .filter(|(t, _)| {
                    t[english.len()..t.len() - 1]
                        .chars()
                        .all(|c| c.is_ascii_digit())
                })
                .map(|(_, (v, _))| v.clone())
                .collect();
            if !names.is_empty() {
                s.suggested_tag = Some(k);
                s.ambiguous_candidates.push(v.clone());
                s.ambiguous_candidates.extend(names);
                s.unconfirmable_reason =
                    Some("该实体同时登记了中文与英文名称，请导出后人工选择".into());
                return s;
            }
            (k, v.clone())
        }
        Kind::MergedLabels => {
            let prefix = raw.trim_end_matches(|c: char| {
                c.is_ascii_uppercase() || c.is_whitespace() || matches!(c, '、' | ',' | '，' | '/')
            });
            let mut keys = String::new();
            let mut values = String::new();
            for part in raw[prefix.len()..].split_inclusive(['、', ',', '，', '/']) {
                let letters = part.trim_start().trim_end_matches(['、', ',', '，', '/']);
                let k = format!("[{prefix}{letters}]");
                let Some((v, _)) = tags.get(&k) else { return s };
                keys.push_str(&part.replacen(letters, &k, 1));
                values.push_str(&part.replacen(letters, v, 1));
            }
            (keys, values)
        }
        Kind::ScaledAmountInferred => {
            s.unconfirmable_reason = Some("推算金额仅供核对，请人工检查尾数与合计".into());
            return s;
        }
        _ => return s,
    };
    s.confirmable = true;
    s.suggested_tag = Some(tag);
    s.suggested_replacement = Some(value);
    s.unconfirmable_reason = None;
    s
}
