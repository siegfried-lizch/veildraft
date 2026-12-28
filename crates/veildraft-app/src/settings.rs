//! 组 I。偏好只保存非敏感设置。
use crate::{
    error::{CmdResult, Code, CommandError},
    project,
    state::{AppState, lock},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use veildraft_core::document::NumericMode;
use veildraft_core::quick::{self, Retention};

#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    #[default]
    SourceDir,
    CustomDir,
}
use std::{path::PathBuf, sync::LazyLock};
use veildraft_ner::Variant;
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RecognitionMode {
    RuleOnly,
    LocalLite,
    LocalLarge,
}
use RecognitionMode::*;

#[derive(Default)]
pub(crate) struct Runtime {
    pub low: bool,
    pub allow_large: bool,
    pub skip_text: bool,
    pub single_thread: bool,
}
pub(crate) struct Mobile {
    pub runtime: std::sync::Mutex<Runtime>,
    pub outbox: PathBuf,
    pub settings: std::sync::Mutex<Settings>,
    inventory: Inventory,
}
struct Inventory {
    dir: PathBuf,
    memory: Option<u64>,
    modes: Vec<RecognitionMode>,
}
impl Inventory {
    fn probe(dir: PathBuf, memory: Option<u64>) -> Self {
        let mut modes = vec![RuleOnly];
        modes.extend(veildraft_ner::available(&dir).into_iter().map(|v| match v {
            Variant::Lite => LocalLite,
            Variant::Large => LocalLarge,
        }));
        Self { dir, memory, modes }
    }
    fn recommended(&self) -> RecognitionMode {
        if self.memory.is_some_and(|n| n >= 12) {
            LocalLarge
        } else {
            LocalLite
        }
    }
    fn resolve(&self, requested: RecognitionMode) -> RecognitionMode {
        if self.modes.contains(&requested) {
            requested
        } else if self.modes.contains(&LocalLite) {
            LocalLite
        } else if self.recommended() == LocalLarge && self.modes.contains(&LocalLarge) {
            LocalLarge
        } else {
            RuleOnly
        }
    }
}
pub(crate) fn init_mobile(
    state: &mut AppState,
    dir: Option<PathBuf>,
    available: Option<u64>,
    outbox: PathBuf,
) -> CmdResult<()> {
    let mut inv = Inventory {
        dir: PathBuf::new(),
        memory: None,
        modes: vec![RuleOnly],
    };
    if let Some(dir) = dir {
        inv.dir = if dir.ends_with("base-int8") {
            dir.parent()
                .ok_or_else(|| CommandError::new(Code::InvalidInput))?
                .to_owned()
        } else {
            dir
        };
        if veildraft_ner::available(&inv.dir).contains(&Variant::Lite) {
            inv.modes.push(LocalLite);
        }
    }

    let mut settings = Settings {
        memory_only_mode: true,
        ..Default::default()
    };
    settings.set_mode(inv.resolve(LocalLite));
    state.mobile = Some(Mobile {
        runtime: std::sync::Mutex::new(Runtime {
            low: available.is_some_and(|n| n < 550),
            ..Default::default()
        }),
        outbox,
        settings: std::sync::Mutex::new(settings),
        inventory: inv,
    });
    Ok(())
}
fn inventory(state: &AppState) -> &Inventory {
    match &state.mobile {
        Some(m) => &m.inventory,
        None => &INVENTORY,
    }
}

static INVENTORY: LazyLock<Inventory> = LazyLock::new(|| {
    let dir = std::env::current_exe().ok().and_then(|exe| {
        let dir = exe.parent()?;
        Some(
            if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
                dir.parent()?.join("Resources/ner")
            } else {
                dir.join("ner")
            },
        )
    });
    dir.map_or_else(
        || Inventory {
            dir: PathBuf::new(),
            memory: physical_memory::gib(),
            modes: vec![RuleOnly],
        },
        |dir| Inventory::probe(dir, physical_memory::gib()),
    )
});

impl Settings {
    fn set_mode(&mut self, mode: RecognitionMode) {
        self.recognition_mode = mode;
        self.person_hints = mode != RuleOnly;
    }
}
pub fn read_settings<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Settings, D::Error> {
    let value = Value::deserialize(d)?;
    let explicit = value.get("recognitionMode").is_some();
    let mut settings: Settings = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
    settings.set_mode(if !explicit && !settings.person_hints {
        RuleOnly
    } else {
        settings.recognition_mode
    });
    Ok(settings)
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            scale_warning_acknowledged: false,
            ratio_mode: NumericMode::Pass,
            quantity_mode: NumericMode::Pass,
            recognition_mode: INVENTORY.resolve(INVENTORY.recommended()),
            person_hints: INVENTORY.resolve(INVENTORY.recommended()) != RuleOnly,
            mask_regions_by_default: false,
            retention: Default::default(),
            memory_only_mode: false,
            default_output_mode: Default::default(),
            custom_output_dir: None,
        }
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub scale_warning_acknowledged: bool,
    pub ratio_mode: NumericMode,
    pub quantity_mode: NumericMode,
    pub recognition_mode: RecognitionMode,
    pub person_hints: bool,
    pub mask_regions_by_default: bool,
    pub retention: Retention,
    pub memory_only_mode: bool,
    pub default_output_mode: OutputMode,
    pub custom_output_dir: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

use std::{
    sync::Arc,
    time::{Duration, Instant},
};
pub type LocalModel = Arc<dyn veildraft_core::ner::EntityModel + Send + Sync>;
#[derive(Default)]
pub enum Ner {
    Loading(RecognitionMode, Arc<Instant>),
    Ready(RecognitionMode, LocalModel),
    #[default]
    Disabled,
    Failed(RecognitionMode),
    Deferred(RecognitionMode),
}

// iOS may retain freed pages for seconds. Serialize model loading with
// password operations, including when a background load was just cancelled.
#[cfg(target_os = "ios")]
pub(crate) static LARGE_ALLOCATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(any(target_os = "ios", test))]
pub(crate) fn wait_for_headroom(
    reserve: u64,
    mut resident: impl FnMut() -> Option<u64>,
    mut retry: impl FnMut() -> bool,
) -> bool {
    const BUDGET: u64 = 550_000_000;
    while resident().is_none_or(|rss| rss.saturating_add(reserve) > BUDGET) {
        if !retry() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    true
}

const TIMEOUT: Duration = Duration::from_secs(8);

pub fn configure(state: &AppState, mode: RecognitionMode) {
    if state.mobile.as_ref().is_some_and(|m| lock(&m.runtime).low) {
        *lock(&state.ner_status) = Ner::Disabled;
        return;
    }
    start(state, mode, inventory(state));
}
fn start(state: &AppState, mode: RecognitionMode, inventory: &Inventory) {
    let slot = state.ner_status.clone();
    let variant = match inventory.resolve(mode) {
        RuleOnly => {
            *lock(&slot) = if mode == RuleOnly {
                Ner::Disabled
            } else {
                Ner::Failed(mode)
            };
            return;
        }
        LocalLite => Variant::Lite,
        LocalLarge => Variant::Large,
    };
    let ticket = Arc::new(Instant::now());
    *lock(&slot) = Ner::Loading(mode, ticket.clone());
    let dir = inventory.dir.clone();
    let limit = state
        .mobile
        .as_ref()
        .map(|m| if lock(&m.runtime).single_thread { 1 } else { 2 });
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let current = || {
                ticket.elapsed() < TIMEOUT
                    && matches!(&*lock(&slot),Ner::Loading(_,t) if Arc::ptr_eq(t,&ticket))
            };
            #[cfg(target_os = "ios")]
            let _guard = lock(&LARGE_ALLOCATION);
            #[cfg(target_os = "ios")]
            if !wait_for_headroom(355_000_000, physical_memory::resident_bytes, || {
                current() && ticket.elapsed() < Duration::from_secs(2)
            }) {
                // Pressure is transient. Do not cache it as a broken model.
                let mut status = lock(&slot);
                if matches!(&*status,Ner::Loading(_,t) if Arc::ptr_eq(t,&ticket)) {
                    *status = Ner::Deferred(mode);
                }
                return Err(veildraft_core::Error::Invalid);
            }
            match limit {
                Some(limit) => {
                    veildraft_ner::LocalModel::load_limited(&dir, variant, limit, &current)
                }
                None => veildraft_ner::LocalModel::load_until(&dir, variant, &current),
            }
        });
        let mut status = lock(&slot);
        if matches!(&*status,Ner::Loading(_,t) if Arc::ptr_eq(t,&ticket)) {
            *status = match result {
                Ok(Ok(model)) if ticket.elapsed() < TIMEOUT => Ner::Ready(mode, Arc::new(model)),
                _ => Ner::Failed(mode),
            }
        }
    });
}

pub fn loading(state: &AppState) -> bool {
    let mut engine = lock(&state.ner_status);
    if let Ner::Loading(mode, start) = &*engine {
        if start.elapsed() < TIMEOUT {
            return true;
        }
        *engine = Ner::Failed(*mode);
    }
    false
}
pub const SUPPORTED_BADGES: &[&str] = &[
    "SuspectedPerson",
    "SuspectedOrg",
    "SuspectedAlias",
    "SuspectedAddress",
    "SuspectedSecurityName",
    "SuspectedPublic",
];
pub fn status(state: &AppState) -> Value {
    loading(state);
    describe(&lock(&state.ner_status), inventory(state))
}
fn describe(engine: &Ner, inventory: &Inventory) -> Value {
    let requested = match engine {
        Ner::Ready(m, _) | Ner::Loading(m, _) | Ner::Failed(m) | Ner::Deferred(m) => *m,
        Ner::Disabled => RuleOnly,
    };
    let target = inventory.resolve(requested);
    let name = if target == LocalLarge {
        "精细识别模型"
    } else {
        "均衡识别模型"
    };
    let (state, active, label) = match engine {
        Ner::Loading(..) => ("Loading", RuleOnly, format!("正在加载{name}")),
        Ner::Ready(..) => ("Ready", target, format!("规则 + {name}")),
        _ => ("RuleOnlyDegraded", RuleOnly, "纯规则".into()),
    };
    let mut dto = json!({"state":state,"activeMode":active,"requestedMode":requested,
        "availableModes":inventory.modes,"recommendedMode":inventory.recommended(),
        "systemMemoryGb":inventory.memory,"supportedBadges":SUPPORTED_BADGES,"engineLabel":label});
    if matches!(engine, Ner::Deferred(_)) {
        dto["degradedReason"] = json!("本机内存紧张，本次使用纯规则，下次扫描会重新检查。");
    } else if matches!(engine, Ner::Failed(_)) {
        dto["degradedReason"] =
            json!("所选本地模型缺失、校验失败、加载超时或运行异常，已自动回退到纯规则。");
    } else if target != requested {
        dto["degradedReason"] = json!(format!("所选本地模型缺失或校验失败，已自动回退到{name}。"));
    }
    dto
}
pub fn bootstrap(state: &AppState) -> Value {
    let prefs = state.prefs();
    let data = state.data_dir().ok();
    json!({
        "brandName":"素稿 · VeilDraft","appIdentifier":"org.veildraft.desktop",
        "nerEngine":status(state),"quickSettings":prefs.quick_settings,
        "windowBounds":prefs.window_bounds,
        "globalRulesEncrypted":data.is_some_and(|d|d.join("global-rules.age").is_file())
    })
}
pub fn get(state: &AppState) -> CmdResult<Value> {
    let store = lock(&state.quick);
    Ok(
        json!({"settings":state.checked_prefs()?.quick_settings,"memoryBatchCount":store.memory.len(),"diskBatchCount":quick::list(&state.data_dir()?)?.len()}),
    )
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    scale_warning_acknowledged: Option<bool>,
    ratio_mode: Option<NumericMode>,
    quantity_mode: Option<NumericMode>,
    recognition_mode: Option<RecognitionMode>,
    person_hints: Option<bool>,
    mask_regions_by_default: Option<bool>,
    retention: Option<Retention>,
    memory_only_mode: Option<bool>,
    default_output_mode: Option<OutputMode>,
    #[serde(default, deserialize_with = "nullable_path")]
    custom_output_dir: Option<Option<String>>,
    window_bounds: Option<Bounds>,
}
fn nullable_path<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}
pub fn update(state: &AppState, r: Patch) -> CmdResult<Value> {
    let mut store = lock(&state.quick);
    let mut overlay = lock(&state.rules);
    let mut settings = state.checked_prefs()?.quick_settings;
    if let Some(v) = r.mask_regions_by_default {
        settings.mask_regions_by_default = v;
    }
    if let Some(v) = r.scale_warning_acknowledged {
        settings.scale_warning_acknowledged = v;
    }
    if let Some(v) = r.ratio_mode {
        settings.ratio_mode = v;
    }
    if let Some(v) = r.quantity_mode {
        settings.quantity_mode = v;
    }
    if let Some(mode) = r.recognition_mode {
        settings.set_mode(mode)
    } else if let Some(v) = r.person_hints {
        settings.set_mode(if !v {
            RuleOnly
        } else if settings.recognition_mode != RuleOnly {
            settings.recognition_mode
        } else {
            INVENTORY.recommended()
        });
    }
    if let Some(v) = r.retention {
        settings.retention = v
    }
    if let Some(v) = r.memory_only_mode {
        settings.memory_only_mode = v
    }
    if let Some(v) = r.default_output_mode {
        settings.default_output_mode = v
    }
    if let Some(v) = r.custom_output_dir {
        settings.custom_output_dir = v
    }
    if settings.default_output_mode == OutputMode::CustomDir
        && !settings
            .custom_output_dir
            .as_ref()
            .is_some_and(|d| Path::new(d).is_absolute() && Path::new(d).is_dir())
    {
        return Err(CommandError::new(Code::InvalidInput));
    }
    state.update_prefs(|p| {
        p.quick_settings = settings.clone();
        if r.window_bounds.is_some() {
            p.window_bounds = r.window_bounds
        }
    })?;
    if (r.person_hints.is_some() || r.recognition_mode.is_some())
        && !matches!(&*lock(&state.ner_status), Ner::Ready(mode,_) | Ner::Loading(mode,_) if *mode==settings.recognition_mode)
    {
        configure(state, settings.recognition_mode);
    }
    if !settings.memory_only_mode {
        overlay.take();
    }
    let n = store.purge(state)?;
    Ok(json!({"settings":settings,"expiredPurgedCount":n}))
}
#[derive(Deserialize)]
pub enum RuleAction {
    Allow,
    Block,
    Remove,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upsert {
    term: String,
    action: RuleAction,
    #[serde(default)]
    apply_to_active_project: bool,
}
pub fn upsert(state: &AppState, r: Upsert) -> CmdResult<Value> {
    let mut overlay = lock(&state.rules);
    let mut rules = project::read_locked(state, &overlay)?;
    let term = r.term.trim();
    if term.is_empty() {
        return Err(CommandError::new(Code::InvalidInput));
    }
    rules.allow.retain(|t| t != term);
    rules.block.retain(|t| t != term);
    match r.action {
        RuleAction::Allow => rules.allow.push(term.into()),
        RuleAction::Block => rules.block.push(term.into()),
        RuleAction::Remove => {}
    }
    let result = project::save_locked(
        state,
        project::RulesSaveRequest {
            rules,
            apply_to_active_project: r.apply_to_active_project,
            project_only: false,
        },
        &mut overlay,
    )?;
    let mut out = json!(result);
    out["persisted"] = json!(!state.checked_prefs()?.quick_settings.memory_only_mode);
    out["encryptedAtRest"] = out["persisted"].clone();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Boot, Prefs, StorageMode};
    use std::fs;
    fn state(root: &Path) -> AppState {
        AppState::new(Boot {
            self_check: true,
            mode: StorageMode::Standard,
            data: Ok(root.into()),
        })
    }
    #[test]
    fn memory_budget_accounts_for_delayed_reclamation() {
        let mut readings = [301_000_000, 195_000_000].into_iter();
        assert!(wait_for_headroom(
            355_000_000,
            || Some(readings.next().unwrap()),
            || true
        ));
        assert!(!wait_for_headroom(
            355_000_000,
            || Some(195_000_001),
            || false
        ));
        assert!(!wait_for_headroom(285_000_000, || None, || false));
        assert!(wait_for_headroom(
            285_000_000,
            || Some(265_000_000),
            || false
        ));
    }

    #[test]
    fn memory_boundary_and_migration() {
        let mut inv = Inventory {
            dir: PathBuf::new(),
            memory: Some(12),
            modes: vec![RuleOnly, LocalLite, LocalLarge],
        };
        assert_eq!(describe(&Ner::Disabled, &inv)["engineLabel"], "纯规则");
        for (mode, label) in [
            (LocalLite, "正在加载均衡识别模型"),
            (LocalLarge, "正在加载精细识别模型"),
        ] {
            assert_eq!(
                describe(&Ner::Loading(mode, Arc::new(Instant::now())), &inv)["engineLabel"],
                label
            );
        }
        assert_eq!(inv.resolve(inv.recommended()), LocalLarge);
        inv.memory = Some(11);
        assert_eq!(inv.resolve(inv.recommended()), LocalLite);
        inv.modes.remove(1);
        assert_eq!(inv.resolve(inv.recommended()), RuleOnly);
        assert_eq!(inv.resolve(LocalLarge), LocalLarge);
        let prefs = |v| {
            serde_json::from_value::<Prefs>(json!({"quickSettings":v}))
                .unwrap()
                .quick_settings
        };
        assert_eq!(
            prefs(json!({"personHints":false})).recognition_mode,
            RuleOnly
        );
        assert!(prefs(json!({"personHints":false,"recognitionMode":"localLite"})).person_hints);
        assert!(!prefs(json!({"personHints":true,"recognitionMode":"ruleOnly"})).person_hints);
        let dir = tempfile::tempdir().unwrap();
        let state = state(dir.path());
        let set =
            |v| update(&state, serde_json::from_value(v).unwrap()).unwrap()["settings"].clone();
        assert_eq!(
            set(json!({"recognitionMode":"localLarge","personHints":false}))["personHints"],
            true
        );
        assert_eq!(
            set(json!({"personHints":true}))["recognitionMode"],
            "localLarge"
        );
        assert_eq!(
            set(json!({"personHints":false}))["recognitionMode"],
            "ruleOnly"
        );
        assert_eq!(
            set(json!({"personHints":true}))["recognitionMode"],
            json!(INVENTORY.recommended())
        );
        assert_eq!(
            state.prefs().quick_settings.recognition_mode,
            INVENTORY.recommended()
        );
    }
    #[test]
    #[ignore = "依赖已校验的 VEILDRAFT_TEST_NER 双包目录"]
    fn real_switch_and_degrade() {
        let source = PathBuf::from(std::env::var_os("VEILDRAFT_TEST_NER").unwrap());
        let root = tempfile::tempdir().unwrap();
        let state = state(root.path());
        let dir = root.path().join("ner");
        fs::create_dir(&dir).unwrap();
        let probe = || Inventory::probe(dir.clone(), Some(16));
        assert_eq!(probe().modes, [RuleOnly]);
        for name in ["libonnxruntime.1.23.2.dylib", "onnxruntime.dll"] {
            if source.join(name).exists() {
                fs::copy(source.join(name), dir.join(name)).unwrap();
            }
        }
        let install = |model: &str| {
            fs::create_dir(dir.join(model)).unwrap();
            for file in ["manifest.json", "tokenizer.json", "int8.onnx"] {
                fs::copy(source.join(model).join(file), dir.join(model).join(file)).unwrap();
            }
        };
        install("base-int8");
        let lite = probe();
        assert_eq!(lite.modes, [RuleOnly, LocalLite]);
        let wait = |inv: &Inventory| {
            let now = Instant::now();
            while loading(&state) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let dto = describe(&lock(&state.ner_status), inv);
            println!("{} {:?} {dto}", dto["state"], now.elapsed());
            dto
        };
        start(&state, LocalLarge, &lite);
        let dto = wait(&lite);
        assert_eq!(dto["activeMode"], "localLite");
        assert_eq!(dto["engineLabel"], "规则 + 均衡识别模型");
        assert_eq!(dto["requestedMode"], "localLarge");
        assert!(dto["degradedReason"].is_string());
        let model = || match &*lock(&state.ner_status) {
            Ner::Ready(_, m) => m.clone(),
            _ => panic!("必须实际加载"),
        };
        let scan = model();
        let prior = Arc::downgrade(&scan);
        install("large-int8");
        let both = probe();
        assert_eq!(both.modes, [RuleOnly, LocalLite, LocalLarge]);
        start(&state, LocalLarge, &both);
        std::thread::sleep(Duration::from_millis(100));
        assert!(loading(&state));
        assert!(veildraft_ner::LocalModel::load(&dir, Variant::Large).is_err());
        drop(scan);
        assert_eq!(wait(&both)["activeMode"], "localLarge");
        assert_eq!(
            describe(&lock(&state.ner_status), &both)["engineLabel"],
            "规则 + 精细识别模型"
        );
        assert!(prior.upgrade().is_none());
        let large = Arc::downgrade(&model());
        start(&state, LocalLite, &both);
        assert!(large.upgrade().is_none());
        assert_eq!(wait(&both)["activeMode"], "localLite");
        let small = Arc::downgrade(&model());
        start(&state, RuleOnly, &both);
        assert!(small.upgrade().is_none());
        start(&state, LocalLarge, &both);
        start(&state, RuleOnly, &both);
        fs::write(dir.join("base-int8/manifest.json"), b"bad").unwrap();
        let only_large = probe();
        assert_eq!(only_large.modes, [RuleOnly, LocalLarge]);
        assert_eq!(wait(&both)["activeMode"], "ruleOnly");
        start(&state, LocalLite, &only_large);
        assert_eq!(wait(&only_large)["activeMode"], "localLarge");
        fs::rename(dir.join("large-int8"), root.path().join("hidden")).unwrap();
        let missing = probe();
        start(&state, LocalLarge, &missing);
        assert_eq!(wait(&missing)["state"], "RuleOnlyDegraded");
        assert_eq!(missing.modes, [RuleOnly]);
    }
}
