//! 金额预览、同批次处理及回传核验。只接受正文片段或已确认的常量单元格。
mod detect;
mod math;
mod upper;

use crate::{
    Error, Result,
    model::{AmountEntry, AmountMode, Batch, Fingerprint, Id, Project},
};
pub use detect::detect;
pub(crate) use detect::{anchor_label, decimal};
use regex::Regex;
use rust_decimal::Decimal;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
    sync::LazyLock,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Unit {
    One = 0,
    Thousand = 3,
    TenThousand = 4,
    HundredThousand = 5,
    Million = 6,
    TenMillion = 7,
    HundredMillion = 8,
    Trillion = 12,
}

#[derive(Clone, Copy, Default)]
pub enum Context<'a> {
    #[default]
    Text,
    /// 未勾选 CSV 列只处理法定或公开锚点。
    UnselectedColumn,
    ConfirmedColumn {
        unit: Unit,
        label: &'a str,
    },
}

impl Context<'_> {
    fn formula(self, text: &str) -> bool {
        matches!(self, Self::ConfirmedColumn { .. }) && text.trim_start().starts_with('=')
    }
}

#[derive(Clone, Copy, Default)]
pub enum DocumentKind {
    #[default]
    Legal,
    Financial,
}

impl DocumentKind {
    pub fn recommended_mode(self) -> AmountMode {
        match self {
            Self::Legal => AmountMode::Mask,
            Self::Financial => AmountMode::Scale,
        }
    }
}

#[derive(Debug)]
pub struct Amount {
    pub range: Range<usize>,
    pub original: String,
    pub value: Decimal,
    pub unit: Unit,
    pub currency: String,
    pub upper: bool,
    pub anchor_reason: Option<&'static str>,
    /// 同一片段内唯一，两个相邻成员共享。
    pub paired_group: Option<usize>,
    span: Range<usize>,
}

impl Amount {
    fn render(&self, value: Decimal) -> Result<String> {
        let digits = if self.upper {
            upper::render(value)?
        } else {
            let old = &self.original[self.span.clone()];
            let mut s = value.abs().to_string();
            if old.contains([',', '，']) {
                let end = s.find('.').unwrap_or(s.len());
                for i in (1..end).rev().filter(|i| (end - i).is_multiple_of(3)) {
                    s.insert(i, ',');
                }
            }
            if old.chars().any(|ch| ('０'..='９').contains(&ch)) {
                s = s
                    .chars()
                    .map(|ch| char::from_u32(ch as u32 + 0xfee0).unwrap())
                    .collect();
            }
            if old.contains('角') {
                s.push('元');
            }
            s
        };
        let mut text = self.original.clone();
        text.replace_range(self.span.clone(), &digits);
        Ok(text)
    }
}

/// 对一组只做一次舍入。小写显示精度比“分”更细时，以分为共同精度。
fn converted(hits: &[Amount], i: usize, k: Decimal, inverse: bool) -> Result<Decimal> {
    let hit = &hits[i];
    let Some(id) = hit.paired_group else {
        return math::convert(hit.value, k, inverse);
    };
    let small = if !hit.upper {
        hit
    } else if i > 0 && hits[i - 1].paired_group == Some(id) {
        &hits[i - 1]
    } else {
        &hits[i + 1]
    };
    let mut x = small.value;
    let places = small.unit as u32;
    x.rescale(x.scale().min(places + 2));
    if x != small.value {
        return Err(Error::Amount);
    }
    let mut y = math::convert(x, k, inverse)?;
    if hit.upper {
        math::shift(y, places)
    } else {
        y.rescale(small.value.scale());
        if y.scale() != small.value.scale() {
            return Err(Error::Amount);
        }
        Ok(y)
    }
}

#[derive(Clone, Copy)]
pub struct Segment<'a> {
    /// 原文件 SHA-256。回传时使用外发记录中的原文件标识。
    pub file: Fingerprint,
    /// 同一文件内唯一，例如 Sheet1!C12。
    pub location: &'a str,
    pub text: &'a str,
    pub context: Context<'a>,
}

pub struct Processed {
    pub batch_id: Id,
    pub texts: Vec<String>,
}

static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[金额[0-9]+\]").unwrap());

impl Project {
    /// 所有片段校验成功后一次性记录批次。调用方保存 Vault 后才可发布文本。
    pub fn process_amounts(
        &mut self,
        segments: &[Segment<'_>],
        mode: AmountMode,
        scale_risk_confirmed: bool,
        note: String,
    ) -> Result<Processed> {
        if mode == AmountMode::Scale && !scale_risk_confirmed {
            return Err(Error::ScaleRisk);
        }
        // 自检发现缩放值落入年份、日期等排除区间时，整批换系数。失败草稿从不入账。
        for _ in 0..32 {
            match self.process_once(segments, mode, note.clone()) {
                Err(Error::Conflict {
                    kind: crate::ConflictKind::AmountRoundtrip,
                    ..
                }) if mode == AmountMode::Scale => continue,
                result => return result,
            }
        }
        Err(Error::conflict(crate::ConflictKind::AmountRoundtrip))
    }
    fn process_once(
        &mut self,
        segments: &[Segment<'_>],
        mode: AmountMode,
        note: String,
    ) -> Result<Processed> {
        let mut draft = self.begin_batch(mode, note)?;
        let batch_id = draft.batch().id;
        let mut locations = BTreeSet::new();
        let mut texts = Vec::with_capacity(segments.len());
        // 项目内不复用标签，选错批次时不能把别批的代号还原为本批原文。
        let mut serial = self
            .batches()
            .iter()
            .flat_map(|b| &b.amounts)
            .filter(|e| e.mode == AmountMode::Mask)
            .filter_map(|e| {
                e.exported
                    .strip_prefix("[金额")?
                    .strip_suffix(']')?
                    .parse::<u64>()
                    .ok()
            })
            .max()
            .unwrap_or_default();
        for segment in segments {
            let Segment {
                file,
                location,
                text,
                context,
            } = *segment;
            if location.trim().is_empty()
                || !locations.insert((file, location))
                || TAG.is_match(text)
            {
                return Err(Error::conflict(crate::ConflictKind::AmountTag));
            }
            draft.add_file(file);
            let first = draft.batch().amounts.len();
            let hits = detect::scan(text, context, mode != AmountMode::Mask)?;
            let mut output = String::with_capacity(text.len());
            let mut cursor = 0;
            for (i, hit) in hits.iter().enumerate() {
                let public_anchor = hit.anchor_reason.is_some();
                let mode = if public_anchor {
                    AmountMode::Mask
                } else {
                    mode
                };
                let exported = match mode {
                    AmountMode::Mask => {
                        serial = serial.checked_add(1).ok_or(Error::Amount)?;
                        format!("[金额{serial}]")
                    }
                    AmountMode::Pass => hit.original.clone(),
                    AmountMode::Scale => hit.render(converted(
                        &hits,
                        i,
                        draft.batch().factor.ok_or(Error::Invalid)?,
                        false,
                    )?)?,
                };
                // 原显示精度可能让非零小额舍入回原值。丢弃草稿，沿用整批换系数上限。
                if mode == AmountMode::Scale && !hit.value.is_zero() && exported == hit.original {
                    return Err(Error::conflict(crate::ConflictKind::AmountRoundtrip));
                }
                output.push_str(&text[cursor..hit.range.start]);
                output.push_str(&exported);
                cursor = hit.range.end;
                draft.add_amount(AmountEntry {
                    file,
                    location: position(location, hit, i),
                    original: hit.original.clone(),
                    exported,
                    mode,
                    public_anchor,
                });
            }
            output.push_str(&text[cursor..]);
            // 在提交前验证当前片段，防止格式变化使识别结果丢失或新增。
            let batch = draft.batch();
            let check = preview(
                Segment {
                    text: &output,
                    ..*segment
                },
                &batch.amounts[first..],
                batch.factor,
                true,
            )?;
            if check.text != text || !check.review.is_empty() {
                return Err(Error::conflict(crate::ConflictKind::AmountRoundtrip));
            }
            texts.push(output);
        }
        self.export(draft)?;
        Ok(Processed { batch_id, texts })
    }
}

pub(crate) fn position(location: &str, hit: &Amount, i: usize) -> String {
    format!("{location}#{}@{}", i + 1, hit.unit as u32)
}

#[derive(Debug)]
pub struct Inferred {
    pub range: Range<usize>,
    pub matched_text: String,
    pub inferred_value: Decimal,
    pub suggestion: String,
}

#[derive(Debug)]
pub struct Preview {
    /// 仅精确项被替换，推算项保留回传原文。
    pub text: String,
    pub exact: Vec<Range<usize>>,
    pub(crate) originals: Vec<String>,
    pub review: Vec<Inferred>,
}

impl Batch {
    /// 在调用方已选定的批次中查表，禁止跨批猜测系数。
    pub fn preview_amount_restore(&self, segment: Segment<'_>) -> Result<Preview> {
        if !self.files.contains(&segment.file) || segment.location.trim().is_empty() {
            return Err(Error::Invalid);
        }
        preview(segment, &self.amounts, self.factor, true)
    }
    // 文档层已逐项处理精确、变体和陌生代号，此处只查同批次缩放项。
    pub(crate) fn preview_scaled(&self, segment: Segment<'_>) -> Result<Preview> {
        preview(segment, &self.amounts, self.factor, false)
    }
}

fn preview(
    segment: Segment<'_>,
    entries: &[AmountEntry],
    factor: Option<Decimal>,
    resolve_tags: bool,
) -> Result<Preview> {
    let Segment {
        file,
        location,
        text,
        context,
    } = segment;
    if context.formula(text) {
        return Ok(Preview {
            text: text.to_owned(),
            exact: vec![],
            originals: vec![],
            review: vec![],
        });
    }
    let mut tags = BTreeMap::new();
    let mut scaled: BTreeMap<_, VecDeque<_>> = BTreeMap::new();
    for entry in entries.iter().filter(|e| e.file == file) {
        match entry.mode {
            AmountMode::Mask => {
                if tags
                    .insert(entry.exported.as_str(), entry.original.as_str())
                    .is_some()
                {
                    return Err(Error::conflict(crate::ConflictKind::AmountTag));
                }
            }
            AmountMode::Scale => {
                if let Some((prefix, unit)) = entry.location.rsplit_once('@')
                    && let Some((source, _)) = prefix.rsplit_once('#')
                    && source == location
                {
                    let power = unit.parse::<u32>().map_err(|_| Error::Invalid)?;
                    scaled
                        .entry((power, entry.exported.as_str()))
                        .or_default()
                        .push_back(entry.original.as_str());
                }
            }
            AmountMode::Pass => {}
        }
    }
    let mut replacements = vec![];
    for m in TAG.find_iter(text).filter(|_| resolve_tags) {
        let original = tags
            .get(m.as_str())
            .ok_or(Error::conflict(crate::ConflictKind::AmountTag))?;
        replacements.push((m.range(), *original));
    }
    let mut review = vec![];
    if let Some(k) = factor {
        let hits = detect::scan(text, context, false)?;
        // Word 金额缩放结果可能恰好落入年份排除范围。仅在文件、位置和外发值
        // 三者均精确相符时按映射恢复，绝不对未选择的年份做反向推算。
        if !resolve_tags
            && hits.is_empty()
            && matches!(context, Context::UnselectedColumn)
            && scaled.len() == 1
            && let Some(((_, value), originals)) = scaled.first_key_value()
            && *value == text.trim()
            && originals.len() == 1
        {
            let start = text.len() - text.trim_start().len();
            replacements.push((start..start + value.len(), originals[0]));
        }
        for (i, hit) in hits.iter().enumerate() {
            if hit.anchor_reason.is_some() {
                continue;
            }
            if let Some(original) = scaled
                .get_mut(&(hit.unit as u32, hit.original.as_str()))
                .and_then(VecDeque::pop_front)
            {
                replacements.push((hit.range.clone(), original));
            } else {
                let value = converted(&hits, i, k, true)?;
                review.push(Inferred {
                    range: hit.range.clone(),
                    matched_text: hit.original.clone(),
                    inferred_value: value,
                    suggestion: hit.render(value)?,
                });
            }
        }
    }
    replacements.sort_by_key(|(range, _)| range.start);
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut exact = vec![];
    let mut originals = vec![];
    for (range, original) in replacements {
        if range.start < cursor {
            return Err(Error::conflict(crate::ConflictKind::Overlap));
        }
        output.push_str(&text[cursor..range.start]);
        output.push_str(original);
        cursor = range.end;
        exact.push(range);
        originals.push(original.to_string());
    }
    output.push_str(&text[cursor..]);
    Ok(Preview {
        text: output,
        exact,
        originals,
        review,
    })
}
