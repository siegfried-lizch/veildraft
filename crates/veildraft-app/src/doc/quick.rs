//! 组 H。批次操作串行提交，避免导出与清空交错导致文件失去映射。
use super::*;
use crate::{
    project::{self, SecretField, VaultCreateRequest},
    settings,
};
use veildraft_core::quick::{
    self as core, Basis, InputKind, Meta, QuickBatchPayload as Payload, Resolution, Retention,
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub struct Store {
    pub memory: BTreeMap<String, Zeroizing<Vec<u8>>>,
    pub(super) scans: BTreeMap<String, QuickScan>,
    restores: BTreeMap<String, Restore>,
    converted: BTreeSet<String>,
}
pub(super) struct QuickScan {
    base: Project,
    pub(super) scan: Scan,
    text: bool,
    candidates: Vec<CandidateDto>,
    review: Option<Review>,
    review_options: Option<[u8; 32]>,
    requires_strip: bool,
}
// Keep only the latest failed export in the existing in-memory scan. The
// updated plan already lives on Scan, so there is no second copy to retain.
struct Review {
    task: String,
    version: u64,
    hits: Zeroizing<Vec<u8>>,
}
impl Review {
    fn new(task: &str, scan: &Scan, hits: &Value) -> CmdResult<Self> {
        Ok(Self {
            task: task.into(),
            version: scan.plan.version(),
            hits: Zeroizing::new(serde_json::to_vec(hits).map_err(|_| invalid())?),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewRequest {
    quick_session_id: String,
    task_id: String,
    plan_version: u64,
}
pub(crate) fn review(state: &AppState, r: ReviewRequest) -> CmdResult<Value> {
    let store = lock(&state.quick);
    let expired = || CommandError::new(Code::Expired);
    let s = store.scans.get(&r.quick_session_id).ok_or_else(expired)?;
    let info = s
        .review
        .as_ref()
        .filter(|v| v.task == r.task_id && v.version == r.plan_version)
        .ok_or_else(expired)?;
    s.scan.check_version(Some(info.version))?;
    let hits: Value = serde_json::from_slice(&info.hits).map_err(|_| invalid())?;
    if hits.is_null() {
        Ok(json!({"plan":s.scan.summary()}))
    } else {
        Ok(json!({"hits":hits}))
    }
}
impl Drop for QuickScan {
    fn drop(&mut self) {
        for c in &mut self.candidates {
            c.original.zeroize();
            c.suggested_group_key.zeroize();
            for s in &mut c.samples {
                s.location.zeroize();
                s.snippet.zeroize()
            }
        }
    }
}
struct RestoreFile {
    path: PathBuf,
    data: Zeroizing<Vec<u8>>,
    origin: Option<Origin>,
}
struct Restore {
    pack: Option<(Project, Selection)>,
    batch_id: String,
    files: Vec<RestoreFile>,
    suspects: Suspects,
    is_text: bool,
}

fn invalid() -> CommandError {
    CommandError::new(Code::InvalidInput)
}
fn missing(id: &str) -> CommandError {
    CommandError::new(Code::QuickMissing).detail("batchId", json!(id))
}
fn foreign(m: &Meta) -> CommandError {
    CommandError::new(Code::QuickForeign)
        .detail("batchId", json!(m.batch_id))
        .detail("shortCode", json!(m.short_code))
}
fn item(m: &Meta, p: Option<&Payload>, memory: bool) -> Value {
    let retention = p.map_or_else(
        || {
            if m.expires_at == Retention::Days30.deadline(m.created_at) {
                Retention::Days30
            } else if m.expires_at.is_some() {
                Retention::Days7
            } else {
                Retention::Manual
            }
        },
        |p| p.retention,
    );
    json!({
        "batchId": m.batch_id, "shortCode": m.short_code, "createdAt": m.created_at,
        "expiresAt": m.expires_at, "retentionAtCreation": retention,
        "memoryOnly": memory, "decryptableOnThisHost": p.is_some(),
        "inputKind": m.input_kind, "fileCount": m.file_count,
        "displayTitle": p.map_or("其他电脑生成的记录", |p| &p.display_title),
        "exportedPaths": p.map_or(&[][..], |p| p.exported_paths.as_slice()),
        "exportedKeyFile": p.is_some_and(|p|p.exported_key_file),
        "amountMode": p.map_or(ModeDto::Mask, |p| p.mode().into())
    })
}
impl Store {
    pub(crate) fn forget_review(&mut self) {
        for s in self.scans.values_mut() {
            s.review = None;
            s.scan.reset_review();
        }
    }
    pub fn clear_views(&mut self) {
        self.scans.clear();
        self.restores.clear();
    }

    pub fn purge(&mut self, state: &AppState) -> CmdResult<usize> {
        let data = state.data_dir()?;
        let n = core::purge(
            &data,
            core::now(),
            state.checked_prefs()?.quick_settings.retention,
            false,
        )?;
        if n > 0 {
            lock(&state.merge_previews).take();
            self.restores.clear()
        }
        Ok(n)
    }
    fn insert(&mut self, p: &Payload) -> CmdResult<()> {
        self.memory.insert(p.meta.batch_id.clone(), p.memory()?);
        Ok(())
    }
    pub(super) fn get(&self, state: &AppState, id: &str) -> CmdResult<(Payload, bool)> {
        if !core::valid_id(id) {
            return Err(invalid());
        }
        if let Some(bytes) = self.memory.get(id) {
            return Ok((Payload::from_memory(bytes)?, true));
        }
        let data = state.data_dir()?;
        let m = core::list(&data)?
            .into_iter()
            .find(|m| m.batch_id == id)
            .ok_or_else(|| missing(id))?;
        if m.expired(core::now(), state.checked_prefs()?.quick_settings.retention) {
            return Err(missing(id));
        }
        let p = core::load_batch(&data, &m).map_err(|e| match e {
            CoreError::NewerVersion => e.into(),
            _ => foreign(&m),
        })?;
        Ok((p, false))
    }
    fn remove(&mut self, state: &AppState, id: &str) -> CmdResult<Option<CommandError>> {
        if !core::valid_id(id) {
            return Err(invalid());
        }
        let memory = self.memory.contains_key(id);
        let mut warning = None;
        if memory {
            self.memory.remove(id);
        } else {
            let data = state.data_dir()?;
            let meta = core::list(&data)?
                .into_iter()
                .find(|m| m.batch_id == id)
                .ok_or_else(|| missing(id))?;
            match core::shred(&data, &meta) {
                Err(CoreError::Credentials | CoreError::Crypto) => return Err(foreign(&meta)),
                Ok(()) => {}
                Err(CoreError::Cleanup) => {
                    warning = Some(CommandError::new(Code::VaultCleanupWarn))
                }
                Err(e) => return Err(e.into()),
            }
        }
        let mut merge = lock(&state.merge_previews);
        if merge.as_ref().is_some_and(|m| m.batch_id == id) {
            merge.take();
        }
        self.converted.remove(id);
        self.restores.retain(|_, r| r.batch_id != id);
        Ok(warning)
    }
    fn available(&self, state: &AppState, include_memory: bool) -> CmdResult<Vec<Payload>> {
        let data = state.data_dir()?;
        let policy = state.checked_prefs()?.quick_settings.retention;
        let mut out = vec![];
        if include_memory {
            for bytes in self.memory.values() {
                out.push(Payload::from_memory(bytes)?);
            }
        }
        for m in core::list(&data)? {
            if !m.expired(core::now(), policy)
                && let Ok(p) = core::load_batch(&data, &m)
            {
                out.push(p)
            }
        }
        out.sort_by_key(|p| std::cmp::Reverse(p.meta.created_at));
        Ok(out)
    }
}
pub fn allowed(state: &AppState, path: &Path) -> bool {
    lock(&state.quick).available(state, true).is_ok_and(|v| {
        v.iter()
            .any(|p| p.exported_paths.iter().any(|f| Path::new(f) == path))
    })
}
pub fn close(state: &AppState) -> CmdResult<()> {
    let mut store = lock(&state.quick);
    for (id, b) in &store.memory {
        if !store.converted.contains(id) && !Payload::from_memory(b)?.exported_key_file {
            return Err(CommandError::new(Code::QuickMemory).detail("memoryOnly", json!(true)));
        }
    }
    if let Ok(data) = state.data_dir() {
        // 偏好损坏也允许退出。仅按批次创建时写入的期限清理，避免扩大删除范围。
        let policy = state
            .checked_prefs()
            .map_or(Retention::Manual, |p| p.quick_settings.retention);
        core::purge(&data, core::now(), policy, true)?;
    }
    *store = Store::default();
    state.lock_session(&mut lock(&state.session));
    lock(&state.rules).take();
    Ok(())
}
pub fn list(state: &AppState) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let n = store.purge(state)?;
    let data = state.data_dir()?;
    let metas = core::list(&data)?;
    let mut items = vec![];
    for m in &metas {
        items.push(item(m, core::load_batch(&data, m).ok().as_ref(), false))
    }
    for bytes in store.memory.values() {
        let p = Payload::from_memory(bytes)?;
        items.push(item(&p.meta, Some(&p), true))
    }
    items.sort_by_key(|i| std::cmp::Reverse(i["createdAt"].as_u64()));
    Ok(
        json!({"batches":items,"purgedExpiredCount":n,"diskBatchCount":metas.len(),"memoryBatchCount":store.memory.len()}),
    )
}
pub fn delete(state: &AppState, id: &str) -> CmdResult<Value> {
    let mut out = json!({"deleted":true,"batchId":id});
    if let Some(w) = lock(&state.quick).remove(state, id)? {
        out["cleanupWarning"] = json!(w)
    }
    Ok(out)
}
#[derive(Default, Deserialize, PartialEq)]
pub enum Scope {
    #[default]
    All,
    DiskOnly,
    MemoryOnly,
}
#[derive(Default, Deserialize)]
pub struct Clear {
    #[serde(default)]
    scope: Scope,
}
pub fn clear(state: &AppState, r: Clear) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    store.scans.clear();
    let mut ids = vec![];
    if r.scope != Scope::DiskOnly {
        ids.extend(store.memory.keys().cloned())
    }
    if r.scope != Scope::MemoryOnly {
        ids.extend(
            core::list(&state.data_dir()?)?
                .into_iter()
                .map(|m| m.batch_id),
        )
    }
    let mut out = json!({});
    let mut failed = 0;
    for id in &ids {
        match store.remove(state, id) {
            Ok(Some(w)) => out["cleanupWarning"] = json!(w),
            Ok(None) => {}
            Err(e) => {
                failed += 1;
                out["cleanupWarning"] = json!(e)
            }
        }
    }
    out["deletedCount"] = json!(ids.len() - failed);
    out["failedCount"] = json!(failed);
    Ok(out)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyExport {
    batch_id: String,
    password: SecretField,
    output_dir: String,
    #[serde(default = "yes")]
    auto_suffix_on_exists: bool,
}
// Desktop rejects shared temporary folders. Mobile writes only to its
// canonical private outbox, which may itself be under the process temp dir.
fn check_output(state: &AppState, dir: &Path) -> CmdResult<()> {
    if let Some(mobile) = &state.mobile {
        let real = veildraft_core::folder::directory(dir)?;
        if !real.starts_with(&mobile.outbox) {
            return Err(invalid());
        }
    } else {
        core::check_destination(dir)?;
    }
    Ok(())
}
pub fn export_key(state: &AppState, r: KeyExport) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let (mut p, memory) = store.get(state, &r.batch_id)?;
    let dir = Path::new(&r.output_dir);
    check_output(state, dir)?;
    if !dir.is_absolute() {
        return Err(invalid());
    }
    let path = target_path(
        dir,
        "素稿还原钥匙",
        &p.meta.short_code,
        "vdkey",
        r.auto_suffix_on_exists,
        &Default::default(),
    )?;
    storage::write_new(&path, &p.export_key(r.password.0)?)?;
    state.remember_output(&path);
    if memory {
        p.exported_key_file = true;
        store.insert(&p)?
    } else {
        core::mark_exported(&state.data_dir()?, &p.meta)?
    }
    Ok(json!({"batchId":r.batch_id,"outputPath":path,"fileName":file_name(&path)}))
}
#[derive(Deserialize)]
pub struct KeyImport {
    path: PathBuf,
    password: SecretField,
}
pub fn import_key(state: &AppState, r: KeyImport) -> CmdResult<Value> {
    import_with_policy(state, r, false)
}
pub(crate) fn import_with_policy(
    state: &AppState,
    r: KeyImport,
    persist: bool,
) -> CmdResult<Value> {
    if ext_of(&r.path) != "vdkey" || !r.path.is_absolute() {
        return Err(invalid());
    }
    let mut p = Payload::import_key(&read_input(&r.path)?, r.password.0)?;
    let mut store = lock(&state.quick);
    let disk = core::list(&state.data_dir()?)?;
    if persist {
        let prefs = state.checked_prefs()?.quick_settings;
        if prefs.memory_only_mode
            || prefs.retention == Retention::OnExit
            || store.memory.contains_key(&p.meta.batch_id)
            || disk.iter().any(|m| m.batch_id == p.meta.batch_id)
        {
            return Err(invalid());
        }
        p.retention = prefs.retention;
        p.meta.expires_at = p.retention.deadline(p.meta.created_at);
        core::save_batch(&state.data_dir()?, &mut p)?;
        return Ok(json!({"batch":item(&p.meta,Some(&p),false)}));
    }
    while disk.iter().any(|m| m.batch_id == p.meta.batch_id)
        || store.memory.contains_key(&p.meta.batch_id)
    {
        p.separate_import()?;
    }
    store.insert(&p)?;
    Ok(json!({"batch":item(&p.meta,Some(&p),true)}))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Convert {
    batch_id: String,
    #[serde(flatten)]
    vault: VaultCreateRequest,
    #[serde(default = "yes")]
    delete_quick_batch_after_convert: bool,
}
pub fn convert(state: &AppState, r: Convert) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let (p, memory) = store.get(state, &r.batch_id)?;
    let mut out = json!(project::create_from(state, r.vault, Some(&p))?);
    store.clear_views();
    if memory {
        store.converted.insert(r.batch_id.clone());
    }
    out["convertedFromBatchId"] = json!(r.batch_id);
    out["quickBatchDeleted"] = json!(false);
    if r.delete_quick_batch_after_convert {
        match store.remove(state, &r.batch_id) {
            Ok(w) => {
                out["quickBatchDeleted"] = json!(true);
                if let Some(w) = w {
                    out["quickDeleteWarning"] = json!(w)
                }
            }
            Err(e) => out["quickDeleteWarning"] = json!(e),
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
#[serde(tag = "kind")]
pub enum Source {
    Files {
        paths: Vec<String>,
        #[serde(default, rename = "folderRoot")]
        folder_root: Option<String>,
    },
    Text {
        text: String,
    },
}
impl Source {
    fn root(&self) -> Option<&str> {
        match self {
            Self::Files { folder_root, .. } => folder_root.as_deref(),
            _ => None,
        }
    }
    fn parts(&self) -> CmdResult<(Vec<String>, Option<&str>)> {
        match self {
            Self::Text { text } if !text.trim().is_empty() && text.len() <= MAX_BYTES as usize => {
                Ok((vec!["粘贴文字.txt".into()], Some(text)))
            }
            Self::Files { paths, .. }
                if !paths.is_empty() && paths.iter().all(|p| Path::new(p).is_absolute()) =>
            {
                Ok((paths.clone(), None))
            }
            _ => Err(invalid()),
        }
    }
    fn read(&self) -> CmdResult<(Vec<ScanFile>, bool)> {
        let (paths, text) = self.parts()?;
        let origins = origins(&paths, self.root())?;
        let mut total_bytes = 0;
        let mut files = vec![];
        for (i, raw) in paths.into_iter().enumerate() {
            let path = PathBuf::from(raw);
            let name = file_name(&path);
            if ext_of(&path) == "pdf" {
                return Err(pdf_error(&name));
            }
            let format = core::quick_format(&name)?;
            let data = text.map_or_else(
                || read_source(&path, origins[i].as_ref(), &mut total_bytes),
                |s| Ok(s.as_bytes().to_vec()),
            )?;
            files.push(ScanFile {
                default_columns: Columns::new(),
                origin: origins[i].clone(),
                workbooks: false,
                file_id: format!("f{i}"),
                path,
                name,
                format,
                data,
            });
        }
        Ok((files, text.is_some()))
    }
}
fn pdf_error(name: &str) -> CommandError {
    CommandError::new(Code::QuickPdf).detail("fileName", json!(name))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspect {
    source: Source,
    task_id: String,
    force_flow: Option<core::Direction>,
    #[serde(default)]
    supports_ole_review: bool,
}
fn new_project(state: &AppState) -> CmdResult<Project> {
    let mut p = Project::new("极速处理".into())?;
    let rules = project::read_global_rules(state)?.into();
    p.apply_rules(&rules)?;
    Ok(p)
}
pub fn inspect(
    state: &AppState,
    r: Inspect,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    if state.mobile.is_none() && settings::loading(state) {
        return Err(CommandError::new(Code::Loading).detail("state", json!("Loading")));
    }
    let mut progress = Progress::new(state, &r.task_id, channel);
    let (mut paths, text) = r.source.parts()?;
    let mut pdf = vec![];
    paths.retain(|raw| {
        let path = Path::new(raw);
        if Format::parse(&file_name(path)).ok() != Some(Format::Pdf) {
            return true;
        }
        let name = file_name(path);
        pdf.push(json!({
            "fileId":format!("pdf{}",pdf.len()),"fileName":name,"path":raw,"error":pdf_error(&name)
        }));
        false
    });
    let mut store = lock(&state.quick);
    let project = if paths.is_empty() {
        Project::new("格式检查".into())?
    } else {
        new_project(state)?
    };
    let (mut dto, scan, fragments) = inspect_sources(
        state,
        &project,
        &paths,
        r.source.root(),
        text,
        &mut progress,
    )?;
    // strip_ole also removes workbooks. Never offer it for mixed packages.
    let risks = || dto.files.iter().flat_map(|f| &f.risks);
    let ole = state.mobile.is_some() && risks().any(|r| r.category == "EmbeddedOle");
    if ole
        && (!r.supports_ole_review
            || risks()
                .any(|r| matches!(r.category, "WordEmbeddedWorkbooks" | "PptEmbeddedWorkbooks")))
    {
        return Err(CommandError::new(Code::EmbeddedOleBlocked));
    }
    let mut restore = vec![];
    let mut mask = vec![];
    // 纯缩放可能没有任何占位符。只信任本机可解的外发指纹或对应的文件短码，
    // 不以正文相似度把新合同导向还原。显式指定方向时不查历史。
    let mut loaded = None;
    let mut scaled = BTreeSet::new();
    let mut codes = BTreeSet::new();
    if r.force_flow.is_none()
        && dto.files.iter().any(|f| {
            f.numeric_summary.amount_count > 0 || core::parse_code(Path::new(&f.path)).is_some()
        })
    {
        let batches = store.available(state, true)?;
        for batch in &batches {
            let hashes = batch.scaled_outputs();
            if !hashes.is_empty() {
                codes.insert(batch.meta.short_code.clone());
                scaled.extend(hashes.iter().map(|h| hex(h)));
            }
        }
        loaded = Some(batches);
    }
    for f in &mut dto.files {
        f.recommended_amount_mode = ModeDto::Mask;
        if scaled.contains(&f.sha256)
            || core::parse_code(Path::new(&f.path)).is_some_and(|code| codes.contains(&code))
            || fragments
                .iter()
                .any(|(id, frag)| *id == f.file_id && document::collision(&frag.text))
        {
            restore.push(f.path.clone())
        } else {
            mask.push(f.path.clone())
        }
    }
    let mut out = json!({"nerEngine":settings::status(state)});
    if let Some(m) = &state.mobile {
        let count = text.map_or_else(
            || {
                fragments
                    .iter()
                    .map(|(_, f)| f.text.chars().count())
                    .sum::<usize>()
            },
            |t| t.chars().count(),
        );
        out["textCharCount"] = json!(count);
        out["exceedsMobileModelLengthLimit"] = json!(count > 20000);
        out["modelSkippedDueToLength"] = json!(count > 20000 && !lock(&m.runtime).allow_large);
    }
    let flow = core::detect_flow(mask.len(), restore.len(), paths.is_empty(), r.force_flow);
    if ole && flow != "Mask" {
        return Err(CommandError::new(Code::EmbeddedOleBlocked));
    }
    out["detectedFlow"] = json!(flow);
    store.scans.clear();
    if flow == "Mixed" {
        out["mixed"] = json!({"maskPaths":mask,"restorePaths":restore})
    }
    if flow == "Restore" && scan.files.is_empty() {
        return Err(invalid());
    }
    if flow == "Restore" {
        progress.send("MatchingBatch", 0, 1, "正在匹配外发记录", true);
        let batches = match loaded {
            Some(batches) => batches,
            None => store.available(state, true)?,
        };
        out["restore"] = matching(
            &mut store,
            &batches,
            &scan.files,
            text.is_some(),
            Some(&mut progress),
        )?;
    }
    if flow == "Mask" || !pdf.is_empty() {
        for c in &mut dto.candidates {
            if c.is_public_institution {
                c.source = "PublicInstitutionList"
            } else if project.rules().blocked(&c.original) {
                c.source = "GlobalBlocklist";
                c.reason = "已设为总是替换";
            }
        }
        let (low, normal): (Vec<_>, Vec<_>) =
            dto.candidates.iter().partition(|c| c.confidence == "Low");
        let mut summary = json!(dto.summary);
        summary["validFiles"] = json!(scan.files.len());
        summary["pdfRedirectCount"] = json!(pdf.len());
        out["mask"] = json!({
            "quickSessionId":dto.scan_session_id,"planVersion":dto.plan_version, "plan":dto.plan, "files":dto.files, "pdfRedirects":pdf,
            "skippedDuplicates":dto.skipped_duplicates, "candidates":normal,
            "lowConfidenceCandidates":low, "amounts":dto.amounts,
            "recommendedAmountMode":"Mask", "summary":summary, "numericSummary":dto.numeric_summary
        });
        if flow == "Mask" {
            store.scans.insert(
                dto.scan_session_id,
                QuickScan {
                    base: project,
                    scan,
                    text: text.is_some(),
                    candidates: dto.candidates,
                    review: None,
                    review_options: None,
                    requires_strip: ole,
                },
            );
        }
    }
    Ok(out)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    quick_session_id: String,
    original: String,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}
pub fn context(state: &AppState, r: Context) -> CmdResult<Value> {
    let store = lock(&state.quick);
    let s = store
        .scans
        .get(&r.quick_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    let tag = s.scan.plan.tag(&r.original);
    let mut data = context_samples(&s.scan, &r.original, r.limit, r.offset, tag.as_deref())?;
    // Review can discover text in parts absent from the initial document view.
    if state.mobile.is_some() && data["totalOccurrences"] == 0 {
        let mut count = 0;
        let mut samples = Vec::new();
        let replacement = tag.as_deref().unwrap_or("自动分配代号");
        for o in &s.scan.plan.occurrences {
            if o.source != "review" || o.word != r.original {
                continue;
            }
            let Some(start) = o.snippet.find(&o.word) else {
                continue;
            };
            count += 1;
            if count <= r.offset || samples.len() >= r.limit.unwrap_or(3).min(200) {
                continue;
            }
            let a = o.snippet[..start].encode_utf16().count();
            samples.push(json!({
                "location":o.location, "beforeSnippet":o.snippet,
                "afterSnippet":o.snippet.replacen(&o.word,replacement,1),
                "highlightStart":a, "highlightEnd":a+o.word.encode_utf16().count(),
                "afterHighlightStart":a,"afterHighlightEnd":a+replacement.encode_utf16().count()
            }));
        }
        data["totalOccurrences"] = json!(count);
        data["samples"] = Value::Array(samples);
    }
    Ok(data)
}

#[derive(Deserialize, Serialize)]
pub struct Manual {
    kind: KindDto,
    original: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    plan_version: Option<u64>,
    quick_session_id: String,
    task_id: String,
    excluded_originals: BTreeSet<String>,
    included_public_originals: BTreeSet<String>,
    #[serde(default)]
    included_region_originals: BTreeSet<String>,
    #[serde(default)]
    included_low_confidence_originals: BTreeSet<String>,
    #[serde(default)]
    extra_manual_terms: Vec<Manual>,
    #[serde(default)]
    ratio_mode: document::NumericMode,
    #[serde(default)]
    quantity_mode: document::NumericMode,
    amount_mode: ModeDto,
    #[serde(default)]
    scale_risk_confirmed: bool,
    file_policies: Vec<FileMaskPolicyDto>,
    output_dir: Option<String>,
    #[serde(default)]
    preserve_directory_structure: bool,
    #[serde(default = "yes")]
    fallback_to_documents_on_readonly: bool,
    #[serde(default = "yes")]
    auto_suffix_on_exists: bool,
    #[serde(default)]
    confirmed_public_residue_allow: Vec<String>,
}
pub(super) fn writable(dir: &Path) -> bool {
    // Windows 特殊目录的只读属性不代表写权限。先拒绝链接，再实际试写。
    storage::check_directory(dir).is_ok() && tempfile::NamedTempFile::new_in(dir).is_ok()
}
pub fn export(
    state: &AppState,
    r: Export,
    documents: Option<PathBuf>,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    if r.amount_mode == ModeDto::Scale && !r.scale_risk_confirmed {
        return Err(CoreError::ScaleRisk.into());
    }
    let mut progress = Progress::new(state, &r.task_id, channel);
    let mut store = lock(&state.quick);
    let s = store
        .scans
        .get_mut(&r.quick_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    s.review = None;
    if state.mobile.is_some() {
        // Decisions apply to one unchanged plan and masking policy, not to a
        // task id or output directory (both can change on an I/O retry).
        let options = Zeroizing::new(
            serde_json::to_vec(&(
                s.scan.plan.version(),
                r.amount_mode,
                r.ratio_mode,
                r.quantity_mode,
                &r.file_policies,
                &r.excluded_originals,
                &r.included_public_originals,
                &r.included_region_originals,
                &r.included_low_confidence_originals,
                &r.extra_manual_terms,
            ))
            .map_err(|_| invalid())?,
        );
        let key = sha2_of(&options);
        if s.review_options.replace(key) != Some(key) {
            s.scan.reset_review();
        }
    }
    if s.requires_strip
        && !s.scan.files.iter().all(|file| {
            r.file_policies
                .iter()
                .find(|p| p.file_id == file.file_id)
                .is_some_and(|p| p.ole_policy.as_deref() == Some("StripEmbeddedOle"))
        })
    {
        return Err(CommandError::new(Code::EmbeddedOleBlocked));
    }
    let current: veildraft_core::model::GlobalRules = project::read_global_rules(state)?.into();
    if &current != s.base.rules() {
        return Err(CommandError::new(Code::PlanStale).detail("rescanRequired", true.into()));
    }
    let settings = state.checked_prefs()?.quick_settings;
    let memory = settings.memory_only_mode
        || (state.mobile.is_some() && settings.retention == Retention::OnExit);
    let retention = if memory {
        Retention::OnExit
    } else {
        settings.retention
    };
    let public = s
        .scan
        .allow(&r.confirmed_public_residue_allow, r.plan_version)?;
    if state.mobile.is_some() {
        // Consume the one-shot offers, retaining accepted words for subsequent rounds.
        s.scan.offered.clear();
    }
    let mut prepared = prepare_with_defaults(&s.scan, &r.file_policies, state.mobile.is_some())?;
    let mut texts = vec![];
    for (file, policy) in prepared.files.iter().zip(&mut prepared.policies) {
        policy.images.get_or_insert(Images::Remove);
        policy.revisions.get_or_insert(Revisions::Mask);
        texts.extend(
            s.scan
                .locations
                .iter()
                .zip(&s.scan.texts)
                .filter(|((id, _), _)| *id == file.file_id)
                .map(|(_, text)| text),
        );
    }
    let mut project = s.base.clone();
    let mut plan = s.scan.plan.clone();
    let mut excluded = r.excluded_originals;
    for c in &s.candidates {
        if c.source != "ModelFusion"
            && c.confidence == "Low"
            && !(r.plan_version.is_some() && plan.selected(&c.original))
            && !r.included_low_confidence_originals.contains(&c.original)
        {
            excluded.insert(c.original.clone());
        }
    }
    let mut regions = r.included_region_originals;
    for term in r.extra_manual_terms {
        if term.kind == KindDto::Region && !excluded.contains(&term.original) {
            regions.insert(term.original.clone());
        }
        if !excluded.contains(&term.original) {
            let old = excluded
                .iter()
                .filter(|w| normalized(w).contains(&normalized(&term.original)))
                .filter_map(|w| plan.find(w))
                .filter(|(_, a)| a.form == veildraft_core::model::Form::Full)
                .map(|(e, _)| e.id)
                .collect::<Vec<_>>();
            let op = match old.as_slice() {
                [id] if plan.find(&term.original).is_none() => {
                    PlanEdit::RenameFull(*id, term.original, term.kind.into())
                }
                _ => PlanEdit::AddTerm(term.original, term.kind.into()),
            };
            plan.edit(plan.version(), op)?;
        }
    }
    let mut opts = Options {
        confirmed_hints: s.scan.selected(&r.included_low_confidence_originals)?,
        ratio_mode: r.ratio_mode,
        quantity_mode: r.quantity_mode,
        mode: r.amount_mode.into(),
        scale_confirmed: r.scale_risk_confirmed,
        public,
        excluded_originals: excluded,
        included_public: r.included_public_originals,
        included_regions: regions,
        ..Default::default()
    };
    if r.plan_version.is_some() {
        s.scan.apply_defaults(&mut opts);
    }
    progress.send("ScanningResidue", 0, 1, "正在复查文件残留", true);
    progress.check()?;
    if state.mobile.is_some()
        && let Err(e) = plan.check_mobile_review(&opts)
    {
        if matches!(e, CoreError::Residue) {
            let regions: BTreeSet<_> = plan
                .occurrences
                .iter()
                .filter(|o| {
                    o.source == "region"
                        && (plan.selected(&o.word) || opts.included_regions.contains(&o.word))
                })
                .map(|o| normalized(&o.word))
                .collect();
            let mut seen = BTreeSet::new();
            let hits: Vec<_> = plan
                .occurrences
                .iter()
                .filter(|o| {
                    o.source == "public"
                        && !plan.selected(&o.word)
                        && !opts.included_public.contains(&o.word)
                        && seen.insert(&o.word)
                })
                .filter(|o| {
                    let name = normalized(&o.word);
                    regions.iter().any(|r| name.contains(r))
                })
                .map(|o| {
                    json!({"original":o.word,"location":o.location,"partLabel":part_label(&o.location),"snippet":o.snippet,
                        "allowKey":null,"regionConflict":true})
                })
                .collect();
            s.review = Some(Review::new(&r.task_id, &s.scan, &Value::Array(hits))?);
            return Err(CommandError::new(Code::ResidueDetected)
                .detail("planVersion", s.scan.plan.version().into()));
        }
        return Err(e.into());
    }
    let exported = match plan.preview(&project, &inputs(&prepared), &opts) {
        Ok(preview) => preview.commit(&mut project)?,
        Err(e) => {
            let err = s.scan.error(e);
            if state.mobile.is_some()
                && matches!(err.code, Code::Candidates | Code::ResidueDetected)
            {
                let hits = err
                    .detail
                    .as_ref()
                    .and_then(|d| d.get("hits"))
                    .unwrap_or(&Value::Null);
                if err.code == Code::Candidates || hits.is_array() {
                    s.review = Some(Review::new(&r.task_id, &s.scan, hits)?);
                }
            }
            return Err(err);
        }
    };
    let (kind, title) = if s.text {
        (
            InputKind::Text,
            format!(
                "粘贴文字（约 {} 字）",
                texts
                    .iter()
                    .map(|s| s.text().chars().count())
                    .sum::<usize>()
            ),
        )
    } else {
        (InputKind::Files, prepared.files[0].name.clone())
    };
    let mut p = Payload::new(project, &exported, kind, title, retention)?;
    let mut fallback = None;
    let mut taken = BTreeSet::new();
    let mut response = json!({});
    if state.mobile.is_some() && !opts.public.is_empty() {
        response["publicReleased"] = json!(true);
    }
    let mut root = None;
    if s.text {
        response["maskedText"] =
            json!(std::str::from_utf8(&exported.files[0].data).map_err(|_| invalid())?);
    } else {
        // 设置只初始化前端下拉框。省略 outputDir 表示本次选了原文件夹。
        let custom = r.output_dir.as_deref();
        root = output_root(
            prepared.files[0].origin.as_ref(),
            r.preserve_directory_structure,
            custom,
            "脱敏",
            r.auto_suffix_on_exists,
            documents
                .as_deref()
                .filter(|_| r.fallback_to_documents_on_readonly),
        )?;
        if let Some(path) = &root
            && custom.is_none()
            && path.parent()
                != prepared.files[0]
                    .origin
                    .as_ref()
                    .and_then(|o| o.root.parent())
        {
            fallback = root.clone()
        }
        for file in &prepared.files {
            let mut dir = destination(&root, file.origin.as_ref(), custom, &file.path)?;
            if !dir.is_absolute() {
                return Err(invalid());
            }
            if check_output(state, &dir).is_err() || !writable(&dir) {
                if root.is_some() || custom.is_some() || !r.fallback_to_documents_on_readonly {
                    return Err(CommandError::new(Code::IoFailed));
                }
                dir = documents
                    .as_ref()
                    .ok_or_else(|| CommandError::new(Code::IoFailed))?
                    .join("素稿输出");
                fs::create_dir_all(&dir)?;
                check_output(state, &dir)?;
                fallback = Some(dir.clone());
            }
            let path = target_path(
                &dir,
                &stem(&file.name),
                &format!("脱敏_{}", p.meta.short_code),
                format_name(file.format),
                r.auto_suffix_on_exists,
                &taken,
            )?;
            p.exported_paths
                .push(path.to_str().ok_or_else(invalid)?.into());
            taken.insert(path);
        }
    }
    let targets = p
        .exported_paths
        .iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    p.audit_names(&audit_names(&prepared, &targets, &root));
    let ids: Vec<_> = prepared
        .files
        .iter()
        .map(|f| (f.file_id.clone(), f.name.clone()))
        .collect();
    progress.check()?;
    progress.send("SavingVault", 1, 1, "正在保存临时对照表", false);
    if memory {
        store.insert(&p)?
    } else {
        core::save_batch(&state.data_dir()?, &mut p)?
    }
    let mut files = vec![];
    progress.send("WritingOutput", 1, 1, "正在写出脱敏文件", false);
    for ((path, out), (file_id, source_file_name)) in
        p.exported_paths.iter().zip(&exported.files).zip(ids)
    {
        let path = Path::new(path);
        write_result(&root, path, &out.data)?;
        files.push(ExportedFileDto {
            relative_path: relative_name(&root, path),
            encoding_preserved: matches!(out.format, Format::Txt | Format::Md | Format::Csv)
                .then_some(true),
            file_id,
            source_file_name,
            output_path: path.display().to_string(),
            output_file_name: file_name(path),
            format: format_name(out.format),
            pdf_export_mode: None,
            replacement_count: out.diff.iter().map(|d| d.count).sum(),
            amount_processed_count: out.amounts,
            public_anchor_masked_count: out.anchors,
            residue_scan_passed: true,
            excel_recalc_notice: out.format == Format::Xlsx,
            masked_text: None,
        });
    }
    store.scans.remove(&r.quick_session_id);
    remember_root(state, &root, &mut response);
    response["batch"] = item(&p.meta, Some(&p), memory);
    response["exportedFiles"] = json!(files);
    response["usedFallbackOutputDir"] = json!(fallback.is_some());
    if let Some(dir) = fallback {
        response["fallbackOutputDirDisplay"] = json!(dir)
    }
    response["memoryOnly"] = json!(memory);
    response["retention"] = json!(retention);
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    source: Source,
    #[serde(default = "yes")]
    include_memory_only: bool,
}
pub fn match_batches(state: &AppState, r: Match) -> CmdResult<Value> {
    let (files, text) = r.source.read()?;
    let mut store = lock(&state.quick);
    let batches = store.available(state, r.include_memory_only)?;
    matching(&mut store, &batches, &files, text, None)
}
fn matching(
    store: &mut Store,
    batches: &[Payload],
    files: &[ScanFile],
    text: bool,
    progress: Option<&mut Progress>,
) -> CmdResult<Value> {
    let queries = files
        .iter()
        .map(|f| {
            Ok((
                core::parse_code(&f.path),
                core::masked_content(Input {
                    format: f.format,
                    data: &f.data,
                    policy: &Default::default(),
                })?,
            ))
        })
        .collect::<CmdResult<Vec<_>>>()?;
    let (resolution, hits) = core::locate(&queries, text, batches);
    let candidates: Vec<_> = hits
        .iter()
        .map(|h| {
            let p = &batches[h.index];
            let label = match h.basis {
                Basis::ShortCodeAndContent => "文件名短码与内容吻合",
                Basis::ContentSimilarity => "内容相似",
                Basis::LatestTextFallback => "最近粘贴批次",
                Basis::ShortCodeOnly => "文件名短码吻合",
            };
            let band = match h.percent {
                65.. => "High",
                40.. => "Medium",
                _ => "Low",
            };
            json!({
                "batch":item(&p.meta,Some(p),store.memory.contains_key(&p.meta.batch_id)),
                "basis":h.basis,"scoreBand":band,"similarityPercent":h.percent,"basisLabel":label
            })
        })
        .collect();
    let mut out = json!({"resolution":resolution,"candidates":candidates});
    if let Some(progress) = progress {
        progress.check()?;
        if resolution == Resolution::UniqueHighConfidence {
            let payload = &batches[hits[0].index];
            let mut preview = restore(store, payload, files, text, progress)?;
            preview["matchBasisLabel"] = candidates[0]["basisLabel"].clone();
            out["restorePreview"] = preview;
        }
    }
    Ok(out)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    source: Source,
    batch_id: String,
    task_id: String,
}
pub fn preview(
    state: &AppState,
    r: Preview,
    channel: Option<&Channel<ProgressDto>>,
) -> CmdResult<Value> {
    let mut progress = Progress::new(state, &r.task_id, channel);
    let mut store = lock(&state.quick);
    let (p, _) = store.get(state, &r.batch_id)?;
    let (files, text) = r.source.read()?;
    restore(&mut store, &p, &files, text, &mut progress)
}
fn restore(
    store: &mut Store,
    p: &Payload,
    files: &[ScanFile],
    text: bool,
    progress: &mut Progress,
) -> CmdResult<Value> {
    let mut out = restore_project(
        store,
        p.project(),
        Selection::default(),
        Some(&p.meta.batch_id),
        files,
        text,
        progress,
    )?;
    out["matchedBatch"] = item(
        &p.meta,
        Some(p),
        store.memory.contains_key(&p.meta.batch_id),
    );
    Ok(out)
}

pub(crate) fn preview_pack(
    state: &AppState,
    source: Source,
    project: Project,
    batch: Option<&str>,
    task: &str,
    ch: &Channel<ProgressDto>,
) -> CmdResult<Value> {
    let mut progress = Progress::new(state, task, Some(ch));
    let selection = Selection {
        batch: batch.map(unhex).transpose()?,
        file: None,
    };
    if selection
        .batch
        .is_some_and(|id| !project.batches().iter().any(|b| b.id == id))
    {
        return Err(invalid());
    }
    let (files, text) = source.read()?;
    restore_project(
        &mut lock(&state.quick),
        project,
        selection,
        None,
        &files,
        text,
        &mut progress,
    )
}

pub(crate) fn pack_matches(source: &Source, project: &Project) -> CmdResult<bool> {
    let (files, _) = source.read()?;
    for f in files {
        match project.doc_preview_restore(
            Input {
                format: f.format,
                data: &f.data,
                policy: &Default::default(),
            },
            Selection::default(),
        ) {
            Ok(r) if !r.report.exact_items.is_empty() || !r.report.variant_items.is_empty() => {
                return Ok(true);
            }
            Err(CoreError::Selection(_)) => return Ok(true),
            _ => {}
        }
    }
    Ok(false)
}

fn restore_project(
    store: &mut Store,
    project: Project,
    selection: Selection,
    batch: Option<&str>,
    files: &[ScanFile],
    text: bool,
    progress: &mut Progress,
) -> CmdResult<Value> {
    let mut report = ReportDto::default();
    let mut suspects = Suspects::new();
    let mut outputs = vec![];
    let id = new_id("quick-restore");
    let mut out = json!({"quickRestoreSessionId":id});
    for (n, f) in files.iter().enumerate() {
        progress.send("Restoring", n, files.len(), "正在还原并核对代号", true);
        progress.check()?;
        let input = Input {
            format: f.format,
            data: &f.data,
            policy: &Default::default(),
        };
        let restored = project
            .doc_preview_restore(input, selection)
            .map_err(|e| match e {
                CoreError::Selection(ids) => CommandError::new(Code::QuickAmbiguous)
                    .detail("candidateCount", json!(ids.len())),
                other => other.into(),
            })?;
        register_suspects(&mut suspects, n, &restored.report);
        report.append(file_report(
            &restored.report,
            n,
            if text { "粘贴的文字" } else { &f.name },
        ));
        if files.len() == 1
            && matches!(f.format, Format::Txt | Format::Md)
            && let Ok(s) = document::decode_text(&restored.data)
        {
            out["restoredText"] = json!(s)
        }
        outputs.push(RestoreFile {
            path: f.path.clone(),
            data: Zeroizing::new(f.data.clone()),
            origin: f.origin.clone(),
        });
    }
    out["report"] = json!(report);
    progress.check()?;
    progress.send("Restoring", files.len(), files.len(), "还原核对完成", false);
    store.restores.clear();
    store.restores.insert(
        id,
        Restore {
            batch_id: batch.unwrap_or_default().to_owned(),
            pack: batch.is_none().then_some((project, selection)),
            files: outputs,
            suspects,
            is_text: text,
        },
    );
    Ok(out)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Save {
    #[serde(default)]
    confirmed_suspect_ids: Vec<String>,
    quick_restore_session_id: String,
    #[serde(default = "yes")]
    fallback_to_documents_on_readonly: bool,
    output_dir: Option<String>,
    #[serde(default)]
    preserve_directory_structure: bool,
    #[serde(default = "yes")]
    auto_suffix_on_exists: bool,
}
pub fn save(state: &AppState, r: Save) -> CmdResult<Value> {
    save_in(state, r, None)
}
pub fn save_in(state: &AppState, r: Save, documents: Option<PathBuf>) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let job = store
        .restores
        .get(&r.quick_restore_session_id)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    let (project, selection, short) = match &job.pack {
        Some((p, sel)) => (p.copy_for_restore(), *sel, None),
        None => {
            let (p, _) = store.get(state, &job.batch_id)?;
            (p.project(), Selection::default(), Some(p.meta.short_code))
        }
    };
    let mut taken = BTreeSet::new();
    let mut paths = vec![];
    let checks = checked(&job.suspects, &r.confirmed_suspect_ids)?;
    let mut report = ReportDto::default();
    let mut outputs = vec![];
    let mut text = None;
    let mut saved_files = vec![];
    let root = output_root(
        job.files.first().and_then(|f| f.origin.as_ref()),
        r.preserve_directory_structure,
        r.output_dir.as_deref(),
        "还原",
        r.auto_suffix_on_exists,
        documents
            .as_deref()
            .filter(|_| r.fallback_to_documents_on_readonly),
    )?;
    for (n, f) in job.files.iter().enumerate() {
        let src = &f.path;
        let bytes = &f.data;
        let name = file_name(src);
        let result = project.restore_confirmed(
            Input {
                format: Format::parse(&name)?,
                data: bytes,
                policy: &Default::default(),
            },
            selection,
            checks.get(&n).map_or(&[], Vec::as_slice),
        )?;
        report.append(file_report(
            &result.report,
            n,
            if job.is_text {
                "粘贴的文字"
            } else {
                &name
            },
        ));
        if job.is_text {
            text = Some(document::decode_text(&result.data)?);
            continue;
        }
        outputs.push(Zeroizing::new(result.data));
        let dir = destination(&root, f.origin.as_ref(), r.output_dir.as_deref(), src)?;
        check_output(state, &dir)?;
        if !dir.is_absolute() {
            return Err(invalid());
        }
        let path = target_path(
            &dir,
            &stem(&file_name(src)),
            "还原",
            &ext_of(src),
            r.auto_suffix_on_exists,
            &taken,
        )?;
        taken.insert(path.clone());
        saved_files.push(saved(
            &root,
            &path,
            &name,
            &file_report(&result.report, n, &name),
        ));
        paths.push(path);
    }
    for (data, path) in outputs.iter().zip(&paths) {
        write_result(&root, path, data)?;
        state.remember_output(path);
    }

    let first = paths.first().cloned().unwrap_or_default();
    store.restores.remove(&r.quick_restore_session_id);
    let mut out = json!({"outputPath":first,"outputFileName":file_name(&first),"matchedBatchShortCode":short,"report":report});
    remember_root(state, &root, &mut out);
    if !saved_files.is_empty() {
        out["savedFiles"] = json!(saved_files)
    }
    if let Some(t) = text {
        out["restoredText"] = json!(t)
    }
    Ok(out)
}
impl ReportDto {
    pub(super) fn append(&mut self, mut r: Self) {
        self.total_exact_count += r.total_exact_count;
        self.total_variant_count += r.total_variant_count;
        self.total_suspect_count += r.total_suspect_count;
        self.total_confirmed_suspect_count += r.total_confirmed_suspect_count;
        self.exact_items.append(&mut r.exact_items);
        self.variant_items.append(&mut r.variant_items);
        self.suspect_items.append(&mut r.suspect_items);
        self.confirmed_suspect_items
            .append(&mut r.confirmed_suspect_items);
        if let Some(v) = r.word_revisions_preserved {
            self.word_revisions_preserved =
                Some(self.word_revisions_preserved.unwrap_or_default() || v)
        }
    }
}
pub fn quick_view(state: &AppState, r: ViewRequest) -> CmdResult<Value> {
    let store = lock(&state.quick);
    let s = store
        .scans
        .get(r.quick_session_id.as_ref().ok_or(CoreError::Invalid)?)
        .ok_or_else(|| CommandError::new(Code::Expired))?;
    s.scan.view(None, r)
}

pub struct MergeSession {
    id: String,
    project_id: veildraft_core::model::Id,
    revision: u64,
    batch_id: String,
    digest: Zeroizing<[u8; 32]>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePreview {
    batch_id: String,
}
pub fn preview_merge(state: &AppState, r: MergePreview) -> CmdResult<Value> {
    let store = lock(&state.quick);
    let guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let (p, memory) = store.get(state, &r.batch_id)?;
    let target = s.vault.project();
    let plan = target.preview_merge_quick_batch(&p).map_err(|e| match e {
        CoreError::Conflict { .. } => CommandError::with(
            Code::Conflict,
            "这条极速记录已并入过该项目",
            "目标项目中已经保存了这批外发记录，无需重复并入。",
        ),
        other => other.into(),
    })?;
    let mut out = json!(plan);
    let id = new_id("merge");
    out["mergePreviewId"] = json!(id);
    out["batch"] = item(&p.meta, Some(&p), memory);
    out["targetProjectName"] = json!(target.name());
    out["targetProjectDirName"] = json!(s.dir_name);
    out["targetProjectRevision"] = json!(s.vault.revision());
    *lock(&state.merge_previews) = Some(MergeSession {
        id,
        project_id: target.id(),
        revision: s.vault.revision(),
        batch_id: r.batch_id,
        digest: Zeroizing::new(sha2_of(&p.memory()?)),
    });
    Ok(out)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Merge {
    merge_preview_id: String,
    batch_id: String,
    expected_revision: u64,
    #[serde(default)]
    conflict_resolutions: Vec<core::merge::Resolution>,
    recipient_note: Option<String>,
    #[serde(default = "yes")]
    delete_quick_batch_after_merge: bool,
}
pub fn merge(state: &AppState, r: Merge) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let mut guard = lock(&state.session);
    let s = guard
        .as_ref()
        .ok_or_else(|| CommandError::new(Code::ProjectLocked))?;
    let (p, memory) = {
        let cache = lock(&state.merge_previews);
        let j = cache
            .as_ref()
            .filter(|j| {
                j.id == r.merge_preview_id
                    && j.batch_id == r.batch_id
                    && j.project_id == s.vault.project().id()
            })
            .ok_or_else(|| CommandError::new(Code::Expired))?;
        if r.expected_revision != j.revision || j.revision != s.vault.revision() {
            return Err(CoreError::Stale.into());
        }
        let (p, m) = store.get(state, &r.batch_id)?;
        if sha2_of(&p.memory()?) != *j.digest {
            return Err(CommandError::new(Code::Expired));
        }
        (p, m)
    };
    let (counts, result) = state.mutate_locked(&mut guard, |target| {
        target.apply_merge_quick_batch(&p, &r.conflict_resolutions, r.recipient_note)
    })?;
    lock(&state.merge_previews).take();
    let mut out = json!(result);
    out["mergedBatch"] = json!(BatchSummaryDto::from(
        guard
            .as_ref()
            .ok_or(CoreError::Invalid)?
            .vault
            .project()
            .batches()
            .last()
            .ok_or(CoreError::Invalid)?
    ));
    out["mergedFromBatchId"] = json!(r.batch_id);
    out["mergedFromShortCode"] = json!(p.meta.short_code);
    out["reusedEntityCount"] = json!(counts.reused_entity_count);
    out["addedEntityCount"] = json!(counts.added_entity_count);
    out["addedAliasCount"] = json!(counts.added_alias_count);
    out["resolvedConflictCount"] = json!(counts.conflict_count);
    out["quickBatchDeleted"] = json!(false);
    if memory {
        store.converted.insert(r.batch_id.clone());
    }
    if r.delete_quick_batch_after_merge {
        match store.remove(state, &r.batch_id) {
            Ok(w) => {
                out["quickBatchDeleted"] = json!(true);
                if let Some(w) = w {
                    out["quickDeleteWarning"] = json!(w)
                }
            }
            Err(e) => out["quickDeleteWarning"] = json!(e),
        }
    }
    Ok(out)
}
