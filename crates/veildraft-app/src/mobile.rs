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
use veildraft_core::{document, folder};
use zeroize::Zeroize;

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
    TaskPollProgress,
    QuickInspectInput,
    QuickGetContextSamples,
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
    low_memory: bool,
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
            if let Some(Value::String(key)) = value.pointer_mut("/params/deviceMasterKeyHex") {
                key.zeroize();
            }
            if value["id"].is_string() || value["id"].is_u64() {
                id = value["id"].clone();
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
                return self.init(v);
            }
            self.session()?.dispatch(r.cmd, v)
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
    fn init(&self, v: Value) -> Result<Value> {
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
        if let Some(s) = self.session.get() {
            if s.app.data_dir()? != data || s.cache != cache || s.platform != init.platform {
                return Err(invalid());
            }
        } else {
            for sub in ["inbox", "outbox"] {
                folder::subdir(&cache, Path::new(sub))?;
            }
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
            self.session
                .set(Session {
                    app,
                    cache,
                    platform: init.platform,
                    progress: Default::default(),
                    low_memory: memory.is_some_and(|mb| mb < 550),
                })
                .map_err(|_| invalid())?;
        }
        let s = self.session()?;
        Ok(
            json!({"initialized":true,"selfCheckPassed":true,"brandName":"素稿 · VeilDraft",
            "appIdentifier":format!("org.veildraft.{}",s.platform),"offlineOnly":true,
            "nerEngine":settings::status(&s.app),"quickSettings":s.app.checked_prefs()?.quick_settings,
            "globalRulesEncrypted":false,"readonlyPackCount":0,"purgedExpiredCount":0,"cleanedTempFiles":0}),
        )
    }
}

impl Session {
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
    fn dispatch(&self, cmd: Command, mut v: Value) -> Result<Value> {
        use Command::*;
        let s = &self.app;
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
            QuickInspectInput | QuickPreviewRestore | QuickExportMasked
        ) {
            task_id(&v)?;
            lock(&self.progress).take();
        }
        match cmd {
            MobileInit | TaskPollProgress => Err(protocol()),
            AppReadNotices => Ok(
                json!({"licenseName":"Apache-2.0","noticesText":include_str!("../../../THIRD_PARTY_NOTICES")}),
            ),
            AppGetNerStatus => Ok(settings::status(s)),
            QuickInspectInput => {
                let count = v["source"]["text"]
                    .as_str()
                    .map_or(0, |t| t.chars().count());
                let mut out = quick::inspect(s, parse(v)?, Some(&ch))?;
                out["lowMemoryDegraded"] = json!(self.low_memory);
                out["modelSkippedDueToLength"] = json!(false);
                out["textCharCount"] = json!(count);
                out["exceedsMobileModelLengthLimit"] = json!(count > 20000);
                if let Some(m) = out.get_mut("restore") {
                    adapt_matches(m);
                }
                Ok(out)
            }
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
                let mut out = quick::export(s, parse(v)?, None, Some(&ch))?;
                if let Some(text) = out["maskedText"].as_str() {
                    out["maskedTextForAi"] = json!(document::for_ai(text, true));
                }
                Ok(out)
            }
            QuickPreviewRestore => {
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
                let mut out = quick::match_batches(s, parse(v)?)?;
                adapt_matches(&mut out);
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
                if !lock(&s.quick).memory.contains_key(id) {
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
                if v["persistToDisk"] == true {
                    return Err(invalid());
                }
                self.check_file(Path::new(v["path"].as_str().ok_or_else(invalid)?))?;
                Ok(quick::import_key(s, parse(v)?)?)
            }
            AppGetSettings => {
                let mut out = settings::get(s)?;
                out["nerEngine"] = settings::status(s);
                out["readonlyPackCount"] = json!(0);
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
