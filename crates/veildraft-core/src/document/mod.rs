//! 字节输入与输出。应用层持有路径、会话、持久化及发布权限。
mod codec;
mod mask_plan;
pub use mask_plan::*;
mod numeric;
pub use numeric::{NumericCounts, NumericEntry, NumericKind, NumericMode};
mod office;
#[cfg(feature = "pdf")]
mod pdf;
mod restore;
mod reverse;
mod scan;
mod table;
pub mod view;
use crate::{
    Error, Result,
    amount::{self, Context, Segment, Unit},
    model::{AmountMode, Fingerprint, Id, Project, normalized},
    ner::Detection,
};
#[cfg(feature = "pdf")]
pub use pdf::bind_pdfium;
pub use restore::*;
pub use scan::Leak;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

pub const AI_NOTICE: &str = "【脱敏代号说明】以下内容中的方括号代号（如 [公司A]、[公司A简称]、[人员A]、[金额1]）代表已隐去的真实信息。请你在回答和改写时原样保留所有方括号及里面的字样，不要翻译成英文，不要把方括号改成【】或去掉，也不要把多个代号合并缩写。";
pub fn for_ai(text: &str, notice: bool) -> String {
    if notice {
        format!("{AI_NOTICE}\n\n{text}")
    } else {
        text.into()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Docx,
    Xlsx,
    Pptx,
    Csv,
    Txt,
    Md,
    Pdf,
}
impl Format {
    pub fn parse(name: &str) -> Result<Self> {
        match name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "docx" => Ok(Self::Docx),
            "pptx" => Ok(Self::Pptx),
            "csv" => Ok(Self::Csv),
            "xlsx" => Ok(Self::Xlsx),
            "txt" => Ok(Self::Txt),
            "md" => Ok(Self::Md),
            #[cfg(feature = "pdf")]
            "pdf" => Ok(Self::Pdf),
            "ppt" | "pptm" | "xlsm" | "xls" | "doc" | "docm" | "xlsb" => Err(Error::Legacy),
            _ => Err(Error::Document),
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum PdfMode {
    #[default]
    Text,
    Markdown,
    Blackout(u16),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Images {
    Remove,
    KeepConfirmed,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Revisions {
    Mask,
    Strip,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WorkbookPolicy {
    Mask,
    Strip,
}
pub type Columns = BTreeMap<String, BTreeSet<String>>;
#[derive(Clone, Default)]
pub struct Policy {
    pub columns: Columns,
    pub word_columns: Option<Columns>,
    pub images: Option<Images>,
    pub revisions: Option<Revisions>,
    pub strip_ole: bool,
    pub workbooks: Option<WorkbookPolicy>,
    pub mask_sheet_names: bool,
    pub pdf: PdfMode,
    pub encoding: Option<Encoding>,
}
pub use codec::Encoding;
#[derive(Clone, Copy)]
pub struct Input<'a> {
    pub format: Format,
    pub data: &'a [u8],
    pub policy: &'a Policy,
}
impl Input<'_> {
    pub fn hash(&self) -> Fingerprint {
        Sha256::digest(self.data).into()
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    pub batch: Id,
    pub file: Fingerprint,
    pub(crate) output: Fingerprint,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) previous: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) variants: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pptx: Option<reverse::Archive>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    csv: Option<Encoding>,
    columns: Columns,
    numeric: BTreeSet<String>,
    names: BTreeMap<String, String>,
}
#[derive(Default)]
pub struct Sheet {
    pub name: String,
    pub hidden: bool,
    pub columns: BTreeMap<String, Column>,
}
#[derive(Default)]
pub struct Column {
    pub numeric_kind: NumericKind,
    pub label: String,
    pub count: usize,
    pub suggested: bool,
    pub anchor_count: usize,
}
pub struct CsvInfo {
    pub delimiter: char,
    pub encoding: Encoding,
    pub bom: bool,
    pub rows: usize,
    pub columns: usize,
    pub has_header: bool,
}
#[derive(Default)]
pub struct Risks {
    pub counts: NumericCounts,
    pub word_tables: Vec<Sheet>,
    pub csv: Option<CsvInfo>,
    pub notes_slides: usize,
    pub chart_caches: usize,
    pub images: Vec<String>,
    pub embedded: Vec<String>,
    /// 已通过嵌套工作簿解析的 embedded 子集。其他附件沿用阻断策略。
    pub workbooks: Vec<String>,
    pub hidden: Vec<String>,
    pub revisions: usize,
    pub comments: usize,
    pub formulas: usize,
    pub pages: usize,
    pub collisions: Vec<String>,
    pub sheets: Vec<Sheet>,
}
pub struct Inspection {
    pub file: Fingerprint,
    pub risks: Risks,
    pub fragments: Vec<Fragment>,
    pub recommended: AmountMode,
}
/// 全文视图使用的扫描原文。候选、归属和处置只由 MaskPlan 保存。
pub struct ScannedText(zeroize::Zeroizing<String>);
impl ScannedText {
    pub fn text(&self) -> &str {
        &self.0
    }
}
impl Fragment {
    pub fn scanned_text(&self) -> ScannedText {
        ScannedText(zeroize::Zeroizing::new(self.text.clone()))
    }
}

pub struct Fragment {
    pub location: String,
    pub text: String,
    pub candidates: Detection,
    pub amounts: Vec<amount::Amount>,
}
pub struct Diff {
    pub location: String,
    pub before: String,
    pub after: String,
    pub count: usize,
}
pub struct Output {
    pub data: Vec<u8>,
    pub format: Format,
    pub file: Fingerprint,
    pub diff: Vec<Diff>,
    pub amounts: usize,
    pub candidates: Vec<Fragment>,
    pub anchors: usize,
}
pub struct Export {
    pub batch: Id,
    pub files: Vec<Output>,
}
/// 应用层仅缓存此对象，绝不能序列化到前端。预览和提交共用同一批次。
pub struct MaskPreview {
    base: Fingerprint,
    next: Project,
    output: Export,
}
impl std::ops::Deref for MaskPreview {
    type Target = Export;
    fn deref(&self) -> &Export {
        &self.output
    }
}
impl MaskPreview {
    pub fn commit(self, project: &mut Project) -> Result<Export> {
        if self.base != project.document_state()? {
            return Err(Error::Stale);
        }
        *project = self.next;
        Ok(self.output)
    }
}
#[derive(Clone)]
pub struct LowConfidenceMeta {
    pub suggested_kind: crate::model::Kind,
    pub suggested_form: crate::model::Form,
    pub linked_entity_original: Option<String>,
    pub source: &'static str,
}
#[derive(Clone)]
pub struct Options {
    pub ratio_mode: NumericMode,
    pub quantity_mode: NumericMode,
    pub confirmed_hints: BTreeMap<String, LowConfidenceMeta>,
    pub mode: AmountMode,
    pub scale_confirmed: bool,
    pub note: String,
    /// 只接受本次扫描命中并逐项确认的普通实体。黑名单与金额不可放行。
    pub public: BTreeSet<String>,
    /// 本批取消替换的原文，按 NFKC 比较，不改变项目或全局选择。
    pub excluded_originals: BTreeSet<String>,
    /// 默认保留公共机构，仅对本批明确选中的公共机构登记。
    pub included_public: BTreeSet<String>,
    /// 独立地区仅本批显式勾选时替换。
    pub included_regions: BTreeSet<String>,
    /// 仅含用户在本次摘要中主动勾选的疑似人名。
    pub confirmed_people: BTreeSet<String>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            ratio_mode: NumericMode::Pass,
            quantity_mode: NumericMode::Pass,
            mode: AmountMode::Mask,
            scale_confirmed: false,
            note: String::new(),
            public: BTreeSet::new(),
            excluded_originals: BTreeSet::new(),
            included_public: BTreeSet::new(),
            included_regions: BTreeSet::new(),
            confirmed_people: BTreeSet::new(),
            confirmed_hints: Default::default(),
        }
    }
}
fn yield_batch(i: usize) {
    if i > 0 && i.is_multiple_of(64) {
        std::thread::yield_now();
    }
}
type Edit = (Range<usize>, String);
#[derive(Default)]
struct Block {
    location: String,
    text: String,
    column: Option<(Unit, String)>,
    security: Option<crate::ner::security::Column>,
    edits: Vec<Edit>,
    xml: Option<office::Span>,
    numeric: bool,
    unselected_column: bool,
    field: Option<numeric::Field>,
    in_table: bool,
}
impl Block {
    fn context(&self) -> Context<'_> {
        match &self.column {
            Some((unit, label)) => Context::ConfirmedColumn { unit: *unit, label },
            None if self.unselected_column => Context::UnselectedColumn,
            None => Context::Text,
        }
    }
    fn result(&self) -> Result<String> {
        patch(&self.text, &self.edits)
    }
}
fn patch(text: &str, edits: &[Edit]) -> Result<String> {
    let mut out = String::new();
    let mut cursor = 0;
    for (r, value) in edits {
        if r.start < cursor || text.get(r.clone()).is_none() {
            return Err(Error::conflict(crate::ConflictKind::Overlap));
        }
        out.push_str(&text[cursor..r.start]);
        out.push_str(value);
        cursor = r.end;
    }
    out.push_str(&text[cursor..]);
    Ok(out)
}
#[derive(Default)]
struct Plan {
    risks: Risks,
    blocks: Vec<Block>,
    office: office::Package,
    codec: codec::Codec,
    table: table::Layout,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Inspect,
    Mask,
    Restore,
}
const MAX_INPUT_BYTES: usize = 128 * 1024 * 1024;
impl Plan {
    fn read(input: Input<'_>, stage: Stage, record: Option<&Record>) -> Result<Self> {
        if input.data.len() > MAX_INPUT_BYTES {
            return Err(Error::Document);
        }
        let mut plan = Self::default();
        match input.format {
            Format::Docx | Format::Xlsx | Format::Pptx => {
                office::read(input, stage, record, &mut plan)?
            }
            Format::Csv => table::read(input, stage, record, &mut plan)?,
            Format::Txt | Format::Md => {
                let (codec, text) = codec::decode(input.data, input.policy.encoding)?;
                plan.codec = codec;
                plan.blocks.push(Block {
                    location: "正文".into(),
                    text,
                    ..Default::default()
                });
            }
            #[cfg(not(feature = "pdf"))]
            Format::Pdf => return Err(Error::Document),
            #[cfg(feature = "pdf")]
            Format::Pdf => {
                if stage == Stage::Restore {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::RasterRestore,
                        part: None,
                    });
                }
                let pages = pdf::extract(input.data, &mut plan.risks)?;
                if stage == Stage::Mask
                    && matches!(input.policy.pdf, PdfMode::Blackout(_))
                    && !plan.risks.images.is_empty()
                    && input.policy.images != Some(Images::KeepConfirmed)
                {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::PdfImage,
                        part: None,
                    });
                }
                plan.risks.pages = pages.len();
                plan.blocks.push(Block {
                    location: "正文".into(),
                    text: pages.join("\n\u{c}\n"),
                    ..Default::default()
                });
            }
        }
        if plan.blocks.is_empty() {
            plan.blocks.push(Block {
                location: "正文".into(),
                ..Default::default()
            });
        }
        Ok(plan)
    }
    fn write(&self, input: Input<'_>) -> Result<(Format, Vec<u8>)> {
        let b = &self.blocks[0];
        Ok(match input.format {
            Format::Docx | Format::Xlsx | Format::Pptx => {
                (input.format, self.office.write(input.data, &self.blocks)?)
            }
            Format::Csv => (Format::Csv, self.table.write(&self.blocks, &self.codec)?),
            Format::Txt | Format::Md => (input.format, self.codec.encode(&b.result()?)?),
            #[cfg(not(feature = "pdf"))]
            Format::Pdf => return Err(Error::Document),
            #[cfg(feature = "pdf")]
            Format::Pdf => match input.policy.pdf {
                PdfMode::Blackout(dpi) => (Format::Pdf, pdf::blackout(input.data, b, dpi)?),
                PdfMode::Text => (Format::Txt, b.result()?.into_bytes()),
                PdfMode::Markdown => (Format::Md, b.result()?.into_bytes()),
            },
        })
    }
}
// 证券字段可能排在释义之前。只传递同文件中实际建立的绑定，不跨段拼接正文。
fn collect_aliases(text: &str, detection: &Detection, bound: &mut BTreeSet<String>) {
    for b in &detection.bindings {
        if b.form != crate::model::Form::Role {
            bound.insert(normalized(&text[b.alias.clone()]));
        }
    }
}

fn prefer_aliases(text: &str, detection: &mut Detection, bound: &BTreeSet<String>) {
    for h in &mut detection.hits {
        if h.kind == "security_name" {
            let key = normalized(&text[h.start..h.end]);
            if bound.contains(&key) {
                h.kind = "alias";
                h.review = key.chars().count() <= 2;
            }
        }
    }
}

impl Project {
    pub fn doc_inspect_files(&self, inputs: &[Input<'_>]) -> Vec<Result<Inspection>> {
        let index = crate::ner::DetectionIndex::new(self);
        let mut reports: Vec<_> = inputs
            .iter()
            .map(|&input| {
                let mut plan = Plan::read(input, Stage::Inspect, None)?;
                let mut fragments = vec![];
                for (i, b) in plan.blocks.into_iter().enumerate() {
                    yield_batch(i);
                    b.count_indicators(&mut plan.risks.counts);
                    if restore::collision(&b.text) {
                        plan.risks.collisions.push(b.location.clone())
                    }
                    let amounts = amount::detect(&b.text, b.context())?;
                    if b.in_table {
                        plan.risks.counts.table_amounts += amounts.len();
                    }
                    fragments.push(Fragment {
                        candidates: if b.numeric && b.security.is_none() {
                            Detection::default()
                        } else {
                            index.detect_cell(&b.text, b.security)
                        },
                        amounts,
                        location: b.location,
                        text: b.text,
                    });
                }
                let mut bound = BTreeSet::new();
                for f in &fragments {
                    collect_aliases(&f.text, &f.candidates, &mut bound);
                }
                for f in &mut fragments {
                    prefer_aliases(&f.text, &mut f.candidates, &bound);
                }
                Ok(Inspection {
                    file: input.hash(),
                    risks: plan.risks,
                    fragments,
                    recommended: if matches!(input.format, Format::Xlsx | Format::Csv) {
                        AmountMode::Scale
                    } else {
                        AmountMode::Mask
                    },
                })
            })
            .collect();
        crate::ner::refine_batch(
            &mut reports
                .iter_mut()
                .flatten()
                .flat_map(|i| &mut i.fragments)
                .map(|f| (f.text.as_str(), &mut f.candidates))
                .collect::<Vec<_>>(),
        );
        reports
    }
    fn document_state(&self) -> Result<Fingerprint> {
        let bytes =
            zeroize::Zeroizing::new(serde_json::to_vec(&self.0).map_err(|_| Error::Invalid)?);
        Ok(Sha256::digest(bytes.as_slice()).into())
    }
    pub fn doc_preview_mask(&self, inputs: &[Input<'_>], options: &Options) -> Result<MaskPreview> {
        let mut plan = MaskPlan::new(self)?;
        for inspection in self.doc_inspect_files(inputs) {
            let ins = inspection?;
            plan.include(ins.file, &ins.fragments)?;
        }
        plan.preview(self, inputs, options)
    }
    pub fn doc_export_masked(&mut self, inputs: &[Input<'_>], options: &Options) -> Result<Export> {
        self.doc_preview_mask(inputs, options)?.commit(self)
    }
    fn render_plan(
        &mut self,
        inputs: &[Input<'_>],
        options: &Options,
        mask: &MaskPlan,
        base: &Project,
    ) -> Result<Export> {
        if inputs.is_empty() {
            return Err(Error::Invalid);
        }
        if options.mode == AmountMode::Scale && !options.scale_confirmed {
            return Err(Error::ScaleRisk);
        }
        if !options.public.iter().all(|word| {
            self.entities().iter().any(|e| {
                e.active
                    && !e.from_blocklist()
                    && e.aliases
                        .iter()
                        .any(|a| a.confirmed && a.tag.is_some() && normalized(&a.original) == *word)
            })
        }) {
            return Err(Error::Invalid);
        }
        let mut next = Project(self.0.clone());
        let excluded: BTreeSet<_> = options
            .excluded_originals
            .iter()
            .map(|s| normalized(s))
            .collect();
        let included: BTreeSet<_> = options
            .included_public
            .iter()
            .map(|s| normalized(s))
            .collect();
        let regions: BTreeSet<_> = options
            .included_regions
            .iter()
            .map(|s| normalized(s))
            .collect();
        if self
            .rules()
            .block
            .iter()
            .any(|s| excluded.contains(&normalized(s)))
        {
            return Err(Error::conflict(crate::ConflictKind::Mandatory));
        }
        if !excluded.is_disjoint(&regions) || !excluded.is_disjoint(&included) {
            return Err(Error::conflict(crate::ConflictKind::Selection));
        }
        let mut allow = self.rules().allow.clone();
        for e in self.entities().iter().filter(|e| e.active) {
            for a in &e.aliases {
                let key = normalized(&a.original);
                if self.rules().blocked(&key) {
                    if excluded.contains(&key) || options.public.contains(&key) {
                        return Err(Error::conflict(crate::ConflictKind::Mandatory));
                    }
                    continue;
                }
                if (e.kind == crate::model::Kind::Region && !regions.contains(&key))
                    || (e.batch_public
                        && e.kind != crate::model::Kind::Region
                        && !included.contains(&key))
                    || (excluded.contains(&key) && mask.visible(&key))
                {
                    allow.insert(key);
                }
            }
        }
        let mut plans = vec![];
        let mut files = BTreeSet::new();
        for &input in inputs {
            let hash = input.hash();
            if !files.insert(hash) {
                return Err(Error::conflict(crate::ConflictKind::DuplicateFile));
            }
            let mut plan = Plan::read(input, Stage::Mask, None)?;
            // 只允许在复查实际命中的附加文本部件中替换。普通隐藏部件仍交原始字节闸门。
            plan.office.retain_blocks(&mut plan.blocks, |b| {
                b.xml.as_ref().is_none_or(|x| {
                    !x.path.starts_with("custom/")
                        || mask
                            .occurrences
                            .iter()
                            .any(|o| o.source == "review" && o.file == hash && o.location == x.path)
                })
            });
            for b in &plan.blocks {
                if restore::collision(&b.text) {
                    return Err(Error::conflict(crate::ConflictKind::Literal));
                }
            }
            plans.push((input, hash, plan));
        }
        next.batch_allow(allow);
        let sites = mask.selected_sites(options);
        for (word, meta) in &options.confirmed_hints {
            if excluded.contains(&normalized(word)) || next.rules().allowed(word) {
                return Err(Error::conflict(crate::ConflictKind::Selection));
            }
            if meta.source == "ModelFusion" {
                if !mask.has_model_word(word) {
                    return Err(Error::Invalid);
                }
                if !plans.iter().any(|(_, file, _)| {
                    sites
                        .get(file)
                        .is_some_and(|m| m.values().flatten().any(|s| s.occurrence.word == *word))
                }) {
                    continue;
                }
            } else if !plans
                .iter()
                .any(|(_, _, p)| p.blocks.iter().any(|b| b.text.contains(word)))
            {
                continue;
            }
            let existing = next.entities().iter().filter(|e| e.active).find_map(|e| {
                e.aliases
                    .iter()
                    .find(|a| normalized(&a.original) == normalized(word))
                    .map(|a| (e.id, a.confirmed))
            });
            if let Some((id, confirmed)) = existing {
                if !confirmed {
                    next.confirm(id, word)?
                }
            } else if let Some(full) = &meta.linked_entity_original {
                let id = next
                    .entities()
                    .iter()
                    .find(|e| {
                        e.active
                            && e.kind == meta.suggested_kind
                            && e.aliases
                                .iter()
                                .any(|a| normalized(&a.original) == normalized(full))
                    })
                    .ok_or(Error::conflict(crate::ConflictKind::Alias))?
                    .id;
                next.add_aliases(id, vec![(meta.suggested_form, word.clone())])?;
                if normalized(word).chars().count() <= 2 {
                    next.confirm(id, word)?
                }
            } else if meta.suggested_form == crate::model::Form::Full {
                next.add(meta.suggested_kind, word.clone(), vec![])?;
            } else {
                return Err(Error::conflict(crate::ConflictKind::Alias));
            }
        }
        for name in &options.confirmed_people {
            if excluded.contains(&normalized(name)) || next.rules().allowed(name) {
                return Err(Error::conflict(crate::ConflictKind::Selection));
            }
            if plans
                .iter()
                .any(|(_, _, p)| p.blocks.iter().any(|b| b.text.contains(name)))
            {
                next.add(crate::model::Kind::Person, name.clone(), vec![])?;
            }
        }
        // 确认产生的词条仅用于标签与还原，不参加本批全篇匹配。
        let mut index = crate::text::ReplacementIndex::new(&next);
        if !sites.is_empty() {
            let mut lookup = next.clone();
            let mut allow = lookup.rules().allow.clone();
            for site in sites.values().flat_map(|v| v.values()).flatten() {
                allow.insert(normalized(&site.occurrence.word));
            }
            lookup.batch_allow(allow);
            index.detection = crate::ner::DetectionIndex::new(&lookup);
        }
        let mut texts = vec![];
        let mut registry = numeric::Registry::new(&next);
        for (_, file, plan) in &mut plans {
            for (i, b) in plan.blocks.iter_mut().enumerate() {
                yield_batch(i);
                let mut hits = index.detection.registered_hits(&b.text);
                if let Some(locations) = sites.get(file).and_then(|m| m.get(b.location.as_str())) {
                    mask_plan::correct_hits(&b.text, &mut hits, locations)?;
                    for hit in hits.iter().filter(|h| h.kind == "merged") {
                        index.register_overlap(&mut next, &b.text[hit.start..hit.end])?;
                    }
                }
                let masked = next.replace_hits(&b.text, false, &index, &hits)?;
                let masked = mask.canonical_tags(masked);
                let mut tags = crate::ner::LITERAL.find_iter(&masked);
                for h in hits {
                    let tag = tags
                        .next()
                        .ok_or(Error::conflict(crate::ConflictKind::Overlap))?;
                    b.edits.push((h.start..h.end, tag.as_str().into()));
                }
                if b.result()? != masked {
                    return Err(Error::conflict(crate::ConflictKind::Overlap));
                }
                registry.apply(*file, b, options)?;
                texts.push(b.result()?);
            }
        }
        let segments: Vec<_> = plans
            .iter()
            .flat_map(|(_, hash, plan)| plan.blocks.iter().map(move |b| (*hash, b)))
            .zip(&texts)
            .map(|((file, b), text)| Segment {
                file,
                location: &b.location,
                text,
                context: b.context(),
            })
            .collect();
        let processed = next.process_amounts(
            &segments,
            options.mode,
            options.scale_confirmed,
            options.note.clone(),
        )?;
        next.attach_indicators(registry.entries)?;
        let batch = next.batches().last().ok_or(Error::Invalid)?;
        let mut entries = batch.amounts.iter();
        let mut results = processed.texts.iter().zip(&texts);
        let mut output = vec![];
        let mut records = vec![];
        for (input, file, mut plan) in plans {
            let mut diff = vec![];
            let mut scaled = scan::Scaled::default();
            for (i, b) in plan.blocks.iter_mut().enumerate() {
                yield_batch(i);
                let (expected, masked) = results.next().ok_or(Error::Invalid)?;
                let hits = amount::detect(masked, b.context())?;
                let original = b.edits.len();
                let mut ranges = Vec::new();
                let mut cursor = 0;
                let mut written = 0;
                for (n, hit) in hits.into_iter().enumerate() {
                    let entry = entries.next().ok_or(Error::Invalid)?;
                    if entry.file != file
                        || entry.location != amount::position(&b.location, &hit, n)
                        || entry.original != hit.original
                    {
                        return Err(Error::Invalid);
                    }
                    let start = written + (hit.range.start - cursor);
                    written = start + entry.exported.len();
                    cursor = hit.range.end;
                    if entry.mode == AmountMode::Scale && entry.original != entry.exported {
                        if expected.get(start..written) != Some(entry.exported.as_str()) {
                            return Err(Error::Invalid);
                        }
                        ranges.push(start..written);
                    }
                    if entry.mode == AmountMode::Pass {
                        continue;
                    }
                    let mut r = hit.range;
                    for (old, tag) in &b.edits[..original] {
                        if r.end <= old.start {
                            break;
                        }
                        if r.start < old.start + tag.len() {
                            return Err(Error::conflict(crate::ConflictKind::Overlap));
                        }
                        r = r.start - tag.len() + old.len()..r.end - tag.len() + old.len();
                    }
                    b.edits.push((r, entry.exported.clone()));
                }
                if input.format == Format::Xlsx
                    && b.numeric
                    && b.column.is_some()
                    && options.mode == AmountMode::Mask
                    && b.edits.is_empty()
                {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::AmountColumn,
                        part: None,
                    });
                }
                b.edits.sort_by_key(|e| e.0.start);
                if b.result()? != *expected {
                    return Err(Error::conflict(crate::ConflictKind::Overlap));
                }
                scaled.record(&b.location, expected, ranges)?;
                diff.push(Diff {
                    location: b.location.clone(),
                    before: b.text.clone(),
                    after: expected.clone(),
                    count: b.edits.len(),
                });
            }
            // 图像化之后无法再靠字节命中可见原文，先扫描同一份位置计划的文字结果。
            if input.format == Format::Pdf && matches!(input.policy.pdf, PdfMode::Blackout(_)) {
                let mut hits = scan::check(
                    &next,
                    Format::Txt,
                    plan.blocks[0].result()?.as_bytes(),
                    Some(batch),
                    &options.public,
                    None,
                    None,
                )?;
                if !hits.is_empty() {
                    for hit in &mut hits {
                        hit.file = file;
                    }
                    return Err(Error::Leaks(hits));
                }
            }
            let (format, data) = plan.write(input)?;
            let csv = (format == Format::Csv).then_some(plan.codec.encoding);
            // 校验和回传只认实际启用的列。比如金额 1 与保留的车辆数 1 并存，
            // 不能因为定量默认打勾就把车辆数当成勾选的金额残留。
            let mut effective = input.policy.clone();
            for sheet in &plan.risks.sheets {
                if let Some(cols) = effective.columns.get_mut(&sheet.name) {
                    cols.retain(|key| {
                        sheet
                            .columns
                            .get(key)
                            .is_none_or(|c| c.numeric_kind.active(options))
                    });
                }
            }
            let mut hits = scan::check(
                &next,
                format,
                &data,
                Some(batch),
                &options.public,
                csv.or(input.policy.encoding),
                Some(scan::Scope {
                    policy: &effective,
                    scaled,
                    word_values: (format == Format::Docx).then(|| {
                        plan.blocks
                            .iter()
                            .filter(|b| {
                                b.column.is_some()
                                    || b.field.is_some_and(|f| f.enabled(options))
                                    || amount::detect(&b.text, b.context()).is_ok_and(|hits| {
                                        hits.iter().any(|h| numeric::plain(&h.original))
                                    })
                            })
                            .map(|b| b.location.as_str())
                            .collect()
                    }),
                }),
            )?;
            if !hits.is_empty() {
                for hit in &mut hits {
                    hit.file = file;
                }
                return Err(Error::Leaks(hits));
            }
            let amounts = batch
                .amounts
                .iter()
                .filter(|e| e.file == file && e.mode != AmountMode::Pass);
            records.push(Record {
                batch: batch.id,
                file,
                previous: Default::default(),
                variants: mask.variants(&plan.blocks),
                output: Sha256::digest(&data).into(),
                pptx: (format == Format::Pptx)
                    .then(|| reverse::Archive::capture(input.data, &data))
                    .transpose()?,
                csv,
                columns: effective.columns,
                numeric: plan
                    .blocks
                    .iter()
                    .filter(|b| b.numeric && !b.edits.is_empty())
                    .map(|b| b.location.clone())
                    .collect(),
                names: plan.office.names,
            });
            output.push(Output {
                file,
                format,
                data,
                candidates: if matches!(input.format, Format::Txt | Format::Md | Format::Pdf) {
                    let b = &plan.blocks[0];
                    vec![Fragment {
                        location: b.location.clone(),
                        text: b.text.clone(),
                        candidates: if b.numeric && b.security.is_none() {
                            Detection::default()
                        } else {
                            self.detect_cell(&b.text, b.security)
                        },
                        amounts: amount::detect(&b.text, b.context())?,
                    }]
                } else {
                    vec![]
                },
                diff,
                anchors: amounts.clone().filter(|e| e.public_anchor).count(),
                amounts: amounts.count(),
            });
        }
        let summary = crate::report::BatchAuditSummary::capture(
            &next,
            &output,
            &inputs.iter().map(|i| i.policy).collect::<Vec<_>>(),
            &options.public,
        );
        next.set_audit(summary);
        next.finish_plan(base);
        next.finish_public();
        next.batch_allow(self.rules().allow.clone());
        next.0.documents.extend(records);
        *self = next;
        Ok(Export {
            batch: processed.batch_id,
            files: output,
        })
    }
    pub fn text_mask_inline(
        &mut self,
        text: &str,
        options: &Options,
        commit: bool,
    ) -> Result<Output> {
        let input = Input {
            format: Format::Txt,
            data: text.as_bytes(),
            policy: &Policy::default(),
        };
        let mut result = if commit {
            self.doc_export_masked(&[input], options)?
        } else {
            self.doc_preview_mask(&[input], options)?.output
        };
        result.files.pop().ok_or(Error::Invalid)
    }
}

/// Read the exported bytes without re-running recognition or writing a new file.
pub fn preview_text(input: Input<'_>) -> Result<String> {
    match input.format {
        Format::Txt | Format::Md | Format::Csv => decode_text(input.data),
        Format::Pdf => Err(Error::Document),
        Format::Docx | Format::Xlsx | Format::Pptx => {
            let mut text = String::new();
            for b in Plan::read(input, Stage::Inspect, None)?.blocks {
                if b.text.is_empty() {
                    continue;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                if input.format != Format::Docx || b.in_table {
                    text.push_str(&b.location);
                    text.push_str("  ");
                }
                text.push_str(&b.text);
            }
            Ok(text)
        }
    }
}

pub(crate) fn quick_content(input: Input<'_>) -> Result<String> {
    let data = restore::returned_data(input)?;
    let input = Input {
        data: &data,
        ..input
    };
    Ok(Plan::read(input, Stage::Inspect, None)?
        .blocks
        .into_iter()
        .map(|b| b.text)
        .collect::<Vec<_>>()
        .join("\n"))
}

/// 预览沿用文档管线的 BOM、UTF-16 与 GB18030 判定。
pub fn decode_text(bytes: &[u8]) -> Result<String> {
    codec::decode(bytes, None).map(|(_, s)| s)
}

#[cfg(all(test, not(feature = "pdf")))]
#[test]
fn disabled_pdf_rejects_names_and_explicit_inputs() {
    assert!(Format::parse("example.PDF").is_err());
    let project = Project::new("合成".into()).unwrap();
    assert!(
        project.doc_inspect_files(&[Input {
            format: Format::Pdf,
            data: b"%PDF-1.7",
            policy: &Policy::default()
        }])[0]
            .is_err()
    );
}
