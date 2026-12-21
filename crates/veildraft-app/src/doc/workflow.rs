use super::*;
use std::io::Read;
use veildraft_core::bulk;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectText {
    task_id: String,
    text: String,
}
pub fn inspect_text(
    state: &AppState,
    r: InspectText,
    ch: Option<&Channel<ProgressDto>>,
) -> CmdResult<DocInspectResponse> {
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    if r.text.trim().is_empty() || r.text.len() > MAX_BYTES as usize {
        return Err(CoreError::Invalid.into());
    }
    if crate::settings::loading(state) {
        return Err(CommandError::new(Code::Loading));
    }
    let mut progress = Progress::new(state, &r.task_id, ch);
    let (mut response, mut scan, _) = inspect_sources(
        state,
        s.vault.project(),
        &["粘贴文字.txt".into()],
        None,
        Some(&r.text),
        &mut progress,
    )?;
    let file = response.files.first_mut().ok_or(CoreError::Invalid)?;
    if let Some(e) = file.blocking_error.take() {
        return Err(e);
    }
    file.file_name = "粘贴文字".into();
    file.path.clear();
    scan.files[0].name = file.file_name.clone();
    response.plan = scan.summary();
    lock(&state.previews).clear();
    let mut scans = lock(&state.scans);
    scans.clear();
    scans.insert(response.scan_session_id.clone(), scan);
    Ok(response)
}
pub fn export_text(
    state: &AppState,
    r: DocExportMaskedRequest,
    ch: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    let mut progress = Progress::new(state, &r.task_id, ch);
    let mut guard = lock(&state.session);
    let s = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let mut scans = lock(&state.scans);
    let scan = scans
        .get_mut(&r.scan_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    if !scan.is_inline_text || !r.file_policies.is_empty() || r.output_dir.is_some() {
        return Err(CoreError::Invalid.into());
    }
    if r.amount_mode == ModeDto::Scale && !r.scale_risk_confirmed {
        return Err(CoreError::ScaleRisk.into());
    }
    if r.preview_revision.is_some_and(|v| v != s.vault.revision()) {
        return Err(CoreError::Stale.into());
    }
    r.selection.validate(scan)?;
    if !r
        .selection
        .excluded_originals
        .is_disjoint(&r.selection.included_public_originals)
    {
        return Err(CoreError::Invalid.into());
    }
    let key = preview_key(
        r.amount_mode,
        &r.recipient_note,
        &[],
        &r.confirmed_public_residue_allow,
        &r.selection,
        (s.vault.revision(), scan.plan.version()),
    );
    let opts = Options {
        mode: r.amount_mode.into(),
        scale_confirmed: r.scale_risk_confirmed,
        note: r.recipient_note,
        public: scan.allow(&r.confirmed_public_residue_allow, r.selection.plan_version)?,
        ..r.selection.for_scan(scan, s.vault.project())?
    };
    progress.send("ScanningResidue", 0, 2, "正在核对脱敏文字", true);
    progress.check()?;
    let cached = lock(&state.previews).remove(&r.scan_session_id);
    let preview = match cached {
        Some((k, p)) if k == key => p,
        _ => scan
            .plan
            .preview(s.vault.project(), &inputs(&prepare(scan, &[])?), &opts)
            .map_err(|e| scan.error(e))?,
    };
    let file = preview.files.first().ok_or(CoreError::Invalid)?;
    let text = std::str::from_utf8(&file.data).map_err(|_| CoreError::Invalid)?;
    let mut out = json!({
        "maskedText":text,
        "replacementCount":file.diff.iter().map(|d|d.count).sum::<usize>(),
        "amountProcessedCount":file.amounts,
        "publicAnchorMaskedCount":file.anchors,
        "residueScanPassed":true
    });
    progress.check()?;
    preview.commit(s.vault.project_mut())?;
    scans.remove(&r.scan_session_id);
    drop(scans);
    progress.send("SavingVault", 1, 2, "正在加密保存项目对照表", false);
    out["cleanupWarning"] = json!(state.save(&mut guard)?);
    let s = guard.as_ref().ok_or(CoreError::Invalid)?;
    out["snapshot"] = json!(state.snapshot_of(s));
    out["batch"] = json!(BatchSummaryDto::from(
        s.vault
            .project()
            .batches()
            .last()
            .ok_or(CoreError::Invalid)?
    ));
    Ok(out)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewRequest {
    pub scan_session_id: Option<String>,
    pub quick_session_id: Option<String>,
    file_id: Option<String>,
    #[serde(flatten)]
    page: view::Request,
    selection: Option<SelectionInput>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectionInput {
    block_index: usize,
    start: usize,
    end: usize,
    original: String,
}
pub fn project_view(state: &AppState, r: ViewRequest) -> CmdResult<Value> {
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let scans = lock(&state.scans);
    let scan = scans
        .get(r.scan_session_id.as_ref().ok_or(CoreError::Invalid)?)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    scan.view(Some(s.vault.project()), r)
}
impl Scan {
    pub(super) fn view(&self, project: Option<&Project>, r: ViewRequest) -> CmdResult<Value> {
        if !r
            .page
            .overlay
            .included_low_confidence_originals
            .iter()
            .all(|w| self.low_confidence_candidates.contains_key(w))
        {
            return Err(CoreError::Invalid.into());
        }
        let file = self
            .files
            .iter()
            .find(|f| r.file_id.as_ref().is_none_or(|id| *id == f.file_id))
            .ok_or(CoreError::Invalid)?;
        let fragments = |id: &str| {
            let id = id.to_owned();
            self.locations
                .iter()
                .zip(&self.texts)
                .filter(move |((f, _), _)| f == &id)
                .map(|((_, loc), text)| (loc.as_str(), text.text()))
        };
        let blocks = |id: &str| fragments(id).flat_map(|(loc, text)| view::sections(loc, text));
        let mut files = vec![];
        for (id, name, format, excluded) in &self.tabs {
            files.push(json!({"fileId":id,"fileName":name,"format":format,"excluded":excluded,"blockCount":blocks(id).count()}));
        }
        if let Some(sel) = r.selection {
            let (_, text) = blocks(&file.file_id)
                .nth(sel.block_index)
                .ok_or(CoreError::Invalid)?;
            view::check_selection(text, sel.start..sel.end, &sel.original)?;
        }
        let mut out = json!(view::scan_page(
            fragments(&file.file_id),
            sha2_of(&file.data),
            &self.plan,
            &self.terms,
            project,
            r.page
        )?);
        out["files"] = json!(files);
        out["fileId"] = json!(file.file_id);
        out["fileName"] = if self.is_inline_text {
            json!("粘贴文字")
        } else {
            json!(file.name)
        };
        Ok(out)
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind")]
enum BulkSource {
    Text { text: String },
    File { path: PathBuf },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkRequest {
    source: BulkSource,
    default_kind: KindDto,
}
pub struct BulkSession {
    id: String,
    revision: u64,
    preview: bulk::Preview,
}
pub fn preview_bulk(state: &AppState, r: BulkRequest) -> CmdResult<Value> {
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let (data, csv) = match r.source {
        BulkSource::Text { text } => (Zeroizing::new(text.into_bytes()), false),
        BulkSource::File { path } => {
            let ext = ext_of(&path);
            if !path.is_absolute()
                || !matches!(ext.as_str(), "txt" | "csv")
                || !fs::symlink_metadata(&path)?.is_file()
            {
                return Err(CoreError::Invalid.into());
            }
            let mut bytes = Zeroizing::new(vec![]);
            fs::File::open(path)?
                .take(bulk::MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            (bytes, ext == "csv")
        }
    };
    let preview = s
        .vault
        .project()
        .preview_bulk(&data, csv, r.default_kind.into())?;
    let id = new_id("bulk");
    let revision = s.vault.revision();
    let rows = preview.rows();
    let result = json!({
        "importSessionId":id,
        "projectRevision":revision,
        "headerSkipped":preview.header_skipped,
        "summary":preview.summary,
        "rows":&rows[..rows.len().min(2000)],
        "truncated":rows.len()>2000
    });
    *lock(&state.bulk_imports) = Some(std::sync::Arc::new(BulkSession {
        id,
        revision,
        preview,
    }));
    Ok(result)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkCommit {
    import_session_id: String,
    expected_revision: u64,
    skip_conflicts: bool,
}
pub fn commit_bulk(state: &AppState, r: BulkCommit) -> CmdResult<Value> {
    let mut guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    // 保存失败会锁定会话。先释放预检表锁，避免锁定时再次获取同一把锁。
    let job = lock(&state.bulk_imports)
        .as_ref()
        .filter(|j| j.id == r.import_session_id)
        .cloned()
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    if r.expected_revision != job.revision || job.revision != s.vault.revision() {
        return Err(CoreError::Stale.into());
    }
    let (n, result) = state.mutate_locked(&mut guard, |p| {
        p.commit_bulk(&job.preview, r.skip_conflicts)
    })?;
    lock(&state.bulk_imports).take();
    let summary = &job.preview.summary;
    let mut out = json!(result);
    out["addedEntityCount"] = json!(summary.will_add_count);
    out["appendedAliasCount"] = json!(n);
    out["skippedDuplicateCount"] = json!(summary.skipped_duplicate_count);
    out["skippedConflictCount"] = json!(summary.conflict_count);
    out["shortAliasReviewCount"] = json!(summary.short_alias_review_count);
    Ok(out)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRestored {
    restore_session_id: String,
    #[serde(default)]
    confirmed_suspect_ids: Vec<String>,
}
pub fn commit_restored(state: &AppState, r: CommitRestored) -> CmdResult<Value> {
    let mut guard = lock(&state.session);
    let s = guard
        .as_mut()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let mut jobs = lock(&state.restores);
    let job = jobs
        .get(&r.restore_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    let f = &job.files[0];
    if f.path.is_some() {
        return Err(CoreError::Invalid.into());
    }
    if job.revision != s.vault.revision() {
        return Err(CoreError::Stale.into());
    }
    let checks = checked(&job.suspects, &r.confirmed_suspect_ids)?
        .remove(&0)
        .unwrap_or_default();
    let result = s.vault.project_mut().save_confirmed(
        Input {
            format: f.format,
            data: &f.data,
            policy: &Default::default(),
        },
        f.selection,
        &checks,
    )?;
    jobs.remove(&r.restore_session_id);
    drop(jobs);
    let warning = state.save(&mut guard)?;
    Ok(json!({
        "restoredText":document::decode_text(&result.data)?,
        "report":report_dto(&result.report),
        "cleanupWarning":warning,
        "snapshot":state.snapshot_of(guard.as_ref().ok_or(CoreError::Invalid)?)
    }))
}
