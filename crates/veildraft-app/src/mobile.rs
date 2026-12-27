//! Synchronous mobile commands. Poll and cancel never wait for the worker lock.
use crate::{
    Channel,
    doc::{self, quick},
    error::{Code, CommandError},
    settings,
    state::{AppState, Boot, ProgressDto, StorageMode, lock, valid_dir_name},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use veildraft_core::remember::with_credentials;
use veildraft_core::{document, folder};
use zeroize::Zeroizing;
mod cleanup;
mod device;
mod packs;

fn flag(v: &Value, name: &str, default: bool) -> Result<bool> {
    v.get(name)
        .map_or(Ok(default), |b| b.as_bool().ok_or_else(invalid))
}
impl From<veildraft_core::Error> for Failure {
    fn from(e: veildraft_core::Error) -> Self {
        Self::Shared(e.into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    v: u32,
    id: Value,
    cmd: Command,
    #[serde(default)]
    params: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    MobileInit,
    MobileUpdateRuntimeState,
    MobileReleaseModel,
    MobileCleanupTemp,
    MobilePreviewOutput,
    QuickClearAllBatches,
    RulesQuickUpsert,
    RulesGetGlobal,
    PackInspectReadonly,
    PackListReadonly,
    PackImportReadonly,
    PackDeleteReadonly,
    TaskPollProgress,
    QuickInspectInput,
    QuickGetContextSamples,
    QuickGetExportReview,
    MaskPlanUpdate,
    QuickExportMasked,
    QuickPreviewRestore,
    QuickSaveRestored,
    QuickMatchBatches,
    TextFormatForAi,
    AppGetNerStatus,
    QuickListBatches,
    QuickDeleteBatch,
    QuickExportKeyFile,
    QuickImportKeyFile,
    AppGetSettings,
    AppUpdateSettings,
    AppReadNotices,
}

enum Failure {
    Shared(CommandError),
    Mobile(&'static str, &'static str),
}
impl From<CommandError> for Failure {
    fn from(e: CommandError) -> Self {
        Self::Shared(e)
    }
}
impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Shared(e.into())
    }
}
impl Failure {
    fn dto(self) -> Value {
        match self {
            Self::Shared(mut e) => {
                // Keep machine routing fields. Desktop diagnostics can contain
                // snippets, full terms or paths and must not escape via errors.
                if let Some(detail) = &mut e.detail {
                    detail.retain(|key, _| {
                        matches!(
                            key.as_str(),
                            "reason"
                                | "action"
                                | "planVersion"
                                | "rescanRequired"
                                | "candidateCount"
                                | "state"
                        )
                    });
                }
                json!(e)
            }
            Self::Mobile(code, message) => {
                json!({"code":code,"title":message,"message":message,"retryable":false})
            }
        }
    }
}
type Result<T> = std::result::Result<T, Failure>;
fn invalid() -> Failure {
    CommandError::new(Code::InvalidInput).into()
}
fn protocol() -> Failure {
    Failure::Mobile("ERR_PROTOCOL_ERROR", "请求格式或版本不受支持")
}
fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| invalid())
}

struct Session {
    app: AppState,
    cache: PathBuf,
    platform: String,
    progress: Arc<Mutex<Option<ProgressDto>>>,
    device: Arc<device::Device>,
    pending: Mutex<Option<(String, veildraft_core::vault::InspectedPack)>>,
}
#[derive(Default)]
pub struct Bus {
    serial: Mutex<()>,
    session: OnceLock<Session>,
}
impl Bus {
    pub const fn new() -> Self {
        Self {
            serial: Mutex::new(()),
            session: OnceLock::new(),
        }
    }
    pub fn call(&self, bytes: &[u8]) -> Value {
        let mut id = json!("");
        let result = (|| {
            let mut value: Value = serde_json::from_slice(bytes).map_err(|_| protocol())?;
            let secret = if value["params"].get("deviceMasterKeyHex").is_some() {
                match value["params"]["deviceMasterKeyHex"].take() {
                    Value::String(s) => Some(Zeroizing::new(s)),
                    _ => return Err(invalid()),
                }
            } else {
                None
            };
            if value["id"].is_string() || value["id"].is_u64() {
                id = value["id"].clone();
            }
            if value["params"]["targetKind"] == "ReadonlyPack"
                && !matches!(
                    value["cmd"].as_str(),
                    Some("quick_preview_restore" | "quick_save_restored" | "quick_match_batches")
                )
            {
                return Err(packs::readonly());
            }
            let r: Request = serde_json::from_value(value).map_err(|_| protocol())?;
            if r.v != 1 || (!r.id.is_u64() && r.id.as_str().is_none_or(str::is_empty)) {
                return Err(protocol());
            }
            let v = Value::Object(r.params);
            if matches!(r.cmd, Command::TaskPollProgress) {
                return self.session()?.poll(&v);
            }
            let _guard = lock(&self.serial);
            if matches!(r.cmd, Command::MobileInit) {
                let key = secret
                    .map(|s| {
                        if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(invalid());
                        }
                        Ok(Zeroizing::new(crate::dto::unhex::<32>(&s)?))
                    })
                    .transpose()?;
                return self.init(v, key);
            }
            let s = self.session()?;
            #[cfg(target_os = "ios")]
            let _guard = if matches!(
                r.cmd,
                Command::PackInspectReadonly
                    | Command::QuickImportKeyFile
                    | Command::QuickExportKeyFile
            ) {
                // Drop the model before scrypt. The next scan reloads it on demand.
                s.release();
                let guard = lock(&settings::LARGE_ALLOCATION);
                let start = std::time::Instant::now();
                if !settings::wait_for_headroom(
                    285_000_000,
                    physical_memory::resident_bytes,
                    || start.elapsed() < std::time::Duration::from_secs(2),
                ) {
                    return Err(Failure::Mobile(
                        "ERR_MOBILE_MEMORY_EXCEEDED",
                        "手机当前可用内存不足",
                    ));
                }
                Some(guard)
            } else {
                None
            };
            with_credentials(s.device.clone(), || s.dispatch(r.cmd, v))
        })();
        match result {
            Ok(data) => {
                let mut response = json!({"v":1,"id":id,"ok":true});
                response["data"] = data;
                response
            }
            Err(e) => json!({"v":1,"id":id,"ok":false,"error":e.dto()}),
        }
    }
    fn session(&self) -> Result<&Session> {
        self.session.get().ok_or(Failure::Mobile(
            "ERR_MOBILE_NOT_INITIALIZED",
            "请先初始化本机工作区",
        ))
    }
    pub fn cancel(&self, id: &str) -> bool {
        self.session
            .get()
            .is_some_and(|s| doc::task_cancel(&s.app, id)["cancelled"] == true)
    }
    fn init(&self, v: Value, key: Option<device::Key>) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Init {
            platform: String,
            data_dir: PathBuf,
            cache_dir: PathBuf,
            ner_asset_dir: Option<PathBuf>,
            available_memory_mb: Option<u64>,
        }
        let init: Init = parse(v)?;
        if !matches!(init.platform.as_str(), "ios" | "android") {
            return Err(invalid());
        }
        let data = folder::directory(&init.data_dir)?;
        let cache = folder::directory(&init.cache_dir)?;
        if data.starts_with(&cache) || cache.starts_with(&data) {
            return Err(invalid());
        }
        let mut cleaned = json!(0);
        let mut purged = 0;
        if let Some(s) = self.session.get() {
            if s.app.data_dir()? != data
                || s.cache != cache
                || s.platform != init.platform
                || s.device.key != key
            {
                return Err(invalid());
            }
        } else {
            for sub in ["inbox", "outbox"] {
                folder::subdir(&cache, Path::new(sub))?;
            }
            let device = Arc::new(device::Device {
                root: data.clone(),
                key,
            });
            let mut app = AppState::new(Boot {
                self_check: veildraft_core::self_check(),
                mode: StorageMode::Standard,
                data: Ok(data),
            });
            app.data_dir()?;
            let memory = init
                .available_memory_mb
                .or_else(|| physical_memory::available_bytes().map(|n| n >> 20));
            let model = init
                .ner_asset_dir
                .map(|dir| folder::directory(&dir))
                .transpose()?;
            folder::subdir(&app.data_dir()?, Path::new("files"))?;
            settings::init_mobile(&mut app, model, memory, cache.join("outbox"))?;
            let session = Session {
                app,
                cache,
                device,
                platform: init.platform,
                progress: Default::default(),
                pending: Default::default(),
            };
            with_credentials(session.device.clone(), || -> Result<()> {
                let m = session.mobile();
                if session.device.key.is_some() {
                    let path = session.device.root.join("mobile-settings.json");
                    let mut prefs = lock(&m.settings);
                    if veildraft_core::storage::check_optional_file(&path)? {
                        let mut saved: settings::Settings =
                            serde_json::from_slice(&veildraft_core::storage::read_file(&path)?)
                                .map_err(|_| invalid())?;
                        if !settings::status(&session.app)["availableModes"]
                            .as_array()
                            .is_some_and(|a| a.contains(&json!(saved.recognition_mode)))
                        {
                            saved.recognition_mode = prefs.recognition_mode;
                        }
                        saved.person_hints =
                            saved.recognition_mode != settings::RecognitionMode::RuleOnly;
                        *prefs = saved;
                    }
                    prefs.memory_only_mode = false;
                    drop(prefs);
                    crate::project::read_global_rules(&session.app)?;
                    purged = lock(&session.app.quick).purge(&session.app)?;
                }
                cleaned = session.cleanup(&json!({}))?["removedFiles"].take();
                Ok(())
            })?;
            self.session.set(session).map_err(|_| invalid())?;
        }
        let s = self.session()?;
        Ok(
            json!({"initialized":true,"selfCheckPassed":true,"brandName":"素稿 · VeilDraft",
            "appIdentifier":format!("org.veildraft.{}",s.platform),"offlineOnly":true,
            "nerEngine":settings::status(&s.app),"quickSettings":s.app.checked_prefs()?.quick_settings,
            "globalRulesEncrypted":s.device.root.join("global-rules.age").is_file(),"readonlyPackCount":s.ids()?.len(),"purgedExpiredCount":purged,"cleanedTempFiles":cleaned}),
        )
    }
}

impl Session {
    fn mobile(&self) -> &settings::Mobile {
        self.app
            .mobile
            .as_ref()
            .expect("initialized mobile session")
    }
    fn release(&self) -> bool {
        let mut slot = lock(&self.app.ner_status);
        let released = matches!(*slot, settings::Ner::Ready(..) | settings::Ner::Loading(..));
        *slot = settings::Ner::Disabled;
        released
    }
    fn runtime(&self, v: &Value) -> Result<Value> {
        let mb: Option<u64> = parse(v["availableMemoryMb"].clone())?;
        let heat = v
            .get("thermalState")
            .map_or(Some("Nominal"), Value::as_str)
            .ok_or_else(invalid)?;
        if !matches!(heat, "Nominal" | "Fair" | "Serious" | "Critical") {
            return Err(invalid());
        }
        let low = mb.is_some_and(|n| n < 550) || heat == "Critical";
        let one = flag(v, "lowPowerMode", false)? || heat != "Nominal";
        let mut rt = lock(&self.mobile().runtime);
        let unload = low || rt.single_thread != one;
        rt.low = low;
        rt.single_thread = one;
        drop(rt);
        let released = unload && self.release();
        Ok(
            json!({"recommendedThreads":if one{1}else{2},"modelAllowedByMemory":!low,"unloadedModel":released,"nerEngine":settings::status(&self.app)}),
        )
    }
    fn check_file(&self, path: &Path) -> Result<()> {
        let data_files = self.app.data_dir()?.join("files");
        if !(path.parent() == Some(&data_files)
            || path.starts_with(self.cache.join("inbox"))
            || path.starts_with(self.cache.join("outbox")))
            || folder::checked(path).map_err(|_| invalid())? != path
            || !path.is_file()
        {
            return Err(invalid());
        }
        Ok(())
    }
    fn poll(&self, v: &Value) -> Result<Value> {
        let id = task_id(v)?;
        let active = lock(&self.app.tasks).contains_key(id);
        let last = lock(&self.progress);
        let snapshot = last.as_ref().filter(|p| p.task_id == id);
        Ok(json!({"found":active||snapshot.is_some(),"done":!active,"progress":snapshot}))
    }
    fn output(&self, id: &str) -> Result<Value> {
        let id = if valid_dir_name(id) && id.len() <= 240 {
            id
        } else {
            "output"
        };
        Ok(json!(folder::subdir(
            &self.cache,
            &Path::new("outbox").join(id)
        )?))
    }
    fn preview_output(&self, v: &Value) -> Result<Value> {
        let path = Path::new(v["path"].as_str().ok_or_else(invalid)?);
        self.check_file(path)?;
        if !path.starts_with(self.cache.join("outbox")) || path.metadata()?.len() > folder::MAX_FILE
        {
            return Err(invalid());
        }
        let format = veildraft_core::quick::quick_format(path.to_str().ok_or_else(invalid)?)?;
        let bytes = Zeroizing::new(veildraft_core::storage::read_file(path)?);
        let text = Zeroizing::new(document::preview_text(document::Input {
            format,
            data: &bytes,
            policy: &document::Policy::default(),
        })?);
        // Bound each bridge response and keep UTF-8 and short replacement tags intact.
        let offset = parse::<usize>(v["offset"].clone())?;
        let rest = text.get(offset..).ok_or_else(invalid)?;
        let mut end = rest.floor_char_boundary(16384.min(rest.len()));
        if end < rest.len() {
            let tail = &rest[rest.ceil_char_boundary(end - 128)..end];
            if let Some((_, suffix)) = tail.rsplit_once('[')
                && !suffix.contains(']')
            {
                end -= suffix.len() + 1;
            }
        }
        Ok(json!({"text":&rest[..end], "next":if end < rest.len(){Some(offset+end)}else{None}}))
    }
    fn dispatch(&self, cmd: Command, mut v: Value) -> Result<Value> {
        use Command::*;
        let s = &self.app;
        if matches!(cmd, QuickInspectInput | MaskPlanUpdate) {
            lock(&s.quick).forget_review();
        }
        if matches!(
            cmd,
            QuickInspectInput | QuickPreviewRestore | QuickMatchBatches
        ) {
            validate_source(self, &v["source"])?;
        }
        let progress = self.progress.clone();
        let ch: Channel<ProgressDto> = Arc::new(move |dto| *lock(&progress) = Some(dto));
        if matches!(
            cmd,
            QuickInspectInput | QuickPreviewRestore | QuickExportMasked | PackInspectReadonly
        ) {
            task_id(&v)?;
            lock(&self.progress).take();
        }
        match cmd {
            MobileInit | TaskPollProgress => Err(protocol()),
            MobileUpdateRuntimeState => self.runtime(&v),
            MobileReleaseModel => {
                if !matches!(
                    v["reason"].as_str(),
                    Some("Background" | "IdleTimeout" | "MemoryWarning")
                ) {
                    return Err(invalid());
                }
                Ok(json!({"released":self.release(),"nerEngine":settings::status(s)}))
            }
            MobileCleanupTemp => self.cleanup(&v),
            MobilePreviewOutput => self.preview_output(&v),
            QuickClearAllBatches => self.clear(v),
            RulesGetGlobal => Ok(json!(crate::project::read_global_rules(s)?)),
            RulesQuickUpsert => Ok(settings::upsert(s, parse(v)?)?),
            PackInspectReadonly => self.inspect_pack(v, &ch),
            PackListReadonly => self.list_packs(),
            PackImportReadonly => self.import_pack(&v),
            PackDeleteReadonly => self.delete_pack(v["projectId"].as_str().ok_or_else(invalid)?),
            AppReadNotices => Ok(
                json!({"licenseName":"Apache-2.0","noticesText":include_str!("../../../THIRD_PARTY_NOTICES")}),
            ),
            AppGetNerStatus => Ok(settings::status(s)),
            QuickInspectInput => {
                let source = v["source"].clone();
                let allow_large = flag(&v, "allowLargeTextModel", false)?;
                let skip = !allow_large
                    && source["text"]
                        .as_str()
                        .is_some_and(|t| t.chars().count() > 20000);
                lock(&self.mobile().runtime).allow_large = allow_large;
                lock(&self.mobile().runtime).skip_text = skip;
                let mut out = quick::inspect(s, parse(v)?, Some(&ch))?;
                if out["modelSkippedDueToLength"] == true {
                    out["nerEngine"]["activeMode"] = json!("ruleOnly");
                    out["nerEngine"]["state"] = json!("RuleOnlyDegraded");
                    out["nerEngine"]["engineLabel"] = json!("纯规则");
                }
                let low = lock(&self.mobile().runtime).low;
                out["lowMemoryDegraded"] =
                    json!(low || matches!(*lock(&s.ner_status), settings::Ner::Deferred(_)));
                if let Some(m) = out.get_mut("restore") {
                    adapt_matches(m);
                    self.add_packs(m, source)?;
                }
                Ok(out)
            }
            QuickGetExportReview => Ok(quick::review(s, parse(v)?)?),
            QuickGetContextSamples => {
                if v["limit"].is_null() {
                    v["limit"] = json!(3);
                }
                Ok(quick::context(s, parse(v)?)?)
            }
            MaskPlanUpdate => Ok(doc::mask_plan_update(s, parse(v)?)?),
            QuickExportMasked => {
                if let Some(path) = v["outputDir"].as_str() {
                    let dir = folder::directory(Path::new(path)).map_err(|_| invalid())?;
                    if !dir.starts_with(self.cache.join("outbox")) {
                        return Err(invalid());
                    }
                } else {
                    v["outputDir"] = self.output(task_id(&v)?)?;
                }
                let notice = flag(&v, "prependAiNotice", true)?;
                let mut out = quick::export(s, parse(v)?, None, Some(&ch))?;
                if let Some(text) = out["maskedText"].as_str() {
                    out["maskedTextForAi"] = json!(document::for_ai(text, notice));
                }
                Ok(out)
            }
            QuickPreviewRestore => {
                if v["targetKind"] == "ReadonlyPack" {
                    return self.preview_pack(&v, &ch);
                }
                if v["targetKind"] != "QuickBatch" {
                    return Err(invalid());
                }
                v["batchId"] = v["targetId"].take();
                let mut out = quick::preview(s, parse(v)?, Some(&ch))?;
                adapt_preview(&mut out);
                Ok(out)
            }
            QuickSaveRestored => {
                if !v["outputDir"].is_null() {
                    return Err(invalid());
                }
                v["outputDir"] =
                    self.output(v["quickRestoreSessionId"].as_str().ok_or_else(invalid)?)?;
                let mut out = quick::save(s, parse(v)?)?;
                out["matchedShortCode"] = out["matchedBatchShortCode"].take();
                Ok(out)
            }
            QuickMatchBatches => {
                let include = flag(&v, "includeReadonlyPacks", true)?;
                let source = v["source"].clone();
                let mut out = quick::match_batches(s, parse(v)?)?;
                adapt_matches(&mut out);
                if include {
                    self.add_packs(&mut out, source)?
                }
                Ok(out)
            }
            TextFormatForAi => {
                let text = v["text"].as_str().ok_or_else(invalid)?;
                let notice = v["prependAiNotice"].as_bool().ok_or_else(invalid)?;
                Ok(json!({"formattedText":document::for_ai(text,notice),"aiNoticeIncluded":notice}))
            }
            QuickListBatches => Ok(quick::list(s)?),
            QuickDeleteBatch => {
                let id = v["batchId"].as_str().ok_or_else(invalid)?;
                if self.device.key.is_none() && !lock(&s.quick).memory.contains_key(id) {
                    return Err(CommandError::new(Code::QuickMissing).into());
                }
                Ok(quick::delete(s, id)?)
            }
            QuickExportKeyFile => {
                if !v["outputDir"].is_null() {
                    return Err(invalid());
                }
                v["outputDir"] = self.output("keys")?;
                Ok(quick::export_key(s, parse(v)?)?)
            }
            QuickImportKeyFile => {
                let persist = flag(
                    &v,
                    "persistToDisk",
                    self.device.key.is_some()
                        && s.checked_prefs()?.quick_settings.retention
                            != veildraft_core::quick::Retention::OnExit,
                )?;
                if persist && self.device.key.is_none() {
                    return Err(invalid());
                }
                self.check_file(Path::new(v["path"].as_str().ok_or_else(invalid)?))?;
                Ok(quick::import_with_policy(s, parse(v)?, persist)?)
            }
            AppGetSettings => {
                let mut out = settings::get(s)?;
                out["nerEngine"] = settings::status(s);
                out["readonlyPackCount"] = json!(self.ids()?.len());
                Ok(out)
            }
            AppUpdateSettings => {
                if v.as_object().ok_or_else(invalid)?.keys().any(|key| {
                    !matches!(
                        key.as_str(),
                        "recognitionMode"
                            | "maskRegionsByDefault"
                            | "ratioMode"
                            | "quantityMode"
                            | "retention"
                            | "scaleWarningAcknowledged"
                    )
                }) {
                    return Err(invalid());
                }
                if let Some(mode) = v.get("recognitionMode")
                    && !settings::status(s)["availableModes"]
                        .as_array()
                        .is_some_and(|m| m.contains(mode))
                {
                    return Err(Failure::Mobile(
                        "ERR_MOBILE_MODE_UNSUPPORTED",
                        "本机暂不支持此识别模式",
                    ));
                }
                let mut out = settings::update(s, parse(v)?)?;
                out["nerEngine"] = settings::status(s);
                Ok(out)
            }
        }
    }
}

fn adapt_target(target: &mut Value) {
    target["targetKind"] = json!("QuickBatch");
    target["targetId"] = target["batch"]["batchId"].clone();
    for field in ["shortCode", "displayTitle", "createdAt"] {
        target[field] = target["batch"][field].clone();
    }
}
fn adapt_preview(preview: &mut Value) {
    let mut target = json!({"batch":preview["matchedBatch"].take()});
    adapt_target(&mut target);
    preview["matchedTarget"] = target;
}
fn adapt_matches(out: &mut Value) {
    if let Some(items) = out["candidates"].as_array_mut() {
        items.iter_mut().for_each(adapt_target);
    }
    if let Some(preview) = out.get_mut("restorePreview") {
        adapt_preview(preview);
    }
}
fn task_id(v: &Value) -> Result<&str> {
    v["taskId"]
        .as_str()
        .filter(|id| !id.trim().is_empty() && id.len() <= 256 && !id.contains('\0'))
        .ok_or_else(invalid)
}
fn validate_source(session: &Session, source: &Value) -> Result<()> {
    match source["kind"].as_str() {
        Some("Text") => return Ok(()),
        Some("Files") if source["folderRoot"].is_null() => {}
        _ => return Err(invalid()),
    }
    let paths = source["paths"].as_array().ok_or_else(invalid)?;
    if paths.len() != 1 {
        return Err(Failure::Mobile(
            "ERR_MOBILE_FILE_COUNT_LIMIT",
            "每次请选择一份文件",
        ));
    }
    let path = Path::new(paths[0].as_str().ok_or_else(invalid)?);
    session.check_file(path)?;
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => Err(Failure::Mobile(
            "ERR_MOBILE_PDF_UNSUPPORTED",
            "手机暂不支持 PDF",
        )),
        "png" | "jpg" | "jpeg" | "heic" | "webp" | "bmp" | "tif" | "tiff" => Err(Failure::Mobile(
            "ERR_MOBILE_OCR_UNSUPPORTED",
            "手机暂不支持图片识别",
        )),
        "docx" | "xlsx" | "pptx" | "csv" | "txt" | "md" => Ok(()),
        _ => Err(CommandError::new(Code::UnsupportedFormat).into()),
    }
}

#[cfg(test)]
mod tests;
