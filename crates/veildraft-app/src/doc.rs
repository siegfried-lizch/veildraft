//! 组 D/E/F：文件扫描、脱敏预览与导出、回传还原、内联文本。
//! 壳层只读写路径与字节、持有会话、换算 DTO；识别、替换、金额与残留扫描全部由 veildraft-core 完成。
use crate::Channel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use veildraft_core::{
    Error as CoreError,
    document::{
        self, Columns, Format, Images, Input, Inspection, Leak, Options, PdfMode, Policy, Report,
        Revisions, Selection,
    },
    model::{Entity, Project},
    ner::{self, Detection, ReviewHint},
    storage,
};
use veildraft_core::{
    document::{MaskPlan, PlanEdit},
    model::normalized,
};
mod plan;
pub use plan::{PlanRequest, mask_plan_update};

use crate::{
    dto::{BatchSummaryDto, KindDto, ModeDto, ProjectSnapshotDto, hex, unhex},
    error::{CmdResult, Code, CommandError},
    state::{AppState, Progress, ProgressDto, lock},
};

mod folders;
pub mod quick;
pub use folders::{FolderRequest, scan_folder};
use folders::{
    Origin, destination, origins, output_root, read_source, relative_name, remember_root, saved,
    write_result,
};
mod workflow;
use veildraft_core::document::view;
pub use workflow::*;
use zeroize::{Zeroize, Zeroizing};
const MAX_BYTES: u64 = 128 << 20;

pub struct ScanFile {
    default_columns: Columns,
    origin: Option<Origin>,
    workbooks: bool,
    pub file_id: String,
    pub path: PathBuf,
    pub name: String,
    pub format: Format,
    pub data: Vec<u8>,
}

pub struct Scan {
    pub plan: MaskPlan,
    pub staging: bool,
    releases: BTreeSet<String>,
    offered: BTreeSet<String>,
    is_inline_text: bool,
    terms: Vec<view::Term>,
    tabs: Vec<(String, String, Option<&'static str>, bool)>,
    low_confidence_candidates: BTreeMap<String, document::LowConfidenceMeta>,
    pub files: Vec<ScanFile>,
    /// 与 texts 一一对应的文件和位置，锁定项目时随扫描会话清空。
    locations: Vec<(String, String)>,
    pub texts: Vec<document::ScannedText>,
}

impl Drop for ScanFile {
    fn drop(&mut self) {
        self.data.zeroize();
        self.name.zeroize();
    }
}
impl Drop for Scan {
    fn drop(&mut self) {
        for (_, name, _, _) in &mut self.tabs {
            name.zeroize()
        }
        for (_, loc) in &mut self.locations {
            loc.zeroize()
        }
        for (mut word, mut meta) in std::mem::take(&mut self.low_confidence_candidates) {
            meta.linked_entity_original.zeroize();
            word.zeroize();
        }
    }
}
pub struct RestoreJob {
    files: Vec<RestoreInput>,
    suspects: Suspects,
    revision: u64,
}
struct RestoreInput {
    origin: Option<Origin>,
    path: Option<PathBuf>,
    name: String,
    format: Format,
    data: Zeroizing<Vec<u8>>,
    selection: Selection,
}

/// 进程内唯一的会话键，只用于在内存表里查找，不承担安全作用。
fn new_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("{prefix}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn format_name(f: Format) -> &'static str {
    match f {
        Format::Docx => "docx",
        Format::Xlsx => "xlsx",
        Format::Pptx => "pptx",
        Format::Csv => "csv",
        Format::Txt => "txt",
        Format::Md => "md",
        Format::Pdf => "pdf",
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 只读普通文件，拒绝链接与超限文件。
fn read_input(path: &Path) -> CmdResult<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(CommandError::new(Code::IoFailed));
    }
    if meta.len() > MAX_BYTES {
        return Err(CoreError::Document.into());
    }
    use std::io::Read;
    let mut data = vec![];
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(CoreError::Document.into());
    }
    Ok(data)
}

fn unsupported(path: &Path) -> CommandError {
    let ext = ext_of(path);
    let base = CommandError::new(Code::UnsupportedFormat).detail("extension", json!(ext));
    let (title, message) = match ext.as_str() {
        "doc" | "xls" | "docm" | "xlsb" => (
            "不支持旧版 Office 文件",
            "旧版 .doc 和 .xls 格式容易隐藏底稿痕迹且无法精确保留版式。请先在 Word、Excel 或 WPS 中将其「另存为」.docx 或 .xlsx，再拖入处理。",
        ),
        "xlsm" => (
            "暂不支持带宏的表格文件",
            "含宏代码的文件可能隐藏敏感信息，无法可靠清理。请先另存为不含宏的 .xlsx 格式后再处理。",
        ),
        "pptm" | "ppt" => (
            "不支持旧版或带宏的演示文稿",
            "请先另存为不含宏的 .pptx 文件。",
        ),
        _ => return base,
    };
    CommandError {
        title: title.into(),
        message: message.into(),
        ..base
    }
}

// ---------- doc_inspect_files ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocInspectRequest {
    #[serde(default)]
    pub folder_root: Option<String>,
    pub paths: Vec<String>,
    pub task_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmountColumnDto {
    numeric_kind: document::NumericKind,
    column_ref: String,
    header_text: String,
    sample_count: usize,
    public_anchor_count: usize,
    default_selected: bool,
}

// 未识别为业务数值的日期、行次、代码和无表头裸数，不作为金额列展示。
fn numeric_columns(sheet: &document::Sheet) -> impl Iterator<Item = AmountColumnDto> {
    sheet
        .columns
        .iter()
        .filter(|(_, c)| c.suggested && c.count > 0)
        .map(|(key, c)| AmountColumnDto {
            numeric_kind: c.numeric_kind,
            column_ref: key.clone(),
            header_text: c.label.clone(),
            public_anchor_count: c.anchor_count,
            sample_count: c.count,
            default_selected: c.suggested,
        })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelSheetDto {
    sheet_name: String,
    hidden: bool,
    candidate_amount_columns: Vec<AmountColumnDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInfoDto {
    page_count: usize,
    suspected_scan_pages: Vec<usize>,
    default_export_mode: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskItemDto {
    risk_id: String,
    category: &'static str,
    severity: &'static str,
    count: usize,
    locations: Vec<String>,
    available_actions: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectedFileDto {
    numeric_summary: NumericSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    relative_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    csv_info: Option<Value>,
    file_id: String,
    file_name: String,
    path: String,
    format: Option<&'static str>,
    sha256: String,
    size_bytes: u64,
    recommended_amount_mode: ModeDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocking_error: Option<CommandError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    excel_sheets: Option<Vec<ExcelSheetDto>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    word_tables: Option<Vec<ExcelSheetDto>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pdf_info: Option<PdfInfoDto>,
    risks: Vec<RiskItemDto>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SampleDto {
    file_id: String,
    location: String,
    snippet: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    review_badge: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    linked_entity_original: Option<String>,
    confidence: &'static str,
    reason: &'static str,
    is_surname_title: bool,
    preview_tag: Option<String>,
    candidate_id: String,
    is_public_institution: bool,
    is_region: bool,
    default_selected: bool,
    source: &'static str,
    suggested_kind: KindDto,
    suggested_form: &'static str,
    original: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_target_entity_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested_group_key: Option<String>,
    occurrence_count: usize,
    samples: Vec<SampleDto>,
    needs_review: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    existing_tag: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmountDto {
    amount_id: String,
    file_id: String,
    location: String,
    original: String,
    numeric_value: String,
    currency_or_unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    paired_group_id: Option<String>,
    public_anchor: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    anchor_reason: Option<&'static str>,
}

#[derive(Default, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct NumericSummary {
    amount_count: usize,
    table_amount_count: usize,
    public_anchor_count: usize,
    ratio_count: usize,
    quantity_count: usize,
    table_ratio_count: usize,
    table_quantity_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectSummary {
    #[serde(flatten)]
    numbers: NumericSummary,
    total_files: usize,
    blocked_files: usize,
    unconfirmed_short_aliases: usize,
    low_confidence_count: usize,
    public_institution_count: usize,
    region_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocInspectResponse {
    plan: Value,
    plan_version: u64,
    input_kind: &'static str,
    scan_session_id: String,
    files: Vec<InspectedFileDto>,
    candidates: Vec<CandidateDto>,
    amounts: Vec<AmountDto>,
    summary: InspectSummary,
    numeric_summary: NumericSummary,
    /// 内容完全相同、已自动跳过的文件名。
    skipped_duplicates: Vec<String>,
}

fn snippet(text: &str, start: usize, end: usize) -> String {
    let before: String = text[..start]
        .chars()
        .rev()
        .take(18)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let after: String = text[end..].chars().take(18).collect();
    format!("{before}{}{after}", &text[start..end]).replace(['\n', '\r', '\u{c}'], " ")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContext {
    scan_session_id: String,
    original: String,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}

pub fn project_context(state: &AppState, r: ProjectContext) -> CmdResult<Value> {
    let guard = lock(&state.session);
    let session = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let scans = lock(&state.scans);
    let scan = scans
        .get(&r.scan_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    let tag = scan
        .plan
        .tag(&r.original)
        .or_else(|| find_alias(session.vault.project(), &r.original).and_then(|(_, tag)| tag));
    context_samples(scan, &r.original, r.limit, r.offset, tag.as_deref())
}

fn context_samples(
    scan: &Scan,
    original: &str,
    limit: Option<usize>,
    offset: usize,
    tag: Option<&str>,
) -> CmdResult<Value> {
    if original.trim().is_empty() || original.contains(['\r', '\n']) {
        return Err(CommandError::new(Code::InvalidInput));
    }
    let mut samples = vec![];
    let mut count = 0;
    let mut first_tag = None;
    let model_context = scan.plan.model_context(original);
    let term_context = scan.plan.term_context(original);
    for ((id, location), text) in scan.locations.iter().zip(&scan.texts) {
        let text = text.text();
        let ranges = if let Some(ranges) = &model_context {
            ranges(text)
        } else if let Some(ranges) = &term_context {
            ranges(text)
        } else {
            veildraft_core::ner::matching_ranges(text, original)
        };
        for range in ranges {
            let i = range.start;
            let word = &text[range];
            count += 1;
            if count <= offset || samples.len() >= limit.unwrap_or(50).min(200) {
                continue;
            }
            let name = &scan
                .files
                .iter()
                .find(|f| f.file_id == *id)
                .ok_or_else(|| CommandError::new(Code::InvalidInput))?
                .name;
            let start = text[..i].char_indices().rev().nth(17).map_or(0, |(i, _)| i);
            let before = snippet(text, i, i + word.len());
            let a = text[start..i].encode_utf16().count();
            let actual = scan.plan.tag(word);
            if first_tag.is_none() {
                first_tag = actual.clone();
            }
            let replacement = actual.as_deref().or(tag).unwrap_or("自动分配代号");
            let mut after = before.clone();
            after.replace_range(i - start..i - start + word.len(), replacement);
            samples.push(json!({"fileId":id,"fileName":name,"location":location,"beforeSnippet":before,"afterSnippet":after,"highlightStart":a,"highlightEnd":a+word.encode_utf16().count(),"afterHighlightStart":a,"afterHighlightEnd":a+replacement.encode_utf16().count()}));
        }
    }
    Ok(
        json!({"original":original,"previewTag":first_tag.as_deref().or(tag),"totalOccurrences":count,"samples":samples}),
    )
}

fn hit_kind(kind: &str, word: &str) -> KindDto {
    match kind {
        "org" if word.ends_with("公司") => KindDto::Company,
        "org" | "public" => KindDto::Organization,
        "person" => KindDto::Person,
        "address" => KindDto::Address,
        "region" => KindDto::Region,
        "sensitive" => KindDto::Sensitive,
        _ => KindDto::Identifier,
    }
}

fn find_alias<'a>(p: &'a Project, word: &str) -> Option<(&'a Entity, Option<String>)> {
    p.entities().iter().filter(|e| e.active).find_map(|e| {
        e.aliases
            .iter()
            .find(|a| normalized(&a.original) == normalized(word))
            .map(|a| (e, a.tag.clone()))
    })
}

/// 把识别命中按原文聚合为候选卡。仅做展示用的分组与计数。
pub struct Piece<'a> {
    file_id: &'a str,
    location: &'a str,
    text: &'a str,
    detection: &'a Detection,
}

pub fn candidates(
    p: &Project,
    items: &[Piece<'_>],
    plan: Option<&MaskPlan>,
    mask_regions: bool,
) -> Vec<CandidateDto> {
    let mut out: BTreeMap<String, CandidateDto> = BTreeMap::new();
    for Piece {
        file_id,
        location,
        text,
        detection: det,
    } in items
    {
        let text = *text;
        for h in &det.hits {
            let word = &text[h.start..h.end];
            let binding = det
                .bindings
                .iter()
                .find(|b| b.alias.start == h.start && b.alias.end == h.end);
            let full = binding.map(|b| &text[b.full.clone()]);
            let existing = find_alias(p, word);
            let suggested_kind = existing
                .as_ref()
                .map(|(e, _)| e.kind.into())
                .unwrap_or_else(|| {
                    hit_kind(
                        if h.kind == "alias" { "org" } else { h.kind },
                        full.unwrap_or(word),
                    )
                });
            let entry = out.entry(word.to_owned()).or_insert_with(|| CandidateDto {
                confidence: "High",
                review_badge: None,
                linked_entity_original: full.map(str::to_owned),
                reason: "符合结构化识别规则",
                is_surname_title: h.kind == "person" && veildraft_core::ner::is_surname_title(word),
                preview_tag: None,
                candidate_id: String::new(),
                is_public_institution: h.kind == "public",
                is_region: suggested_kind == KindDto::Region,
                default_selected: h.kind != "public" && !h.review,
                source: if existing.is_some() {
                    "ProjectVault"
                } else if binding.is_some() || h.kind == "alias" {
                    "DefinitionOrGlossary"
                } else if matches!(h.kind, "org" | "person" | "public") {
                    "OrgOrPersonRule"
                } else {
                    "StructuredRule"
                },
                suggested_kind,
                suggested_form: if h.kind == "alias" || binding.is_some() {
                    "Short"
                } else {
                    "Full"
                },
                original: word.to_owned(),
                suggested_target_entity_id: existing
                    .as_ref()
                    .map(|(e, _)| hex(&e.id))
                    .or_else(|| full.and_then(|f| find_alias(p, f)).map(|(e, _)| hex(&e.id))),
                suggested_group_key: full.map(str::to_owned),
                occurrence_count: 0,
                samples: vec![],
                needs_review: false,
                existing_tag: existing.and_then(|(_, t)| t),
            });
            entry.occurrence_count += 1;
            entry.needs_review |= h.review && h.kind != "person";
            if entry.samples.len() < 3 {
                entry.samples.push(SampleDto {
                    file_id: (*file_id).to_owned(),
                    location: (*location).to_owned(),
                    snippet: snippet(text, h.start, h.end),
                });
            }
        }
    }
    out.into_values()
        .enumerate()
        .map(|(i, mut c)| {
            c.candidate_id = format!("c{i}");
            c.preview_tag = c
                .existing_tag
                .clone()
                .or_else(|| plan.and_then(|p| p.tag(&c.original)));
            if let Some((e, _)) = plan.and_then(|p| p.find(&c.original)) {
                c.suggested_target_entity_id = Some(hex(&e.id));
                c.preview_tag = plan.and_then(|p| p.tag(&c.original));
            }
            if p.rules().blocked(&c.original) {
                c.source = "GlobalBlocklist";
                c.default_selected = true;
                c.reason = "已设为总是替换";
            } else if c.is_region {
                c.default_selected = mask_regions;
                c.reason = if mask_regions {
                    "地区名已勾选"
                } else {
                    "地区名默认保留"
                };
            } else if c.source == "OrgOrPersonRule"
                && c.suggested_kind == KindDto::Person
                && !c.default_selected
            {
                c.confidence = "Low";
                c.review_badge = Some("SuspectedPerson");
                c.reason = "规则命中，本地模型未确认为人名";
            } else if c.needs_review {
                c.confidence = "Low";
                c.review_badge = Some("SuspectedAlias");
                c.reason = "短简称需要核对";
                c.default_selected = false;
            } else if c.is_public_institution {
                c.reason = "公共机构默认保留";
            } else if c.is_surname_title {
                c.reason = "姓氏与称谓连用";
            } else if c.source == "OrgOrPersonRule" {
                c.confidence = "Medium";
                c.reason = "符合机构或人员名称特征";
            } else if c.source == "DefinitionOrGlossary" {
                c.reason = "来自文档中的全称与简称定义";
            } else if c.source == "ProjectVault" {
                c.reason = "已在词表中登记";
            }
            c
        })
        .collect()
}

impl Scan {
    fn selected(
        &self,
        words: &BTreeSet<String>,
    ) -> CmdResult<BTreeMap<String, document::LowConfidenceMeta>> {
        words
            .iter()
            .map(|w| {
                self.low_confidence_candidates
                    .get(w)
                    .map(|m| (w.clone(), m.clone()))
                    .ok_or_else(|| CommandError::new(Code::InvalidInput))
            })
            .collect()
    }
}
fn append_natural(p: &Project, pieces: &[Piece<'_>], out: &mut Vec<CandidateDto>) {
    let mut files: BTreeMap<&str, Vec<&Piece<'_>>> = BTreeMap::new();
    for piece in pieces {
        files.entry(piece.file_id).or_default().push(piece)
    }
    let mut seen: BTreeSet<_> = out.iter().map(|c| normalized(&c.original)).collect();
    let mut hints = vec![];
    for parts in files.values() {
        let data = parts
            .iter()
            .map(|p| (p.text, p.detection))
            .collect::<Vec<_>>();
        for h in p.natural_hints(&data) {
            hints.push((parts[h.piece], h))
        }
    }
    for (piece, h) in hints {
        if !seen.insert(normalized(&h.original))
            || find_alias(p, &h.original).is_some()
            || out.iter().any(|c| {
                c.is_public_institution && c.original.contains(&h.original)
                    || c.suggested_kind == KindDto::Company
                        && c.original != h.full
                        && c.original.contains(&h.original)
            })
        {
            continue;
        }
        out.push(CandidateDto {
            confidence: "Low",
            review_badge: Some("SuspectedAlias"),
            linked_entity_original: Some(h.full.clone()),
            reason: "篇内重复出现的疑似简称，勾选后才与全称关联",
            is_surname_title: false,
            preview_tag: None,
            candidate_id: format!("c{}", out.len()),
            is_public_institution: false,
            is_region: false,
            default_selected: false,
            source: "RuleAliasHint",
            suggested_kind: KindDto::Company,
            suggested_form: if h.form == veildraft_core::model::Form::EnglishShort {
                "EnglishShort"
            } else {
                "Short"
            },
            suggested_target_entity_id: find_alias(p, &h.full).map(|(e, _)| hex(&e.id)),
            suggested_group_key: Some(h.full),
            occurrence_count: h.count,
            samples: vec![SampleDto {
                file_id: piece.file_id.into(),
                location: piece.location.into(),
                snippet: snippet(piece.text, h.start, h.start + h.original.len()),
            }],
            original: h.original,
            needs_review: false,
            existing_tag: None,
        });
    }
}
// 只缓存本次扫描中完全相同原文的模型区间，列语境和规则仍逐格复核。
fn model_suggestions<'a, T: Clone>(
    cache: &mut BTreeMap<&'a str, Vec<T>>,
    text: &'a str,
    infer: impl FnOnce() -> veildraft_core::Result<Vec<T>>,
) -> veildraft_core::Result<Vec<T>> {
    if text
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-' | b'%' | b' '))
    {
        return Ok(vec![]);
    }
    let entry = match cache.entry(text) {
        std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
        std::collections::btree_map::Entry::Vacant(e) => e.insert(infer()?),
    };
    Ok(entry.clone())
}

// 模型加载失败、推理失败或中途切档时整批回退原规则，不能留下半批降级或裁剪。
fn review_batch(
    state: &AppState,
    project: &Project,
    parts: &mut [(&str, &mut Detection)],
    progress: &mut Progress,
) -> CmdResult<Vec<Vec<ReviewHint>>> {
    use crate::settings::Ner;
    use std::sync::Arc;
    if let Some(m) = &state.mobile {
        let runtime = lock(&m.runtime);
        if runtime.low
            || runtime.skip_text
            || (!runtime.allow_large
                && parts.iter().map(|(t, _)| t.chars().count()).sum::<usize>() > 20000)
        {
            return Ok(vec![]);
        }
        drop(runtime);
        if matches!(*lock(&state.ner_status), Ner::Disabled | Ner::Deferred(_)) {
            crate::settings::configure(
                state,
                state.checked_prefs()?.quick_settings.recognition_mode,
            );
        }
    }
    while crate::settings::loading(state) {
        progress.check()?;
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let model = match &*lock(&state.ner_status) {
        Ner::Ready(_, m) => m.clone(),
        _ => return Ok(vec![]),
    };
    let mut cache = BTreeMap::new();
    let mut predict = model.batch_predictor();
    let mut changes = vec![];
    for (index, (text, det)) in parts.iter().enumerate() {
        let text = *text;
        progress.check()?;
        if index > 0 && index.is_multiple_of(32) {
            std::thread::yield_now();
        }
        if text.chars().nth(1).is_none() || document::collision(text) {
            continue;
        }
        progress.send(
            "DetectingEntities",
            index,
            parts.len(),
            "正在核对可疑词",
            true,
        );
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let suggestions = model_suggestions(&mut cache, text, || {
                predict(text, &|| {
                    progress.check().is_err()
                        || !matches!(&*lock(&state.ner_status),Ner::Ready(_,active) if Arc::ptr_eq(active,&model))
                })
            })?;
            let mut adjusted = (**det).clone();
            let hints = project.rescreen(text, &mut adjusted, model.as_ref(), suggestions)?;
            Ok::<_, CoreError>((adjusted, hints))
        }));
        progress.check()?;
        let Ok(Ok((adjusted, extra))) = result else {
            let mut engine = lock(&state.ner_status);
            if let Ner::Ready(mode, active) = &*engine
                && Arc::ptr_eq(active, &model)
            {
                *engine = Ner::Failed(*mode);
            }
            return Ok(vec![]);
        };
        changes.push((index, adjusted, extra));
    }
    drop(predict);
    if !matches!(&*lock(&state.ner_status),Ner::Ready(_,active) if Arc::ptr_eq(active,&model)) {
        return Ok(vec![]);
    }
    let mut hints = vec![vec![]; parts.len()];
    for (i, det, extra) in changes {
        *parts[i].1 = det;
        hints[i] = extra;
    }
    ner::prefer_strong_people(parts);
    Ok(hints)
}

fn append_hints(
    plan: &mut MaskPlan,
    files: &[ScanFile],
    project: &Project,
    pieces: &[Piece<'_>],
    out: &mut Vec<CandidateDto>,
    reviewed: Vec<Vec<ReviewHint>>,
) -> CmdResult<()> {
    if reviewed.is_empty() {
        return Ok(());
    }
    let known: BTreeSet<_> = out.iter().map(|c| normalized(&c.original)).collect();
    let hashes: BTreeMap<_, _> = files
        .iter()
        .map(|f| (f.file_id.as_str(), sha2_of(&f.data)))
        .collect();
    let mut sites = vec![];
    let mut hints = BTreeMap::new();
    for (piece, extra) in pieces.iter().zip(reviewed) {
        let mut matches = vec![];
        for hint in extra {
            let h = hint.hit;
            let cleaned = piece.text[h.start..h.end].replace('\n', "");
            let word = cleaned.as_str();
            if !view::valid_term(word) || project.rules().blocked(word) {
                continue;
            }
            if known.contains(&normalized(word)) || find_alias(project, word).is_some() {
                continue;
            }
            let (kind, badge) = match h.kind {
                "person" => (KindDto::Person, "SuspectedPerson"),
                "org" if word.ends_with("公司") => (KindDto::Company, "SuspectedOrg"),
                "public" => (KindDto::Organization, "SuspectedPublic"),
                "alias" => (KindDto::Organization, "SuspectedAlias"),
                "org" => (KindDto::Organization, "SuspectedOrg"),
                "address" => (KindDto::Address, "SuspectedAddress"),
                "security_name" => (KindDto::Identifier, "SuspectedSecurityName"),
                _ => continue,
            };
            if !crate::settings::SUPPORTED_BADGES.contains(&badge) {
                continue;
            }
            let anchor = if hint.conflict {
                let Some(a) = piece
                    .detection
                    .hits
                    .iter()
                    .find(|a| a.start < h.end && h.start < a.end)
                else {
                    continue;
                };
                if project.rules().blocked(&piece.text[a.start..a.end]) {
                    continue;
                }
                Some(a.start..a.end)
            } else {
                None
            };
            matches.push(document::ModelLocation {
                occurrence: document::Occurrence {
                    file: hashes[piece.file_id],
                    location: piece.location.into(),
                    word: word.into(),
                    source: "ModelFusion",
                    snippet: snippet(piece.text, h.start, h.end),
                },
                range: h.start..h.end,
                anchor,
            });
            let c = hints
                .entry(normalized(word))
                .or_insert_with(|| CandidateDto {
                    confidence: "Low",
                    review_badge: Some(badge),
                    linked_entity_original: None,
                    reason: "本地模型提示，勾选后全文替换",
                    is_surname_title: false,
                    preview_tag: None,
                    candidate_id: String::new(),
                    is_public_institution: false,
                    is_region: false,
                    default_selected: false,
                    source: "ModelFusion",
                    suggested_kind: kind,
                    suggested_form: "Full",
                    original: word.to_owned(),
                    suggested_target_entity_id: None,
                    suggested_group_key: None,
                    occurrence_count: 0,
                    samples: vec![],
                    needs_review: false,
                    existing_tag: None,
                });
            if hint.conflict {
                c.reason = "可能是人名，勾选后全文替换";
            }
        }
        if !matches.is_empty() {
            sites.push((piece.text, matches));
        }
    }
    for (text, locations) in sites {
        plan.record_model_hints(text, locations)?;
    }
    if hints.is_empty() {
        return Ok(());
    }
    let matcher = plan.model_matcher();
    for piece in pieces {
        for hit in matcher(piece.text) {
            let key = normalized(&piece.text[hit.start..hit.end]);
            let c = hints.get_mut(&key).ok_or(CoreError::Invalid)?;
            c.occurrence_count += 1;
            if c.samples.len() < 3 {
                c.samples.push(SampleDto {
                    file_id: piece.file_id.into(),
                    location: piece.location.into(),
                    snippet: snippet(piece.text, hit.start, hit.end),
                });
            }
        }
    }
    for mut c in hints.into_values() {
        // 短词可能只在全局放行的长名内出现，没有可供勾选的替换位置。
        if c.occurrence_count == 0 {
            plan.discard_model_hint(&c.original);
            continue;
        }
        c.candidate_id = format!("c{}", out.len());
        out.push(c)
    }
    Ok(())
}

fn unit_label(u: veildraft_core::amount::Unit) -> &'static str {
    use veildraft_core::amount::Unit::*;
    match u {
        One => "元",
        Thousand => "千元",
        TenThousand => "万元",
        HundredThousand => "十万元",
        Million => "百万元",
        TenMillion => "千万元",
        HundredMillion => "亿元",
        Trillion => "万亿元",
    }
}

fn risks(file_id: &str, ins: &Inspection, anchors: usize, format: Format) -> Vec<RiskItemDto> {
    let r = &ins.risks;
    let mut out = vec![];
    let mut push = |category,
                    severity,
                    count,
                    locations: Vec<String>,
                    actions: Vec<&'static str>,
                    metadata| {
        out.push(RiskItemDto {
            risk_id: format!("{file_id}-{category}"),
            category,
            severity,
            count,
            locations,
            available_actions: actions,
            metadata,
        })
    };
    let books = &r.workbooks;
    if !books.is_empty() {
        push(
            if format == Format::Docx {
                "WordEmbeddedWorkbooks"
            } else {
                "PptEmbeddedWorkbooks"
            },
            if format == Format::Docx {
                "Info"
            } else {
                "ActionRequired"
            },
            books.len(),
            books.clone(),
            vec!["MaskEmbeddedWorkbooks", "StripEmbeddedOle", "ExcludeFile"],
            None,
        )
    }
    if format == Format::Csv && r.formulas > 0 {
        push(
            "CsvFormulaInjectionGuard",
            "Block",
            r.formulas,
            vec![],
            vec!["ExcludeFile"],
            None,
        )
    }
    if r.chart_caches > 0 {
        push(
            "PptChartCacheCleaned",
            "Info",
            r.chart_caches,
            vec![],
            vec![],
            None,
        )
    }
    if format == Format::Pptx {
        if r.comments + r.notes_slides > 0 {
            push(
                "PptNotesAndComments",
                "Info",
                r.comments + r.notes_slides,
                vec![],
                vec![],
                Some(json!({"notesCount":r.notes_slides,"commentsCount":r.comments})),
            )
        }
    } else if r.revisions + r.comments > 0 {
        push(
            "WordRevisionsAndComments",
            "ActionRequired",
            r.revisions + r.comments,
            vec![],
            vec!["MaskRevisionsKeepTrack", "StripRevisionsAndAuthors"],
            Some(json!({"revisions": r.revisions, "comments": r.comments})),
        );
    }
    if !r.images.is_empty() {
        push(
            "ImagesPresent",
            "ActionRequired",
            r.images.len(),
            r.images.clone(),
            vec!["RemoveAllImages", "KeepImagesConfirmed"],
            None,
        );
    }
    if r.embedded.len() > books.len() {
        push(
            "EmbeddedOle",
            if format == Format::Pptx {
                "ActionRequired"
            } else {
                "Block"
            },
            r.embedded.len() - books.len(),
            r.embedded
                .iter()
                .filter(|p| !books.contains(p))
                .cloned()
                .collect(),
            vec!["StripEmbeddedOle", "ExcludeFile"],
            None,
        );
    }
    if !r.hidden.is_empty() {
        push(
            "HiddenContentCleaned",
            "Info",
            r.hidden.len(),
            r.hidden.clone(),
            vec![],
            None,
        );
    }
    if r.formulas > 0 && format != Format::Csv {
        push(
            "ExcelFormulaCacheS1",
            "Info",
            r.formulas,
            vec![],
            vec![],
            None,
        );
    }
    if anchors > 0 {
        push(
            "PublicAnchorForcedMask",
            "Info",
            anchors,
            vec![],
            vec![],
            None,
        );
    }
    if !r.collisions.is_empty() {
        push(
            "ExistingTokenCollision",
            "Block",
            r.collisions.len(),
            r.collisions.clone(),
            vec!["ExcludeFile"],
            None,
        );
    }
    out
}

pub fn doc_inspect_files(
    state: &AppState,
    req: DocInspectRequest,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<DocInspectResponse> {
    let mut progress = Progress::new(state, &req.task_id, channel);
    inspect(state, &req, &mut progress)
}

fn inspect(
    state: &AppState,
    req: &DocInspectRequest,
    progress: &mut Progress,
) -> CmdResult<DocInspectResponse> {
    let guard = lock(&state.session);
    let session = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let project = session.vault.project();
    let (response, scan, _) = inspect_sources(
        state,
        project,
        &req.paths,
        req.folder_root.as_deref(),
        None,
        progress,
    )?;
    lock(&state.previews).clear();
    let mut scans = lock(&state.scans);
    scans.clear();
    scans.insert(response.scan_session_id.clone(), scan);
    Ok(response)
}

type InspectionResult = (DocInspectResponse, Scan, Vec<(String, document::Fragment)>);
fn inspect_sources(
    state: &AppState,
    project: &Project,
    paths: &[String],
    folder_root: Option<&str>,
    inline: Option<&str>,
    progress: &mut Progress,
) -> CmdResult<InspectionResult> {
    let mut plan = MaskPlan::new(project)?;
    let total = paths.len();
    let origins = origins(paths, folder_root)?;
    let mut total_bytes = 0;
    let mut files = vec![];
    let mut scan_files = vec![];
    let mut texts = vec![];
    let mut numbers = NumericSummary::default();
    let mut amounts = vec![];
    let mut seen = BTreeSet::new();
    let mut skipped = vec![];
    let mut groups = vec![];
    let policy = Policy::default();
    for (i, raw) in paths.iter().enumerate() {
        progress.check()?;
        let path = PathBuf::from(raw);
        let name = file_name(&path);
        progress.send(
            "Reading",
            i,
            total,
            &format!("正在读取文件 ({}/{})", i + 1, total),
            true,
        );
        let file_id = format!("f{i}");
        let mut dto = InspectedFileDto {
            numeric_summary: NumericSummary::default(),
            relative_path: origins[i]
                .as_ref()
                .map(|o| veildraft_core::folder::display(&o.relative)),
            csv_info: None,
            file_id: file_id.clone(),
            file_name: name.clone(),
            path: raw.clone(),
            format: None,
            sha256: String::new(),
            size_bytes: 0,
            recommended_amount_mode: ModeDto::Mask,
            blocking_error: None,
            excel_sheets: None,
            word_tables: None,
            pdf_info: None,
            risks: vec![],
        };
        let format = match Format::parse(&name) {
            Ok(f) => f,
            Err(_) => {
                dto.blocking_error = Some(unsupported(&path));
                files.push(dto);
                continue;
            }
        };
        dto.format = Some(format_name(format));
        let data = match inline.map_or_else(
            || read_source(&path, origins[i].as_ref(), &mut total_bytes),
            |text| Ok(text.as_bytes().to_vec()),
        ) {
            Ok(d) => d,
            Err(e) => {
                dto.blocking_error = Some(e);
                files.push(dto);
                continue;
            }
        };
        dto.size_bytes = data.len() as u64;
        let input = Input {
            format,
            data: &data,
            policy: &policy,
        };
        let sha = hex(&input.hash());
        if !seen.insert(sha.clone()) {
            skipped.push(name);
            continue;
        }
        dto.sha256 = sha;
        progress.send(
            "DetectingEntities",
            i,
            total,
            "正在识别公司、人名与证件号",
            true,
        );
        let mut inspection = match project.doc_inspect_files(&[input]).remove(0) {
            Ok(ins) => ins,
            Err(e) => {
                dto.blocking_error = Some(e.into());
                if format == Format::Pdf {
                    dto.pdf_info = Some(PdfInfoDto {
                        page_count: 0,
                        suspected_scan_pages: dto
                            .blocking_error
                            .as_ref()
                            .and_then(|e| e.detail.as_ref())
                            .and_then(|d| d.get("pages"))
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default(),
                        default_export_mode: "ExtractText",
                    });
                }
                files.push(dto);
                continue;
            }
        };
        progress.send(
            "DetectingAmounts",
            i,
            total,
            "正在识别金额与隐蔽风险项",
            true,
        );
        if format == Format::Pptx {
            for f in &mut inspection.fragments {
                f.location = location_label(&f.location)
            }
        }

        let mut anchors = 0;
        for (fi, frag) in inspection.fragments.iter().enumerate() {
            for (ai, a) in frag.amounts.iter().enumerate() {
                anchors += usize::from(a.anchor_reason.is_some());
                amounts.push(AmountDto {
                    amount_id: format!("{file_id}-{fi}-{ai}"),
                    file_id: file_id.clone(),
                    location: frag.location.clone(),
                    original: a.original.clone(),
                    numeric_value: a.value.to_string(),
                    currency_or_unit: if a.currency.is_empty() {
                        unit_label(a.unit).into()
                    } else {
                        format!("{}/{}", a.currency, unit_label(a.unit))
                    },
                    paired_group_id: a.paired_group.map(|g| format!("{file_id}-{fi}-g{g}")),
                    public_anchor: a.anchor_reason.is_some(),
                    anchor_reason: a.anchor_reason,
                });
            }
        }
        let counts = &inspection.risks.counts;
        dto.numeric_summary = NumericSummary {
            amount_count: amounts.len() - numbers.amount_count,
            table_amount_count: counts.table_amounts,
            public_anchor_count: anchors,
            ratio_count: counts.ratios,
            quantity_count: counts.quantities,
            table_ratio_count: counts.table_ratios,
            table_quantity_count: counts.table_quantities,
        };
        numbers.amount_count = amounts.len();
        numbers.table_amount_count += counts.table_amounts;
        numbers.public_anchor_count += anchors;
        numbers.ratio_count += counts.ratios;
        numbers.quantity_count += counts.quantities;
        numbers.table_ratio_count += counts.table_ratios;
        numbers.table_quantity_count += counts.table_quantities;
        let mut default_columns = Columns::new();
        for sheet in &inspection.risks.sheets {
            for (key, c) in &sheet.columns {
                if c.suggested && c.count > 0 {
                    default_columns
                        .entry(sheet.name.clone())
                        .or_default()
                        .insert(key.clone());
                }
            }
        }
        dto.recommended_amount_mode = inspection.recommended.into();
        dto.risks = risks(&file_id, &inspection, anchors, format);
        let workbooks = dto
            .risks
            .iter()
            .any(|r| r.category == "PptEmbeddedWorkbooks");
        if let Some(csv) = &inspection.risks.csv {
            use document::Encoding::*;
            let encoding = match csv.encoding {
                Utf8 if csv.bom => "UTF-8-BOM",
                Utf8 => "UTF-8",
                Utf16Le => "UTF-16LE",
                Utf16Be => "UTF-16BE",
                Gb18030 => "GB18030",
            };
            let columns = inspection
                .risks
                .sheets
                .iter()
                .flat_map(numeric_columns)
                .collect::<Vec<_>>();
            dto.csv_info = Some(
                json!({"detectedEncoding":encoding,"delimiter":csv.delimiter,"rowCount":csv.rows,"columnCount":csv.columns,"hasHeaderRow":csv.has_header,"candidateAmountColumns":columns}),
            );
        }
        if matches!(format, Format::Xlsx | Format::Docx) {
            let (dest, tables) = if format == Format::Docx {
                (&mut dto.word_tables, &inspection.risks.word_tables)
            } else {
                (&mut dto.excel_sheets, &inspection.risks.sheets)
            };
            *dest = Some(
                tables
                    .iter()
                    .map(|s| ExcelSheetDto {
                        sheet_name: s.name.clone(),
                        hidden: s.hidden,
                        candidate_amount_columns: numeric_columns(s).collect(),
                    })
                    .collect(),
            );
        }
        if format == Format::Pdf {
            dto.pdf_info = Some(PdfInfoDto {
                page_count: inspection.risks.pages,
                suspected_scan_pages: vec![],
                default_export_mode: "ExtractText",
            });
        }
        groups.push((file_id.clone(), inspection.file, inspection.fragments));
        files.push(dto);
        scan_files.push(ScanFile {
            default_columns,
            origin: origins[i].clone(),
            workbooks,
            file_id,
            path,
            name,
            format,
            data,
        });
    }
    progress.send("CheckingRisks", total, total, "正在整理识别结果", false);
    let mut parts = groups
        .iter_mut()
        .flat_map(|(_, _, frags)| frags)
        .map(|f| (f.text.as_str(), &mut f.candidates))
        .collect::<Vec<_>>();
    ner::refine_batch(&mut parts);
    let reviewed = review_batch(state, project, &mut parts, progress)?;
    let mut fragments = Vec::new();
    for (file_id, hash, group) in groups {
        plan.include(hash, &group)?;
        for frag in group {
            texts.push(frag.scanned_text());
            fragments.push((file_id.clone(), frag));
        }
    }
    let pieces: Vec<_> = fragments
        .iter()
        .map(|(f, frag)| Piece {
            file_id: f,
            location: &frag.location,
            text: &frag.text,
            detection: &frag.candidates,
        })
        .collect();
    plan.default_regions(
        state
            .checked_prefs()?
            .quick_settings
            .mask_regions_by_default,
    );
    let mut candidates = candidates(
        project,
        &pieces,
        Some(&plan),
        state
            .checked_prefs()?
            .quick_settings
            .mask_regions_by_default,
    );
    append_natural(project, &pieces, &mut candidates);
    append_hints(
        &mut plan,
        &scan_files,
        project,
        &pieces,
        &mut candidates,
        reviewed,
    )?;
    let low_confidence_candidates = candidates
        .iter()
        .filter(|c| c.confidence == "Low")
        .map(|c| {
            use veildraft_core::model::Form;
            (
                c.original.clone(),
                document::LowConfidenceMeta {
                    suggested_kind: c.suggested_kind.into(),
                    suggested_form: match c.suggested_form {
                        "Short" => Form::Short,
                        "EnglishShort" => Form::EnglishShort,
                        _ => Form::Full,
                    },
                    linked_entity_original: c.linked_entity_original.clone(),
                    source: c.source,
                },
            )
        })
        .collect();
    let summary = InspectSummary {
        numbers,
        total_files: files.len(),
        blocked_files: files.iter().filter(|f| f.blocking_error.is_some()).count(),
        low_confidence_count: candidates.iter().filter(|c| c.confidence == "Low").count(),
        unconfirmed_short_aliases: candidates.iter().filter(|c| c.needs_review).count(),
        region_count: candidates.iter().filter(|c| c.is_region).count(),
        public_institution_count: candidates
            .iter()
            .filter(|c| c.is_public_institution)
            .count(),
    };
    let id = new_id("scan");
    progress.check()?;
    let terms = candidates
        .iter()
        .map(|c| view::Term {
            original: c.original.clone(),
            tag: c.preview_tag.clone(),
            state: if c.is_region && !c.default_selected {
                view::State::Excluded
            } else if c.is_public_institution {
                view::State::PublicKept
            } else if !c.default_selected {
                view::State::NeedsReview
            } else {
                view::State::WillMask
            },
        })
        .collect();
    let tabs = files
        .iter()
        .map(|f| {
            (
                f.file_id.clone(),
                if inline.is_some() {
                    "粘贴文字".into()
                } else {
                    f.file_name.clone()
                },
                f.format,
                f.blocking_error.is_some(),
            )
        })
        .collect();
    Ok((
        DocInspectResponse {
            plan: Scan::describe(&plan, &scan_files),
            plan_version: plan.version(),
            input_kind: if inline.is_some() { "Text" } else { "Files" },
            scan_session_id: id,
            files,
            candidates,
            amounts,
            numeric_summary: numbers,
            summary,
            skipped_duplicates: skipped,
        },
        Scan {
            plan,
            staging: false,
            releases: Default::default(),
            offered: Default::default(),
            is_inline_text: inline.is_some(),
            terms,
            tabs,
            low_confidence_candidates,
            files: scan_files,
            locations: fragments
                .iter()
                .map(|(id, f)| (id.clone(), f.location.clone()))
                .collect(),
            texts,
        },
        fragments,
    ))
}

// ---------- 预览与导出 ----------

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileMaskPolicyDto {
    #[serde(default, deserialize_with = "word_selection")]
    selected_word_columns: Option<Columns>,
    #[serde(default)]
    selected_csv_columns: Option<Vec<String>>,
    #[serde(default, alias = "pptEmbeddedWorkbookPolicy")]
    embedded_workbook_policy: Option<String>,
    pub file_id: String,
    #[serde(default)]
    pub pdf_export_mode: Option<String>,
    #[serde(default)]
    pub selected_excel_columns: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub revision_policy: Option<String>,
    #[serde(default)]
    pub image_policy: Option<String>,
    #[serde(default)]
    pub ole_policy: Option<String>,
    #[serde(default)]
    pub mask_sheet_names: Option<bool>,
}

// 缺省保留推荐，显式空对象或空数组都表示清空。
fn word_selection<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Columns>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selection {
        Map(Columns),
        Empty([String; 0]),
    }
    Ok(Option::<Selection>::deserialize(d)?.map(|s| match s {
        Selection::Map(columns) => columns,
        Selection::Empty([]) => Columns::new(),
    }))
}

fn policy_of(dto: Option<&FileMaskPolicyDto>) -> CmdResult<(Policy, bool)> {
    let mut p = Policy::default();
    let Some(d) = dto else { return Ok((p, false)) };
    let bad = || CommandError::new(Code::InvalidInput);
    p.pdf = match d.pdf_export_mode.as_deref() {
        None | Some("ExtractText") => PdfMode::Text,
        Some("RasterRedact") => PdfMode::Blackout(250),
        _ => return Err(bad()),
    };
    p.word_columns = d.selected_word_columns.clone();
    if let Some(cols) = &d.selected_excel_columns {
        let mut c = Columns::new();
        for (sheet, refs) in cols {
            if !refs.is_empty() {
                c.insert(sheet.clone(), refs.iter().cloned().collect());
            }
        }
        p.columns = c;
    }
    p.revisions = match d.revision_policy.as_deref() {
        None => None,
        Some("MaskRevisionsKeepTrack") => Some(Revisions::Mask),
        Some("StripRevisionsAndAuthors") => Some(Revisions::Strip),
        _ => return Err(bad()),
    };
    p.images = match d.image_policy.as_deref() {
        None => None,
        Some("RemoveAllImages") => Some(Images::Remove),
        Some("KeepImagesConfirmed") => Some(Images::KeepConfirmed),
        _ => return Err(bad()),
    };
    let exclude = match d.ole_policy.as_deref() {
        None => false,
        Some("StripEmbeddedOle") => {
            p.strip_ole = true;
            false
        }
        Some("ExcludeFile") => true,
        _ => return Err(bad()),
    };
    if let Some(cols) = &d.selected_csv_columns {
        p.columns = Columns::from([("CSV".into(), cols.iter().cloned().collect())]);
    }
    match d.embedded_workbook_policy.as_deref() {
        None => {}
        Some("ExcludeFile") => return Ok((p, true)),
        Some("MaskEmbeddedWorkbooks") if !p.strip_ole => {
            p.workbooks = Some(document::WorkbookPolicy::Mask)
        }
        Some("StripEmbeddedOle") => {
            p.workbooks = Some(document::WorkbookPolicy::Strip);
            p.strip_ole = true
        }
        _ => return Err(bad()),
    }
    p.mask_sheet_names = d.mask_sheet_names.unwrap_or(false);
    Ok((p, exclude))
}

struct Prepared<'a> {
    files: Vec<&'a ScanFile>,
    policies: Vec<Policy>,
}

fn prepare<'a>(scan: &'a Scan, policies: &[FileMaskPolicyDto]) -> CmdResult<Prepared<'a>> {
    prepare_with_defaults(scan, policies, false)
}
fn prepare_with_defaults<'a>(
    scan: &'a Scan,
    policies: &[FileMaskPolicyDto],
    mask_workbooks: bool,
) -> CmdResult<Prepared<'a>> {
    let mut out = Prepared {
        files: vec![],
        policies: vec![],
    };
    for f in &scan.files {
        let dto = policies.iter().find(|p| p.file_id == f.file_id);
        let (mut p, exclude) = policy_of(dto)?;
        if !dto
            .is_some_and(|d| d.selected_excel_columns.is_some() || d.selected_csv_columns.is_some())
        {
            p.columns.clone_from(&f.default_columns);
        }
        if !exclude {
            if mask_workbooks && f.workbooks && p.workbooks.is_none() && !p.strip_ole {
                p.workbooks = Some(document::WorkbookPolicy::Mask);
            }
            if f.workbooks && p.workbooks.is_none() {
                return Err(CommandError::new(Code::EmbeddedOleBlocked));
            }
            out.files.push(f);
            out.policies.push(p);
        }
    }
    if out.files.is_empty() {
        return Err(CommandError::with(
            Code::InvalidInput,
            "没有可导出的文件",
            "全部文件已排除或无法处理。请返回重新选择文件，或在风险项里改回「排除此文件」以外的选项。",
        ));
    }
    Ok(out)
}

fn inputs<'a>(p: &'a Prepared<'a>) -> Vec<Input<'a>> {
    p.files
        .iter()
        .zip(&p.policies)
        .map(|(f, policy)| Input {
            format: f.format,
            data: &f.data,
            policy,
        })
        .collect()
}

/// 前端只能传具体代号；壳层换算成核心要求的词条键，未知代号直接拒绝。
fn public_words<'a>(
    project: &Project,
    tags: impl Iterator<Item = &'a String>,
) -> CmdResult<BTreeSet<String>> {
    tags.map(|tag| {
        project
            .entities()
            .iter()
            .filter(|e| e.active && !e.from_blocklist())
            .flat_map(|e| &e.aliases)
            .find(|a| {
                a.confirmed
                    && !project.rules().blocked(&a.original)
                    && a.tag.as_deref() == Some(tag.as_str())
            })
            .map(|a| normalized(&a.original))
            .ok_or_else(|| CommandError::new(Code::InvalidInput))
    })
    .collect()
}

fn releasable(project: &Project, leak: &Leak) -> bool {
    leak.entity.is_some_and(|id| {
        project.entities().iter().any(|e| {
            e.id == id
                && e.active
                && !e.from_blocklist()
                && e.aliases.iter().any(|a| {
                    a.confirmed
                        && a.tag.as_ref() == Some(&leak.tag)
                        && !project.rules().blocked(&a.original)
                })
        })
    }) && !project.rules().blocked(&leak.original)
}

fn leak_error(project: &Project, scan: &Scan, leaks: &[Leak]) -> CommandError {
    let hits: Vec<Value> = leaks
        .iter()
        .map(|l| {
            let kind=if l.entity.is_some() || l.candidate.is_some() {None}
                else if l.tag.starts_with("[比率"){Some(document::NumericKind::Ratio)}
                else if l.tag.starts_with("[数值"){Some(document::NumericKind::Quantity)}
                else{Some(document::NumericKind::Amount)};
            let sha = hex(&l.file);
            let file = scan.files.iter().find(|f| hex(&sha2_of(&f.data)) == sha);
            let entity = l
                .entity
                .and_then(|id| project.entities().iter().find(|e| e.id == id));
            json!({
                "fileId": file.map(|f| f.file_id.clone()),
                "fileName": file.map(|f| f.name.clone()),
                "partLabel": part_label(&l.part),
                "matchedTag": l.tag,
                "entityId": l.entity.map(|e| hex(&e)).unwrap_or_else(||format!("amount:{}",l.tag)),
                "original":l.original,"location":l.part,"snippet":l.snippet,
                "allowKey":releasable(project,l).then_some(&l.tag),
                "isAmount":kind==Some(document::NumericKind::Amount),"numericKind":kind,
                "fromBlocklist": entity.is_some_and(|e| e.from_blocklist()) || project.rules().blocked(&l.original),
                "hitCount": l.count,
            })
        })
        .collect();
    let mut groups = BTreeMap::<&str, Vec<usize>>::new();
    for (i, leak) in leaks.iter().enumerate() {
        groups.entry(&leak.tag).or_default().push(i);
    }
    let n: usize = leaks.iter().map(|l| l.count).sum();
    CommandError {
        title: format!("导出已中止：仍发现 {n} 处未替换的敏感原文"),
        message: "在即将导出的文件内部（包括文字、批注或隐藏数据）仍搜到了本项目的敏感词，为防泄密已禁止写出文件。".into(),
        ..CommandError::new(Code::ResidueDetected)
    }
    .detail("groups", json!(groups))
    .detail("planVersion", scan.plan.version().into())
    .detail("hits", Value::Array(hits))
}

pub(crate) fn sha2_of(data: &[u8]) -> [u8; 32] {
    Input {
        format: Format::Txt,
        data,
        policy: &Policy::default(),
    }
    .hash()
}

/// 部件路径转成人话部位，不回传部件内的原文。
fn location_label(loc: &str) -> String {
    let Some((part, detail)) = loc.split_once(".xml ") else {
        return loc.into();
    };
    let section = if part.starts_with("ppt/notesSlides/") {
        "演讲者备注"
    } else if part.starts_with("ppt/comments/") {
        "批注"
    } else if part.starts_with("ppt/slides/") {
        if detail.starts_with("表格") {
            "表格"
        } else {
            "幻灯片"
        }
    } else {
        return loc.into();
    };
    let page = part.trim_start_matches(|c: char| !c.is_ascii_digit());
    format!(
        "第 {page} 页{section} · {}",
        detail.trim_start_matches("表格")
    )
}
fn part_label(part: &str) -> String {
    let p = part.to_ascii_lowercase();
    let label = if p.contains("ppt/embeddings") || p.contains("word/embeddings") {
        "内嵌表格/对象"
    } else if p.contains("notesslides") {
        "演讲者备注"
    } else if p.contains("slides/slide") {
        "幻灯片正文"
    } else if p.contains("ppt/comments") || p.contains("commentauthors") {
        "演示文稿批注"
    } else if p.contains("ppt/charts") {
        "演示文稿图表"
    } else if p.contains("comment") {
        "批注"
    } else if p.contains("header") {
        "页眉"
    } else if p.contains("footer") {
        "页脚"
    } else if p.contains("docprops") || p.contains("core.xml") || p.contains("app.xml") {
        "文档属性"
    } else if p.contains("chart") {
        "图表数据"
    } else if p.contains("pivot") {
        "透视表数据"
    } else if p.contains("sharedstrings") || p.contains("worksheet") || p.contains("sheet") {
        "工作表"
    } else if p.contains("footnote") || p.contains("endnote") {
        "脚注尾注"
    } else if p.contains("document.xml") || p == "正文" || p.is_empty() {
        "正文"
    } else {
        "文档内部隐藏数据"
    };
    label.into()
}

#[derive(Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchSelection {
    ratio_mode: document::NumericMode,
    quantity_mode: document::NumericMode,
    plan_version: Option<u64>,
    included_low_confidence_originals: BTreeSet<String>,
    excluded_originals: BTreeSet<String>,
    included_public_originals: BTreeSet<String>,
    #[serde(default)]
    included_region_originals: BTreeSet<String>,
}

impl BatchSelection {
    fn validate(&self, scan: &Scan) -> CmdResult<()> {
        scan.check_version(self.plan_version)?;
        if !self
            .included_low_confidence_originals
            .iter()
            .all(|word| scan.low_confidence_candidates.contains_key(word))
        {
            return Err(CommandError::new(Code::InvalidInput));
        }
        Ok(())
    }
    fn for_scan(&self, scan: &Scan, project: &Project) -> CmdResult<Options> {
        let mut options = self.options();
        if self.plan_version.is_some() {
            scan.apply_defaults(&mut options);
        }
        options.confirmed_hints = scan.selected(&self.included_low_confidence_originals)?;
        // 已入库的待确认短称仍必须阻断，不能由新扫描静默放行。
        for (word, meta) in &scan.low_confidence_candidates {
            if meta.source == "DefinitionOrGlossary"
                && !options.confirmed_hints.contains_key(word)
                && !(self.plan_version.is_some() && scan.plan.selected(word))
                && find_alias(project, word).is_none()
            {
                options.excluded_originals.insert(word.clone());
            }
        }
        Ok(options)
    }
    fn options(&self) -> Options {
        Options {
            ratio_mode: self.ratio_mode,
            quantity_mode: self.quantity_mode,
            excluded_originals: self.excluded_originals.clone(),
            included_public: self.included_public_originals.clone(),
            included_regions: self.included_region_originals.clone(),
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPreviewMaskRequest {
    pub scan_session_id: String,
    pub amount_mode: ModeDto,
    #[serde(default)]
    pub recipient_note: String,
    pub file_policies: Vec<FileMaskPolicyDto>,
    pub target_file_id: String,
    #[serde(default = "yes")]
    pub changed_only: bool,
    #[serde(default)]
    pub confirmed_public_residue_allow: Vec<String>,
    #[serde(flatten)]
    pub selection: BatchSelection,
}

fn yes() -> bool {
    true
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSegmentDto {
    location: String,
    before: String,
    after: String,
    replacement_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPreviewMaskResponse {
    file_id: String,
    total_replacements: usize,
    segments: Vec<DiffSegmentDto>,
    pending_blockers: Vec<CommandError>,
}

fn preview_key(
    mode: ModeDto,
    note: &str,
    policies: &[FileMaskPolicyDto],
    public: &[String],
    selection: &BatchSelection,
    revision: (u64, u64),
) -> String {
    serde_json::to_string(&json!([mode, note, policies, public, selection, revision]))
        .unwrap_or_default()
}

pub fn doc_preview_mask(
    state: &AppState,
    req: DocPreviewMaskRequest,
) -> CmdResult<DocPreviewMaskResponse> {
    let guard = lock(&state.session);
    let session = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let project = session.vault.project();
    let mut scans = lock(&state.scans);
    let scan = scans
        .get_mut(&req.scan_session_id)
        .ok_or_else(|| CommandError::new(Code::InvalidInput))?;
    req.selection.validate(scan)?;
    let key = preview_key(
        req.amount_mode,
        &req.recipient_note,
        &req.file_policies,
        &req.confirmed_public_residue_allow,
        &req.selection,
        (session.vault.revision(), scan.plan.version()),
    );
    let mut previews = lock(&state.previews);
    if previews
        .get(&req.scan_session_id)
        .is_none_or(|(k, _)| *k != key)
    {
        previews.remove(&req.scan_session_id);
        let public = scan.allow(
            &req.confirmed_public_residue_allow,
            req.selection.plan_version,
        )?;
        let prepared = prepare(scan, &req.file_policies)?;
        let options = Options {
            mode: req.amount_mode.into(),
            // 预览仅在界面完成缩放确认弹窗后才会请求 Scale；导出时会再次校验。
            scale_confirmed: req.amount_mode == ModeDto::Scale,
            note: req.recipient_note.clone(),
            public,
            ..req.selection.for_scan(scan, project)?
        };
        let result = scan.plan.preview(project, &inputs(&prepared), &options);
        match result {
            Ok(p) => {
                previews.insert(req.scan_session_id.clone(), (key, p));
            }
            Err(e) => {
                return Ok(DocPreviewMaskResponse {
                    file_id: req.target_file_id,
                    total_replacements: 0,
                    segments: vec![],
                    pending_blockers: vec![scan.error(e)],
                });
            }
        }
    }
    let prepared_ids: Vec<String> = prepare(scan, &req.file_policies)?
        .files
        .iter()
        .map(|f| f.file_id.clone())
        .collect();
    let (_, preview) = previews
        .get(&req.scan_session_id)
        .ok_or_else(|| CommandError::new(Code::Internal))?;
    let Some(index) = prepared_ids.iter().position(|id| *id == req.target_file_id) else {
        return Err(CommandError::new(Code::InvalidInput));
    };
    let output = preview
        .files
        .get(index)
        .ok_or_else(|| CommandError::new(Code::Internal))?;
    let segments: Vec<_> = output
        .diff
        .iter()
        .filter(|d| !req.changed_only || d.count > 0)
        .map(|d| DiffSegmentDto {
            location: location_label(&d.location),
            before: d.before.clone(),
            after: d.after.clone(),
            replacement_count: d.count,
        })
        .collect();
    Ok(DocPreviewMaskResponse {
        file_id: req.target_file_id,
        total_replacements: output.diff.iter().map(|d| d.count).sum(),
        segments,
        pending_blockers: vec![],
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocExportMaskedRequest {
    pub scan_session_id: String,
    pub task_id: String,
    pub amount_mode: ModeDto,
    pub scale_risk_confirmed: bool,
    pub preview_revision: Option<u64>,
    #[serde(default)]
    pub recipient_note: String,
    #[serde(default)]
    pub file_policies: Vec<FileMaskPolicyDto>,
    pub output_dir: Option<String>,
    #[serde(default)]
    pub preserve_directory_structure: bool,
    #[serde(default)]
    pub auto_suffix_on_exists: bool,
    #[serde(default)]
    pub confirmed_public_residue_allow: Vec<String>,
    #[serde(flatten)]
    pub selection: BatchSelection,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedFileDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    relative_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoding_preserved: Option<bool>,
    file_id: String,
    source_file_name: String,
    output_path: String,
    output_file_name: String,
    format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pdf_export_mode: Option<&'static str>,
    replacement_count: usize,
    amount_processed_count: usize,
    public_anchor_masked_count: usize,
    residue_scan_passed: bool,
    excel_recalc_notice: bool,
    /// 契约增补：纯文本类导出件的脱敏正文，供「一键复制给 AI」直接使用，不含原文。
    #[serde(skip_serializing_if = "Option::is_none")]
    masked_text: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocExportMaskedResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    output_root_dir: Option<PathBuf>,
    batch: BatchSummaryDto,
    snapshot: ProjectSnapshotDto,
    exported_files: Vec<ExportedFileDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_warning: Option<CommandError>,
}

/// 计算不覆盖任何已有文件的目标路径。
pub fn target_path(
    dir: &Path,
    stem: &str,
    suffix: &str,
    ext: &str,
    auto: bool,
    taken: &BTreeSet<PathBuf>,
) -> CmdResult<PathBuf> {
    let first = dir.join(format!("{stem}_{suffix}.{ext}"));
    let free = |p: &Path| !taken.contains(p) && fs::symlink_metadata(p).is_err();
    if free(&first) {
        return Ok(first);
    }
    if !auto {
        return Err(CommandError::with(
            Code::OutputExists,
            "目标位置已有同名文件，为防覆盖已暂停",
            "软件从不覆盖已有文件。请更换保存文件夹，或让软件自动加上序号（如 _脱敏_2）。",
        )
        .detail("fileName", json!(file_name(&first))));
    }
    for n in 2..1000 {
        let p = dir.join(format!("{stem}_{suffix}_{n}.{ext}"));
        if free(&p) {
            return Ok(p);
        }
    }
    Err(CommandError::new(Code::OutputExists))
}

fn output_dir(req_dir: Option<&str>, source: &Path) -> CmdResult<PathBuf> {
    let dir = match req_dir {
        Some(d) => PathBuf::from(d),
        None => source
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| CommandError::new(Code::IoFailed))?,
    };
    let meta = fs::metadata(&dir)?;
    if !meta.is_dir() {
        return Err(CommandError::new(Code::IoFailed));
    }
    Ok(dir)
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "文件".into())
}

pub fn doc_export_masked(
    state: &AppState,
    req: DocExportMaskedRequest,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<DocExportMaskedResponse> {
    let mut progress = Progress::new(state, &req.task_id, channel);
    export(state, &req, &mut progress)
}

fn changed() -> CommandError {
    CommandError::with(
        Code::InvalidInput,
        "项目已更新",
        "请返回上一步重新核对预览，再保存文件。",
    )
}

fn export(
    state: &AppState,
    req: &DocExportMaskedRequest,
    progress: &mut Progress,
) -> CmdResult<DocExportMaskedResponse> {
    if req.amount_mode == ModeDto::Scale && !req.scale_risk_confirmed {
        return Err(CoreError::ScaleRisk.into());
    }
    let mut guard = lock(&state.session);
    let session = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let mut scans = lock(&state.scans);
    let scan = scans
        .get_mut(&req.scan_session_id)
        .ok_or_else(|| CommandError::new(Code::InvalidInput))?;
    if scan.is_inline_text {
        return Err(CoreError::Invalid.into());
    }
    if req
        .preview_revision
        .is_some_and(|v| v != session.vault.revision())
    {
        return Err(changed());
    }
    let public = scan.allow(
        &req.confirmed_public_residue_allow,
        req.selection.plan_version,
    )?;
    let prepared = prepare(scan, &req.file_policies)?;
    // 写出前先确认所有目标路径可用，避免映射本已记账但文件写不出去。
    let root = output_root(
        prepared.files[0].origin.as_ref(),
        req.preserve_directory_structure,
        req.output_dir.as_deref(),
        "脱敏",
        req.auto_suffix_on_exists,
        None,
    )?;
    let mut targets = vec![];
    let mut taken = BTreeSet::new();
    for (f, policy) in prepared.files.iter().zip(&prepared.policies) {
        let ext = match (f.format, policy.pdf) {
            (Format::Pdf, PdfMode::Blackout(_)) => "pdf",
            (Format::Pdf, PdfMode::Markdown) => "md",
            (Format::Pdf, PdfMode::Text) => "txt",
            (other, _) => format_name(other),
        };
        let dir = destination(&root, f.origin.as_ref(), req.output_dir.as_deref(), &f.path)?;
        let t = target_path(
            &dir,
            &stem(&f.name),
            "脱敏",
            ext,
            req.auto_suffix_on_exists,
            &taken,
        )?;
        taken.insert(t.clone());
        targets.push(t);
    }
    progress.check()?;
    req.selection.validate(scan)?;
    let key = preview_key(
        req.amount_mode,
        &req.recipient_note,
        &req.file_policies,
        &req.confirmed_public_residue_allow,
        &req.selection,
        (session.vault.revision(), scan.plan.version()),
    );
    let options = Options {
        mode: req.amount_mode.into(),
        scale_confirmed: req.scale_risk_confirmed,
        note: req.recipient_note.clone(),
        public,
        ..req.selection.for_scan(scan, session.vault.project())?
    };
    progress.send(
        "ScanningResidue",
        0,
        2,
        "正在生成脱敏文件并执行全文件逐字节残留复查…",
        false,
    );
    let cached = {
        let mut previews = lock(&state.previews);
        match previews.remove(&req.scan_session_id) {
            Some((k, p)) if k == key => Some(p),
            other => {
                if let Some(o) = other {
                    previews.insert(req.scan_session_id.clone(), o);
                }
                None
            }
        }
    };
    let ids: Vec<String> = prepared.files.iter().map(|f| f.file_id.clone()).collect();
    let names: Vec<String> = prepared.files.iter().map(|f| f.name.clone()).collect();
    let modes: Vec<Option<&'static str>> = prepared
        .files
        .iter()
        .zip(&prepared.policies)
        .map(|(f, p)| {
            (f.format == Format::Pdf).then_some(if matches!(p.pdf, PdfMode::Blackout(_)) {
                "RasterRedact"
            } else {
                "ExtractText"
            })
        })
        .collect();
    let preview = match cached {
        Some(p) => p,
        None => match scan
            .plan
            .preview(session.vault.project(), &inputs(&prepared), &options)
        {
            Ok(p) => p,
            Err(e) => return Err(scan.error(e)),
        },
    };
    let mut staged = vec![];
    for (out, path) in preview.files.iter().zip(&targets) {
        if ext_of(path) != format_name(out.format) {
            return Err(CoreError::Invalid.into());
        }
        staged.push(folders::stage(&root, path, &out.data)?);
    }
    progress.check()?;
    let mut next = session.vault.project().clone();
    let exported = preview.commit(&mut next)?;
    next.audit_names(&audit_names(&prepared, &targets, &root));
    drop(prepared);
    progress.send("SavingVault", 1, 2, "正在加密保存项目对照表…", false);
    let old = std::mem::replace(session.vault.project_mut(), next);
    let mut incomplete = None;
    let result = session.vault.save_and_publish(|| {
        match folders::publish(staged, &targets) {
            Ok(()) => Ok(()),
            Err((error, false)) => Err(error),
            // 已有文件无法回收时必须留下还原依据并明确报错。
            Err((error, true)) => {
                incomplete = Some(error);
                Ok(())
            }
        }
    });
    let cleanup_warning = match result {
        Ok(()) => None,
        Err(CoreError::Cleanup) => Some(CommandError::new(Code::VaultCleanupWarn)),
        Err(e) => {
            *session.vault.project_mut() = old;
            if matches!(e, CoreError::Stale) {
                drop(scans);
                state.lock_session(&mut guard);
                return Err(CommandError::from(e).detail("sessionLocked", true.into()));
            }
            return Err(e.into());
        }
    };
    // 成功发布后结束版本化会话。仅为旧版的连续导出保留可完整同步的计划。
    if req.selection.plan_version.is_some() || !scan.plan.can_rebase(session.vault.project()) {
        scans.remove(&req.scan_session_id);
    } else {
        scan.plan.rebase(session.vault.project())?;
        scan.staging = false;
        scan.reset_review();
        scan.refresh();
    }
    if let Some(error) = incomplete {
        return Err(CommandError::from(error).detail("mappingSaved", true.into()));
    }
    progress.send("WritingOutput", 2, 2, "脱敏文件已写出", false);
    let mut files = vec![];
    for (i, out) in exported.files.iter().enumerate() {
        let path = &targets[i];
        if ext_of(path) != format_name(out.format) {
            return Err(CommandError::new(Code::Internal));
        }
        state.remember_output(path);
        files.push(ExportedFileDto {
            relative_path: relative_name(&root, path),
            encoding_preserved: matches!(out.format, Format::Txt | Format::Md | Format::Csv)
                .then_some(true),
            file_id: ids[i].clone(),
            source_file_name: names[i].clone(),
            output_path: path.display().to_string(),
            output_file_name: file_name(path),
            format: format_name(out.format),
            pdf_export_mode: modes[i],
            replacement_count: out.diff.iter().map(|d| d.count).sum(),
            amount_processed_count: out.amounts,
            public_anchor_masked_count: out.anchors,
            residue_scan_passed: true,
            excel_recalc_notice: out.format == Format::Xlsx,
            masked_text: matches!(out.format, Format::Txt | Format::Md)
                .then(|| String::from_utf8(out.data.clone()).ok())
                .flatten(),
        });
    }
    let project = session.vault.project();
    let batch = project
        .batches()
        .iter()
        .find(|b| b.id == exported.batch)
        .map(BatchSummaryDto::from)
        .ok_or_else(|| CommandError::new(Code::Internal))?;
    if let Some(path) = &root {
        state.remember_output(path)
    }
    Ok(DocExportMaskedResponse {
        output_root_dir: root,
        batch,
        snapshot: state.snapshot_of(session),
        exported_files: files,
        cleanup_warning,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocScanResidueRequest {
    pub path: String,
}

pub fn doc_scan_residue(state: &AppState, req: DocScanResidueRequest) -> CmdResult<Value> {
    let path = PathBuf::from(&req.path);
    let format = Format::parse(&file_name(&path)).map_err(|_| unsupported(&path))?;
    let data = read_input(&path)?;
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let hits = s.vault.project().doc_scan_residue(format, &data)?;
    let scan = Scan {
        plan: MaskPlan::new(s.vault.project())?,
        staging: false,
        releases: Default::default(),
        offered: Default::default(),
        is_inline_text: false,
        terms: vec![],
        tabs: vec![],
        low_confidence_candidates: Default::default(),
        files: vec![ScanFile {
            default_columns: Columns::new(),
            origin: None,
            workbooks: false,
            file_id: "f0".into(),
            path,
            name: file_name(Path::new(&req.path)),
            format,
            data,
        }],
        locations: vec![],
        texts: vec![],
    };
    let detail = if hits.is_empty() {
        json!([])
    } else {
        leak_error(s.vault.project(), &scan, &hits)
            .detail
            .and_then(|mut d| d.remove("hits"))
            .unwrap_or(json!([]))
    };
    Ok(json!({ "passed": hits.is_empty(), "hits": detail }))
}

// ---------- 回传还原 ----------

#[derive(Deserialize)]
#[serde(tag = "kind")]
pub enum RestoreSource {
    Files {
        paths: Vec<String>,
        #[serde(default, rename = "folderRoot")]
        folder_root: Option<String>,
    },
    File {
        path: String,
    },
    Text {
        text: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPreviewRestoreRequest {
    pub source: RestoreSource,
    pub batch_id: Option<String>,
    pub source_path: Option<String>,
    pub task_id: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReportDto {
    total_confirmed_suspect_count: usize,
    confirmed_suspect_items: Vec<Value>,
    total_exact_count: usize,
    total_variant_count: usize,
    total_suspect_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    word_revisions_preserved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requires_batch_selection: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    candidate_batch_ids: Option<Vec<String>>,
    exact_items: Vec<Value>,
    variant_items: Vec<Value>,
    suspect_items: Vec<Value>,
}

struct SuspectRecord {
    file_index: usize,
    confirmable: bool,
    check: document::ConfirmedSuspect,
}
type Suspects = std::collections::HashMap<String, SuspectRecord>;
fn register_suspects(table: &mut Suspects, n: usize, r: &Report) {
    for i in &r.suspect_items {
        table.insert(
            format!("f{n}-s{}", i.index),
            SuspectRecord {
                file_index: n,
                confirmable: i.suggestion.confirmable,
                check: i.suspect_record(),
            },
        );
    }
}
fn checked(
    table: &Suspects,
    ids: &[String],
) -> CmdResult<BTreeMap<usize, Vec<document::ConfirmedSuspect>>> {
    let mut out = BTreeMap::<usize, Vec<_>>::new();
    for id in ids.iter().collect::<BTreeSet<_>>() {
        let Some(record) = table.get(id).filter(|r| r.confirmable) else {
            return Err(CoreError::SuspectMismatch.into());
        };
        out.entry(record.file_index)
            .or_default()
            .push(record.check.clone());
    }
    Ok(out)
}
fn report_dto(r: &Report) -> ReportDto {
    file_report(r, 0, "粘贴的文字")
}
fn file_report(r: &Report, n: usize, name: &str) -> ReportDto {
    ReportDto {
        total_confirmed_suspect_count:r.confirmed_suspect_items.len(),
        confirmed_suspect_items: r.confirmed_suspect_items.iter().map(|i|{
            json!({
                "suspectId":format!("f{n}-s{}",i.index),
                "fileId":format!("f{n}"),
                "fileName":name,
                "location":location_label(&i.location),
                "kind":i.kind,
                "matchedText":i.matched_text,
                "restoredTo":i.suggestion.suggested_replacement
            })
        }).collect(),
        total_exact_count: r.total_exact_count,
        total_variant_count: r.total_variant_count,
        total_suspect_count: r.total_suspect_count,
        word_revisions_preserved: r.word_revisions_preserved,
        requires_batch_selection: None,
        candidate_batch_ids: None,
        exact_items: r
            .exact_items
            .iter()
            .map(|i| {
                json!({
                    "location":location_label(&i.location),
                    "tag": i.canonical_tag.clone().unwrap_or_else(|| i.matched_text.clone()),
                    "restoredTo": i.restored_to.clone().unwrap_or_default(),
                    "isAmount": i.is_amount,
                })
            })
            .collect(),
        variant_items: r
            .variant_items
            .iter()
            .map(|i| {
                json!({
                    "location":location_label(&i.location),
                    "rawVariant": i.matched_text,
                    "canonicalTag": i.canonical_tag.clone().unwrap_or_default(),
                    "restoredTo": i.restored_to.clone().unwrap_or_default(),
                })
            })
            .collect(),
        suspect_items: r
            .suspect_items
            .iter()
            .map(|i| {
                let mut v = json!({
                    "location":location_label(&i.location),
                    "kind": i.kind,
                    "suspectId":format!("f{n}-s{}",i.index),"fileId":format!("f{n}"),"fileName":name,
                    "matchedText": i.matched_text,
                    "hint": i.hint,
                });
                if let (Some(dst),Value::Object(fields))=(v.as_object_mut(),json!(i.suggestion)){dst.extend(fields)}
                if let Some(x) = &i.inferred_value {
                    v["inferredValue"] = json!(x);
                }
                v
            })
            .collect(),
    }
}

fn selection_report(ids: &[veildraft_core::model::Id]) -> ReportDto {
    ReportDto {
        requires_batch_selection: Some(true),
        candidate_batch_ids: Some(ids.iter().map(|i| hex(i)).collect()),
        ..Default::default()
    }
}

fn restore_input_error(e: CommandError, name: &str) -> CommandError {
    if matches!(e.code, Code::InvalidInput | Code::UnsupportedFormat)
        && e.title != "请选择这份文件对应的外发批次"
    {
        CommandError {
            title: "无法读取这份回传文件".into(),
            message: "请确认文件是 .docx、.xlsx、.txt 或 .md，且没有损坏或加密。如果是单向涂黑后的纯图片 PDF，无法还原。".into(),
            ..e
        }
        .detail("fileName", json!(name))
    } else {
        e
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocPreviewRestoreResponse {
    restore_session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    restored_text: Option<String>,
    report: ReportDto,
}

pub fn doc_preview_restore(
    state: &AppState,
    req: DocPreviewRestoreRequest,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<DocPreviewRestoreResponse> {
    let mut progress = Progress::new(state, &req.task_id, channel);
    progress.send("Restoring", 0, 1, "正在匹配项目代号并还原内容…", true);
    let batch = req.batch_id.as_deref().map(unhex::<16>).transpose()?;
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let mut files = vec![];
    let (paths, root) = match req.source {
        RestoreSource::File { path } => (vec![path], None),
        RestoreSource::Files { paths, folder_root }
            if !paths.is_empty() && paths.iter().all(|p| Path::new(p).is_absolute()) =>
        {
            (paths, folder_root)
        }
        RestoreSource::Text { text } => {
            files.push(RestoreInput {
                origin: None,
                path: None,
                name: "粘贴的文字".into(),
                format: Format::Txt,
                data: Zeroizing::new(text.into_bytes()),
                selection: Selection::default(),
            });
            (vec![], None)
        }
        _ => return Err(CoreError::Invalid.into()),
    };
    let checked_paths = origins(&paths, root.as_deref())?;
    let mut total_bytes = 0;
    for (raw, origin) in paths.into_iter().zip(checked_paths) {
        progress.check()?;
        let p = PathBuf::from(raw);
        let name = file_name(&p);
        let format =
            Format::parse(&name).map_err(|_| restore_input_error(unsupported(&p), &name))?;
        files.push(RestoreInput {
            data: Zeroizing::new(read_source(&p, origin.as_ref(), &mut total_bytes)?),
            origin,
            path: Some(p),
            name,
            format,
            selection: Selection::default(),
        });
    }
    progress.check()?;
    let selection = Selection {
        batch,
        file: req
            .source_path
            .as_deref()
            .map(|p| read_input(Path::new(p)).map(|b| sha2_of(&b)))
            .transpose()?,
    };
    let policy = Policy::default();
    let id = new_id("restore");
    let mut suspects = Suspects::new();
    let project = s.vault.project();
    let mut report = ReportDto::default();
    let mut text = None;
    let total = files.len();
    for (n, f) in files.iter_mut().enumerate() {
        progress.check()?;
        progress.send("Restoring", n, total, "正在还原并核对代号", true);
        let input = Input {
            format: f.format,
            data: &f.data,
            policy: &policy,
        };
        f.selection = selection;
        let result = (|| {
            if selection.batch.is_none() && selection.file.is_none() {
                f.selection.batch = project.batch_for_filename(&f.name, input)?
            }
            project.doc_preview_restore(input, f.selection)
        })();
        match result {
            Ok(r) => {
                if total == 1 && matches!(f.format, Format::Txt | Format::Md) {
                    text = document::decode_text(&r.data).ok()
                }
                register_suspects(&mut suspects, n, &r.report);
                report.append(file_report(&r.report, n, &f.name));
            }
            Err(CoreError::Selection(ids)) => {
                report = selection_report(&ids);
                break;
            }
            Err(e) => return Err(restore_input_error(e.into(), &f.name)),
        }
    }
    progress.check()?;
    let mut restores = lock(&state.restores);
    restores.clear();
    if !report.requires_batch_selection.unwrap_or_default() {
        restores.insert(
            id.clone(),
            RestoreJob {
                files,
                suspects,
                revision: s.vault.revision(),
            },
        );
    }
    progress.send("Restoring", 1, 1, "还原核验完成", false);

    Ok(DocPreviewRestoreResponse {
        restore_session_id: id,
        restored_text: text,
        report,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSaveRestoredRequest {
    #[serde(default)]
    pub confirmed_suspect_ids: Vec<String>,
    pub restore_session_id: String,
    pub output_dir: Option<String>,
    #[serde(default)]
    pub preserve_directory_structure: bool,
    #[serde(default)]
    pub auto_suffix_on_exists: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocSaveRestoredResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    output_root_dir: Option<PathBuf>,
    saved_files: Vec<Value>,
    output_path: String,
    output_file_name: String,
    report: ReportDto,
    snapshot: ProjectSnapshotDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_warning: Option<CommandError>,
}

pub fn doc_save_restored(
    state: &AppState,
    req: DocSaveRestoredRequest,
) -> CmdResult<DocSaveRestoredResponse> {
    let mut guard = lock(&state.session);
    let s = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let mut jobs = lock(&state.restores);
    let job = jobs
        .get(&req.restore_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    if job.revision != s.vault.revision() {
        return Err(CoreError::Stale.into());
    }
    let checks = checked(&job.suspects, &req.confirmed_suspect_ids)?;
    let root = output_root(
        job.files[0].origin.as_ref(),
        req.preserve_directory_structure,
        req.output_dir.as_deref(),
        "还原",
        req.auto_suffix_on_exists,
        None,
    )?;
    let mut outputs = vec![];
    let mut taken = BTreeSet::new();
    let mut saved_files = vec![];
    let mut report = ReportDto::default();
    let mut next = s.vault.project().copy_for_restore();
    for (n, f) in job.files.iter().enumerate() {
        let src = f.path.as_ref().ok_or(CoreError::Invalid)?;
        let dir = destination(&root, f.origin.as_ref(), req.output_dir.as_deref(), src)?;
        let path = target_path(
            &dir,
            &stem(&f.name),
            "还原",
            format_name(f.format),
            req.auto_suffix_on_exists,
            &taken,
        )?;
        taken.insert(path.clone());
        let restored = next.save_confirmed(
            Input {
                format: f.format,
                data: &f.data,
                policy: &Policy::default(),
            },
            f.selection,
            checks.get(&n).map_or(&[], Vec::as_slice),
        )?;
        let one = file_report(&restored.report, n, &f.name);
        saved_files.push(saved(&root, &path, &f.name, &one));
        report.append(one);
        outputs.push((path, Zeroizing::new(restored.data)));
    }
    *s.vault.project_mut() = next;
    jobs.remove(&req.restore_session_id);
    drop(jobs);
    let cleanup_warning = state.save(&mut guard)?;
    for (path, data) in &outputs {
        write_result(&root, path, data)?;
        state.remember_output(path)
    }
    if let Some(path) = &root {
        state.remember_output(path)
    }
    let target = outputs[0].0.clone();
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    Ok(DocSaveRestoredResponse {
        output_root_dir: root,
        saved_files,
        output_path: target.display().to_string(),
        output_file_name: file_name(&target),
        report,
        snapshot: state.snapshot_of(s),
        cleanup_warning,
    })
}

// ---------- 内联文本 ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMaskInlineRequest {
    #[serde(default)]
    ratio_mode: document::NumericMode,
    #[serde(default)]
    quantity_mode: document::NumericMode,
    pub text: String,
    pub amount_mode: ModeDto,
    pub scale_risk_confirmed: bool,
    #[serde(default)]
    pub recipient_note: String,
    pub commit_batch: bool,
    #[serde(default)]
    pub included_region_originals: BTreeSet<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMaskInlineResponse {
    masked_text: String,
    replacement_count: usize,
    public_anchor_masked_count: usize,
    residue_scan_passed: bool,
    new_candidates: Vec<CandidateDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<ProjectSnapshotDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_warning: Option<CommandError>,
}

pub fn text_mask_inline(
    state: &AppState,
    req: TextMaskInlineRequest,
) -> CmdResult<TextMaskInlineResponse> {
    if req.amount_mode == ModeDto::Scale && !req.scale_risk_confirmed {
        return Err(CoreError::ScaleRisk.into());
    }
    if req.text.trim().is_empty() {
        return Err(CommandError::with(
            Code::InvalidInput,
            "没有可处理的文字",
            "输入框是空的，请先粘贴或读取一段文字后再处理。",
        ));
    }
    let mut guard = lock(&state.session);
    let s = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let options = Options {
        mode: req.amount_mode.into(),
        scale_confirmed: req.scale_risk_confirmed,
        note: req.recipient_note.clone(),
        ratio_mode: req.ratio_mode,
        quantity_mode: req.quantity_mode,
        included_regions: req.included_region_originals,
        public: BTreeSet::new(),
        ..Default::default()
    };
    let before: Vec<_> = s.vault.project().entities().iter().map(|e| e.id).collect();
    let out = s
        .vault
        .project_mut()
        .text_mask_inline(&req.text, &options, req.commit_batch)
        .map_err(|e| match e {
            CoreError::Leaks(_) | CoreError::Residue => CommandError::with(
                Code::ResidueDetected,
                "检测到未替换的敏感原文，已阻止复制",
                "发现文字里仍残留未替换的敏感原文，已阻止复制到剪贴板。请检查并补充替换范围。",
            ),
            CoreError::Review => CommandError::with(
                Code::ShortAliasUnconfirmed,
                "有两字以内短简称未确认",
                "这段文字里有两字以内的短简称尚未确认，请先确认是否替换后再复制。",
            ),
            other => other.into(),
        })?;
    let masked = String::from_utf8(out.data).map_err(|_| CommandError::new(Code::Internal))?;
    let pieces: Vec<_> = out
        .candidates
        .iter()
        .map(|f| Piece {
            file_id: "text",
            location: &f.location,
            text: &f.text,
            detection: &f.candidates,
        })
        .collect();
    let grouped = candidates(
        s.vault.project(),
        &pieces,
        None,
        state
            .checked_prefs()?
            .quick_settings
            .mask_regions_by_default,
    );
    let new_ids: BTreeSet<String> = s
        .vault
        .project()
        .entities()
        .iter()
        .filter(|e| !before.contains(&e.id))
        .map(|e| hex(&e.id))
        .collect();
    let new_candidates = grouped
        .into_iter()
        .filter(|c| {
            c.suggested_target_entity_id
                .as_ref()
                .is_none_or(|id| new_ids.contains(id))
        })
        .collect();
    let replacement_count = out.diff.iter().map(|d| d.count).sum();
    let anchors = out.anchors;
    let (snapshot, cleanup_warning) = if req.commit_batch {
        let w = state.save(&mut guard)?;
        let s = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        (Some(state.snapshot_of(s)), w)
    } else {
        (None, None)
    };
    Ok(TextMaskInlineResponse {
        masked_text: masked,
        replacement_count,
        public_anchor_masked_count: anchors,
        residue_scan_passed: true,
        new_candidates,
        snapshot,
        cleanup_warning,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRestoreInlineRequest {
    pub text: String,
    pub batch_id: Option<String>,
    pub source_path: Option<String>,
    pub record_event: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRestoreInlineResponse {
    restored_text: String,
    report: ReportDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<ProjectSnapshotDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cleanup_warning: Option<CommandError>,
}

pub fn text_restore_inline(
    state: &AppState,
    req: TextRestoreInlineRequest,
) -> CmdResult<TextRestoreInlineResponse> {
    let batch = req.batch_id.as_deref().map(unhex::<16>).transpose()?;
    let mut guard = lock(&state.session);
    let s = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let restored = match s.vault.project_mut().text_restore_inline(
        &req.text,
        Selection {
            batch,
            file: req
                .source_path
                .as_deref()
                .map(|p| read_input(Path::new(p)).map(|b| sha2_of(&b)))
                .transpose()?,
        },
        req.record_event,
    ) {
        Ok(r) => r,
        Err(CoreError::Selection(ids)) => {
            return Ok(TextRestoreInlineResponse {
                restored_text: String::new(),
                report: selection_report(&ids),
                snapshot: None,
                cleanup_warning: None,
            });
        }
        Err(e) => return Err(e.into()),
    };
    let text = String::from_utf8(restored.data).map_err(|_| CommandError::new(Code::Internal))?;
    let (snapshot, cleanup_warning) = if req.record_event {
        let w = state.save(&mut guard)?;
        let s = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
        (Some(state.snapshot_of(s)), w)
    } else {
        (None, None)
    };
    Ok(TextRestoreInlineResponse {
        restored_text: text,
        report: report_dto(&restored.report),
        snapshot,
        cleanup_warning,
    })
}

pub fn task_cancel(state: &AppState, task_id: &str) -> Value {
    let flag = lock(&state.tasks).get(task_id).cloned();
    if let Some(f) = &flag {
        f.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    json!({ "cancelled": flag.is_some() })
}

fn audit_names(
    prepared: &Prepared<'_>,
    targets: &[PathBuf],
    root: &Option<PathBuf>,
) -> Vec<(String, String)> {
    prepared
        .files
        .iter()
        .zip(targets)
        .map(|(f, path)| {
            (
                f.origin.as_ref().map_or_else(
                    || f.name.clone(),
                    |o| veildraft_core::folder::display(&o.relative),
                ),
                relative_name(root, path).unwrap_or_else(|| file_name(path)),
            )
        })
        .collect()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Audit {
    batch_id: String,
    format: veildraft_core::report::ReportFormat,
    output_dir: String,
    auto_suffix_on_exists: Option<bool>,
    task_id: Option<String>,
    #[serde(skip)]
    pub on_progress: Option<Channel<ProgressDto>>,
}
pub fn audit(state: &AppState, r: Audit, fast: bool) -> CmdResult<Value> {
    use veildraft_core::report::ReportFormat;
    let task = r.task_id.unwrap_or_else(|| new_id("report"));
    let mut progress = Progress::new(state, &task, r.on_progress.as_ref());
    progress.send("GeneratingReport", 0, 1, "正在核对报告原文残留", true);
    let id = unhex::<16>(&r.batch_id)?;
    let time = veildraft_core::quick::now();
    let version = env!("CARGO_PKG_VERSION");
    let result = if fast {
        let (p, _) = lock(&state.quick).get(state, &r.batch_id)?;
        let project = p.project();
        project.audit_report(
            project.batches().last().ok_or(CoreError::Invalid)?.id,
            r.format,
            Some(&p.meta.short_code),
            time,
            version,
        )
    } else {
        let guard = lock(&state.session);
        guard
            .as_ref()
            .ok_or_else(|| CommandError::new(Code::ProjectLocked))?
            .vault
            .project()
            .audit_report(id, r.format, None, time, version)
    };
    let (bytes, legacy) = result.map_err(|e| match e {
        CoreError::Residue => CommandError::new(Code::ReportLeak),
        _ => e.into(),
    })?;
    progress.check()?;
    let dir = veildraft_core::folder::directory(Path::new(&r.output_dir))
        .map_err(|_| CommandError::new(Code::InvalidInput))?;
    let path = target_path(
        &dir,
        "脱敏处理核对单",
        &r.batch_id[..8],
        match r.format {
            ReportFormat::Text => "txt",
            ReportFormat::Markdown => "md",
        },
        r.auto_suffix_on_exists.unwrap_or(true),
        &Default::default(),
    )?;
    storage::write_new(&path, &bytes)?;
    state.remember_output(&path);
    progress.send("GeneratingReport", 1, 1, "核对单已通过复查并写出", false);
    Ok(
        json!({"batchId":r.batch_id,"format":r.format,"outputPath":path,"fileName":file_name(&path),"sha256":hex(&sha2_of(&bytes)),"generatedAt":time,"zeroSensitiveOriginalVerified":true,"isLegacyBatchSummary":legacy}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn person_cache_preserves_original_offsets_and_never_caches_failure() {
        let mut cache = BTreeMap::new();
        let mut calls = 0;
        for text in [
            "-123,456.78%",
            "林　秋",
            "林　秋",
            "林 秋",
            "林秋2",
            "Li Ming",
        ] {
            let result = model_suggestions(&mut cache, text, || {
                calls += 1;
                Ok(vec![veildraft_core::ner::Suggestion {
                    range: 0..text.len(),
                    kind: veildraft_core::model::Kind::Person,
                }])
            })
            .unwrap();
            if text.starts_with('-') {
                assert!(result.is_empty());
            } else {
                assert_eq!(result[0].range, 0..text.len());
            }
        }
        assert_eq!(calls, 4, "仅完全相同的文本可复用推理，纯数值无需人名模型");
        assert!(model_suggestions(&mut cache, "合成人名", || Err(CoreError::Invalid)).is_err());
        assert!(!cache.contains_key("合成人名"));
    }

    #[test]
    fn word_workbook_policy_is_optional_and_separate_from_ole() {
        let p = Project::new("合成测试".into()).unwrap();
        let data = include_bytes!("../../../fixtures/office-corpus/W14.docx");
        let ins = p
            .doc_inspect_files(&[document::Input {
                format: Format::Docx,
                data,
                policy: &Policy::default(),
            }])
            .remove(0)
            .unwrap();
        let list = risks("f", &ins, 0, Format::Docx);
        assert!(!list.iter().any(|r| r.category == "EmbeddedOle"));
        let item = list
            .iter()
            .find(|r| r.category == "WordEmbeddedWorkbooks")
            .unwrap();
        assert_eq!(item.severity, "Info");
        assert_eq!(
            item.available_actions,
            ["MaskEmbeddedWorkbooks", "StripEmbeddedOle", "ExcludeFile"]
        );
        let parse = |dto| {
            policy_of(Some(
                &serde_json::from_value::<FileMaskPolicyDto>(dto).unwrap(),
            ))
            .unwrap()
        };
        assert!(parse(json!({"fileId":"f"})).0.workbooks.is_none());
        for key in ["embeddedWorkbookPolicy", "pptEmbeddedWorkbookPolicy"] {
            assert!(
                parse(json!({"fileId":"f",key:"MaskEmbeddedWorkbooks"}))
                    .0
                    .workbooks
                    == Some(document::WorkbookPolicy::Mask)
            );
            assert!(
                parse(json!({"fileId":"f",key:"StripEmbeddedOle"}))
                    .0
                    .strip_ole
            );
            assert!(parse(json!({"fileId":"f",key:"ExcludeFile"})).1);
        }
    }

    #[test]
    fn selection_is_backward_compatible_and_invalidates_cached_preview() {
        let mut request = json!({"scanSessionId":"scan","filePolicies":[],"amountMode":"Mask","targetFileId":"doc"});
        let parse = |value| {
            serde_json::from_value::<DocPreviewMaskRequest>(value)
                .unwrap()
                .selection
        };
        let key = |selection: &BatchSelection| {
            preview_key(ModeDto::Mask, "", &[], &[], selection, (1, 1))
        };
        let old = parse(request.clone());
        assert!(old.excluded_originals.is_empty() && old.included_public_originals.is_empty());
        request["excludedOriginals"] = json!(["王总"]);
        let changed = parse(request.clone());
        assert_ne!(key(&old), key(&changed), "取消勾选后不能复用旧预览");
        request["includedPublicOriginals"] = json!(["证监会"]);
        let both = parse(request.clone());
        assert_ne!(key(&changed), key(&both), "公共机构切换后不能复用旧预览");
        assert!(old.included_region_originals.is_empty());
        request["includedRegionOriginals"] = json!(["江苏省"]);
        let selected = parse(request.clone());
        assert_ne!(key(&both), key(&selected), "勾选地区后不能复用旧预览");
        request["taskId"] = json!("task");
        request["scaleRiskConfirmed"] = json!(false);
        let export = serde_json::from_value::<DocExportMaskedRequest>(request).unwrap();
        assert_eq!(key(&selected), key(&export.selection));
        let opts = export.selection.options();
        assert!(
            opts.included_public.contains("证监会") && opts.excluded_originals.contains("王总")
        );
    }

    #[test]
    fn target_path_never_overwrites() {
        let dir = tempfile_dir();
        let taken = BTreeSet::new();
        let first = target_path(&dir, "合同", "脱敏", "txt", false, &taken).unwrap();
        assert_eq!(file_name(&first), "合同_脱敏.txt");
        fs::write(&first, b"x").unwrap();
        let err = target_path(&dir, "合同", "脱敏", "txt", false, &taken).unwrap_err();
        assert_eq!(err.code, Code::OutputExists);
        let second = target_path(&dir, "合同", "脱敏", "txt", true, &taken).unwrap();
        assert_eq!(file_name(&second), "合同_脱敏_2.txt");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unsupported_formats_get_specific_copy() {
        assert_eq!(
            unsupported(Path::new("a.xlsm")).title,
            "暂不支持带宏的表格文件"
        );
        assert_eq!(
            unsupported(Path::new("a.doc")).title,
            "不支持旧版 Office 文件"
        );
        assert_eq!(
            unsupported(Path::new("a.pptm")).title,
            "不支持旧版或带宏的演示文稿"
        );
    }

    #[test]
    fn part_labels_hide_paths() {
        assert_eq!(part_label("word/document.xml"), "正文");
        assert_eq!(part_label("word/header1.xml"), "页眉");
        assert_eq!(part_label("word/footer2.xml"), "页脚");
        assert_eq!(part_label("xl/sharedStrings.xml"), "工作表");
        assert_eq!(part_label("ppt/slides/slide1.xml"), "幻灯片正文");
        assert_eq!(part_label("custom/extra.xml"), "文档内部隐藏数据");
        assert_eq!(part_label("word/comments.xml"), "批注");
        assert_eq!(part_label("docProps/core.xml"), "文档属性");
        assert_eq!(part_label("xl/worksheets/sheet2.xml"), "工作表");
    }

    pub fn tempfile_dir() -> PathBuf {
        let d = std::env::temp_dir().join(new_id("veildraft-ui-test"));
        fs::create_dir_all(&d).unwrap();
        d
    }
}
