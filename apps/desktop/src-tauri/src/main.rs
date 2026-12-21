#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod clipboard;
use veildraft_app::{doc, dto, error, project, settings, state};
#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod workflow_tests;
use doc::quick;

use serde_json::{Value, json};
use std::{env, path::PathBuf, process::Command};
use tauri::{
    AppHandle, DragDropEvent, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, ipc::Channel, webview::NewWindowResponse,
};
use veildraft_core::storage;

use error::{CmdResult, Code, CommandError};
use state::{AppState, Boot, DropEventDto, ProgressDto, StorageMode, lock};

fn sink<T: serde::Serialize + Send + Sync + 'static>(
    channel: Channel<T>,
) -> veildraft_app::Channel<T> {
    std::sync::Arc::new(move |event| {
        let _ = channel.send(event);
    })
}

#[tauri::command(async)]
fn app_scan_folder(
    state: State<'_, AppState>,
    request: doc::FolderRequest,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    doc::scan_folder(&state, request, Some(&sink(on_progress)))
}
#[tauri::command(async)]
fn vault_export_pack(
    state: State<'_, AppState>,
    request: project::ExportPack,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    project::export_pack(&state, request, Some(&sink(on_progress)))
}
#[tauri::command(async)]
fn vault_inspect_pack(
    state: State<'_, AppState>,
    request: project::InspectPack,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    project::inspect_pack(&state, request, Some(&sink(on_progress)))
}
#[tauri::command(async)]
fn vault_import_pack(state: State<'_, AppState>, request: project::ImportPack) -> CmdResult<Value> {
    project::import_pack(&state, request)
}
#[tauri::command(async)]
fn doc_export_audit_report(
    state: State<'_, AppState>,
    mut request: doc::Audit,
    webview: tauri::Webview,
    on_progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> CmdResult<Value> {
    request.on_progress = on_progress.map(|id| sink(id.channel_on(webview)));
    doc::audit(&state, request, false)
}
#[tauri::command(async)]
fn quick_export_audit_report(
    state: State<'_, AppState>,
    mut request: doc::Audit,
    webview: tauri::Webview,
    on_progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> CmdResult<Value> {
    request.on_progress = on_progress.map(|id| sink(id.channel_on(webview)));
    doc::audit(&state, request, true)
}
fn local_page(url: &Url) -> bool {
    let origin = if cfg!(windows) {
        "http://tauri.localhost/"
    } else {
        "tauri://localhost/"
    };
    url.as_str() == origin || url.as_str() == format!("{origin}index.html")
}

// ---------- 组 A：应用环境 ----------

#[tauri::command(async)]
fn app_get_bootstrap(
    app: AppHandle,
    state: State<'_, AppState>,
    retry: Option<bool>,
) -> project::BootstrapDto {
    project::app_get_bootstrap(&state, retry.unwrap_or(false).then(|| boot(&app)))
}

#[tauri::command]
fn app_read_notices() -> project::NoticesDto {
    project::app_read_notices()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenRequest {
    target: String,
    path: Option<String>,
}

/// 只允许打开数据目录、当前项目目录或本次会话产出的文件，拒绝任意系统路径。
#[tauri::command(async)]
fn app_open_in_file_manager(state: State<'_, AppState>, request: OpenRequest) -> CmdResult<Value> {
    let (path, reveal) = match (request.target.as_str(), request.path) {
        ("DataDir", _) => (state.data_dir()?, false),
        ("ActiveProjectDir", _) => (
            lock(&state.session)
                .as_ref()
                .map(|s| s.path.clone())
                .ok_or_else(|| CommandError::new(Code::ProjectLocked))?,
            false,
        ),
        ("Path", Some(p)) => {
            let p = PathBuf::from(p);
            let data = state.data_dir()?;
            let known = lock(&state.outputs).contains(&p);
            if !known
                && !p.canonicalize()?.starts_with(data.canonicalize()?)
                && !quick::allowed(&state, &p)
            {
                return Err(CommandError::new(Code::InvalidInput));
            }
            (p, true)
        }
        _ => return Err(CommandError::new(Code::InvalidInput)),
    };
    let status = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/open");
        if reveal {
            c.arg("-R");
        }
        c.arg(&path).status()
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        if reveal {
            c.arg(format!("/select,{}", path.display()));
        } else {
            c.arg(&path);
        }
        c.status()
    } else {
        let dir = if reveal {
            path.parent().map(PathBuf::from).unwrap_or(path)
        } else {
            path
        };
        Command::new("xdg-open").arg(dir).status()
    };
    status.map_err(|_| CommandError::new(Code::IoFailed))?;
    Ok(json!({ "opened": true }))
}

#[derive(serde::Deserialize, Clone, Copy)]
enum PickPurpose {
    GlossaryImport,
    QuickMask,
    QuickKeyFile,
    ProjectPackImport,
    Mask,
    Restore,
}

/// 系统文件选择框只回传用户选中的路径。
#[tauri::command]
async fn app_pick_files(window: WebviewWindow, purpose: PickPurpose) -> CmdResult<Vec<String>> {
    let exts: &[&str] = match purpose {
        PickPurpose::GlossaryImport => &["txt", "csv"],
        PickPurpose::Mask => &["docx", "xlsx", "pptx", "csv", "txt", "md", "pdf"],
        PickPurpose::ProjectPackImport => &["veildraft-pack"],
        PickPurpose::QuickKeyFile => &["vdkey"],
        PickPurpose::QuickMask | PickPurpose::Restore => {
            &["docx", "xlsx", "pptx", "csv", "txt", "md"]
        }
    };
    let files = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter("支持的文件", exts)
        .pick_files()
        .await
        .unwrap_or_default();
    Ok(files
        .iter()
        .map(|f| f.path().display().to_string())
        .collect())
}

#[tauri::command]
async fn app_pick_folder(window: WebviewWindow) -> CmdResult<Option<String>> {
    Ok(rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .pick_folder()
        .await
        .map(|f| f.path().display().to_string()))
}

/// 拖入文件只在用户松手时把路径交给界面。
#[tauri::command]
fn app_watch_file_drops(state: State<'_, AppState>, on_drop: Channel<DropEventDto>) {
    *lock(&state.drops) = Some(sink(on_drop));
}

fn forward_file_drop(state: &AppState, e: &DragDropEvent) {
    let Some(channel) = lock(&state.drops).clone() else {
        return;
    };
    let payload = match e {
        DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => DropEventDto {
            kind: "Over",
            paths: vec![],
        },
        DragDropEvent::Leave => DropEventDto {
            kind: "Leave",
            paths: vec![],
        },
        DragDropEvent::Drop { paths, .. } => DropEventDto {
            kind: "Drop",
            paths: paths.iter().map(|p| p.display().to_string()).collect(),
        },
        _ => return,
    };
    channel(payload);
}

/// 公用电脑内存模式下关闭被拦截时，经此通道把原因交给界面弹出关闭提醒。
#[tauri::command]
fn app_watch_close_blocked(state: State<'_, AppState>, on_blocked: Channel<CommandError>) {
    *lock(&state.close_blocked) = Some(sink(on_blocked));
}

#[tauri::command]
fn app_quit(app: AppHandle) {
    if allow_close(&app) {
        app.exit(0);
    }
}
fn allow_close(app: &AppHandle) -> bool {
    if let Err(e) = quick::close(&app.state::<AppState>()) {
        if let Some(channel) = lock(&app.state::<AppState>().close_blocked).as_ref() {
            channel(e);
        }
        return false;
    }
    true
}

// ---------- 组 B：项目与映射本 ----------

#[tauri::command(async)]
fn vault_list_projects(state: State<'_, AppState>) -> CmdResult<Value> {
    Ok(json!({ "projects": project::vault_list_projects(&state)? }))
}

#[tauri::command(async)]
fn vault_create(
    state: State<'_, AppState>,
    request: project::VaultCreateRequest,
) -> CmdResult<project::VaultCreateResponse> {
    project::vault_create(&state, request)
}

#[tauri::command(async)]
fn vault_unlock(
    state: State<'_, AppState>,
    request: project::VaultUnlockRequest,
) -> CmdResult<project::VaultUnlockResponse> {
    project::vault_unlock(&state, request)
}

#[tauri::command(async)]
fn vault_lock(state: State<'_, AppState>) -> Value {
    project::vault_lock(&state);
    json!({ "locked": true })
}

#[tauri::command(async)]
fn vault_get_snapshot(state: State<'_, AppState>) -> CmdResult<dto::ProjectSnapshotDto> {
    project::vault_get_snapshot(&state)
}

#[tauri::command(async)]
fn vault_forget_remembered(state: State<'_, AppState>, dir_name: String) -> CmdResult<Value> {
    project::vault_forget_remembered(&state, &dir_name)?;
    Ok(json!({ "forgotten": true }))
}

#[tauri::command(async)]
fn vault_list_history(
    state: State<'_, AppState>,
    dir_name: Option<String>,
) -> CmdResult<project::VaultHistoryResponse> {
    project::vault_list_history(&state, dir_name)
}

#[tauri::command(async)]
fn vault_acknowledge_scale_warning(state: State<'_, AppState>) -> CmdResult<Value> {
    project::vault_acknowledge_scale_warning(&state)?;
    Ok(json!({ "acknowledged": true }))
}

// ---------- 组 C：实体与全局规则 ----------

#[tauri::command(async)]
fn entity_add(
    state: State<'_, AppState>,
    request: project::EntityAddRequest,
) -> CmdResult<project::EntityAddResponse> {
    project::entity_add(&state, request)
}

#[tauri::command(async)]
fn entity_add_aliases(
    state: State<'_, AppState>,
    request: project::EntityAddAliasesRequest,
) -> CmdResult<dto::MutationResult> {
    project::entity_add_aliases(&state, request)
}

#[tauri::command(async)]
fn entity_confirm_alias(
    state: State<'_, AppState>,
    request: project::EntityConfirmRequest,
) -> CmdResult<dto::MutationResult> {
    project::entity_confirm_alias(&state, request)
}

#[tauri::command(async)]
fn entity_retire(state: State<'_, AppState>, entity_id: String) -> CmdResult<dto::MutationResult> {
    project::entity_retire(&state, &entity_id)
}

#[tauri::command(async)]
fn entity_merge(
    state: State<'_, AppState>,
    request: project::EntityMergeRequest,
) -> CmdResult<dto::MutationResult> {
    project::entity_merge(&state, request)
}

#[tauri::command(async)]
fn mask_plan_update(
    state: State<'_, AppState>,
    request: doc::PlanRequest,
) -> CmdResult<serde_json::Value> {
    doc::mask_plan_update(&state, request)
}
#[tauri::command(async)]
fn entity_register_detected(
    state: State<'_, AppState>,
    request: project::RegisterDetectedRequest,
) -> CmdResult<project::RegisterDetectedResponse> {
    project::entity_register_detected(&state, request)
}

#[tauri::command(async)]
fn rules_get_global(state: State<'_, AppState>) -> CmdResult<dto::GlobalRulesDto> {
    project::read_global_rules(&state)
}

#[tauri::command(async)]
fn rules_save_and_apply(
    state: State<'_, AppState>,
    request: project::RulesSaveRequest,
) -> CmdResult<project::RulesSaveResponse> {
    project::rules_save_and_apply(&state, request)
}

// ---------- 组 D/E：文档 ----------

#[tauri::command(async)]
fn doc_inspect_files(
    state: State<'_, AppState>,
    request: doc::DocInspectRequest,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<doc::DocInspectResponse> {
    doc::doc_inspect_files(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_preview_mask(
    state: State<'_, AppState>,
    request: doc::DocPreviewMaskRequest,
) -> CmdResult<doc::DocPreviewMaskResponse> {
    doc::doc_preview_mask(&state, request)
}

#[tauri::command(async)]
fn doc_export_masked(
    state: State<'_, AppState>,
    request: doc::DocExportMaskedRequest,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<doc::DocExportMaskedResponse> {
    doc::doc_export_masked(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_scan_residue(
    state: State<'_, AppState>,
    request: doc::DocScanResidueRequest,
) -> CmdResult<Value> {
    doc::doc_scan_residue(&state, request)
}

#[tauri::command(async)]
fn doc_preview_restore(
    state: State<'_, AppState>,
    request: doc::DocPreviewRestoreRequest,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<doc::DocPreviewRestoreResponse> {
    doc::doc_preview_restore(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_save_restored(
    state: State<'_, AppState>,
    request: doc::DocSaveRestoredRequest,
) -> CmdResult<doc::DocSaveRestoredResponse> {
    doc::doc_save_restored(&state, request)
}

// ---------- 组 F/G：内联文本、剪贴板、任务 ----------

#[tauri::command(async)]
fn text_mask_inline(
    state: State<'_, AppState>,
    request: doc::TextMaskInlineRequest,
) -> CmdResult<doc::TextMaskInlineResponse> {
    doc::text_mask_inline(&state, request)
}

#[tauri::command(async)]
fn text_restore_inline(
    state: State<'_, AppState>,
    request: doc::TextRestoreInlineRequest,
) -> CmdResult<doc::TextRestoreInlineResponse> {
    doc::text_restore_inline(&state, request)
}

#[tauri::command(async)]
fn clipboard_read_text() -> CmdResult<Value> {
    clipboard::clipboard_read_text()
}

#[tauri::command(async)]
fn clipboard_write_text(request: clipboard::ClipboardWriteRequest) -> CmdResult<Value> {
    clipboard::clipboard_write_text(request)
}

#[tauri::command]
fn task_cancel(state: State<'_, AppState>, task_id: String) -> Value {
    doc::task_cancel(&state, &task_id)
}

// ---------- 组 H / I：极速批次与设置 ----------
#[tauri::command(async)]
fn quick_inspect_input(
    state: State<'_, AppState>,
    request: quick::Inspect,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    quick::inspect(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_get_context_samples(
    state: State<'_, AppState>,
    request: doc::ProjectContext,
) -> CmdResult<Value> {
    doc::project_context(&state, request)
}

#[tauri::command(async)]
fn quick_get_context_samples(
    state: State<'_, AppState>,
    request: quick::Context,
) -> CmdResult<Value> {
    quick::context(&state, request)
}

#[tauri::command(async)]
fn quick_export_masked(
    state: State<'_, AppState>,
    request: quick::Export,
    app: AppHandle,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    quick::export(
        &state,
        request,
        app.path().document_dir().ok(),
        Some(&sink(on_progress)),
    )
}

#[tauri::command(async)]
fn quick_match_batches(state: State<'_, AppState>, request: quick::Match) -> CmdResult<Value> {
    quick::match_batches(&state, request)
}

#[tauri::command(async)]
fn quick_preview_restore(
    state: State<'_, AppState>,
    request: quick::Preview,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    quick::preview(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn quick_save_restored(
    app: AppHandle,
    state: State<'_, AppState>,
    request: quick::Save,
) -> CmdResult<Value> {
    quick::save_in(&state, request, app.path().document_dir().ok())
}

#[tauri::command(async)]
fn quick_list_batches(state: State<'_, AppState>) -> CmdResult<Value> {
    quick::list(&state)
}

#[tauri::command(async)]
fn quick_delete_batch(state: State<'_, AppState>, batch_id: String) -> CmdResult<Value> {
    quick::delete(&state, &batch_id)
}

#[tauri::command(async)]
fn quick_clear_all_batches(
    state: State<'_, AppState>,
    request: Option<quick::Clear>,
) -> CmdResult<Value> {
    quick::clear(&state, request.unwrap_or_default())
}

#[tauri::command(async)]
fn quick_export_key_file(
    state: State<'_, AppState>,
    request: quick::KeyExport,
) -> CmdResult<Value> {
    quick::export_key(&state, request)
}

#[tauri::command(async)]
fn quick_import_key_file(
    state: State<'_, AppState>,
    request: quick::KeyImport,
) -> CmdResult<Value> {
    quick::import_key(&state, request)
}

#[tauri::command(async)]
fn quick_convert_to_project(
    state: State<'_, AppState>,
    request: quick::Convert,
) -> CmdResult<Value> {
    quick::convert(&state, request)
}

#[tauri::command(async)]
fn app_get_settings(state: State<'_, AppState>) -> CmdResult<Value> {
    settings::get(&state)
}

#[tauri::command(async)]
fn app_update_settings(state: State<'_, AppState>, request: settings::Patch) -> CmdResult<Value> {
    settings::update(&state, request)
}

// 保留 入口，两个命令名共用同一份设置。
#[tauri::command(async)]
fn get_app_settings(state: State<'_, AppState>) -> CmdResult<Value> {
    settings::get(&state)
}
#[tauri::command(async)]
fn update_app_settings(state: State<'_, AppState>, request: settings::Patch) -> CmdResult<Value> {
    settings::update(&state, request)
}

#[tauri::command(async)]
fn app_get_ner_status(state: State<'_, AppState>) -> Value {
    settings::status(&state)
}

#[tauri::command(async)]
fn rules_quick_upsert(state: State<'_, AppState>, request: settings::Upsert) -> CmdResult<Value> {
    settings::upsert(&state, request)
}

/// 只从程序自带位置加载 PDF 运行库，绝不按文档目录或 PATH 搜索。
fn bind_pdfium(app: &AppHandle) {
    let Ok(dir) = app.path().resource_dir() else {
        return;
    };
    if let Some(lib) = packaged_library(&dir) {
        let _ = veildraft_core::document::bind_pdfium(&lib);
    }
}

fn packaged_library(dir: &std::path::Path) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let (name, expected) = match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => (
            "pdfium.dll",
            "42d87f68957d745ce9377dfb1d8d63691e19082a7ec29ff421d22779d3142b29",
        ),
        ("macos", "aarch64") => (
            "libpdfium.dylib",
            option_env!("VEILDRAFT_MAC_PDFIUM_HASH")
                .unwrap_or("5574cd4164a1317bc6b2f3168a4f433ca84561aa1b33f570422ce20f199d3765"),
        ),
        _ => return None,
    };
    let path = dir.join(name);
    let meta = path.symlink_metadata().ok()?;
    if !path.is_absolute() || !meta.is_file() || meta.len() > 16 << 20 {
        return None;
    }
    let digest = Sha256::digest(std::fs::read(&path).ok()?);
    (dto::hex(&digest) == expected).then_some(path)
}

fn boot(app: &AppHandle) -> Boot {
    let self_check = veildraft_core::self_check();
    let located = env::current_exe().and_then(|exe| {
        let dir = storage::launch_dir(&exe)?.to_path_buf();
        storage::portable_data(&dir)
    });
    let (mode, data) = match located {
        Ok(Some(path)) => (StorageMode::Portable, Ok(path)),
        Ok(None) => (
            StorageMode::Standard,
            app.path()
                .app_local_data_dir()
                .map_err(|_| CommandError::new(Code::IoFailed))
                .and_then(|d| {
                    std::fs::create_dir_all(&d).map_err(CommandError::from)?;
                    Ok(d)
                }),
        ),
        Err(_) => (
            StorageMode::Portable,
            Err(CommandError::with(
                Code::PortableDirBroken,
                "便携模式目录异常，已停止启动",
                "检测到程序同级存在便携标记文件，但便携标记或同级 data 文件夹被占用、损坏或不是普通文件夹。为防数据误存到电脑其他位置，软件不会自动切换目录。请检查程序文件夹后重试。",
            )),
        ),
    };
    Boot {
        self_check,
        mode,
        data,
    }
}

// WKWebView 不使用 data_directory，Tauri 却会先尝试在该路径建目录。
// 界面无需持久化网页数据，偏好、映射本和批次仍由 Rust 使用原来的数据目录。
fn webview_directory(
    data: Option<&std::path::Path>,
    wkwebview: bool,
) -> std::io::Result<Option<PathBuf>> {
    if wkwebview {
        return Ok(None);
    }
    // Windows 省略路径会令 Tauri 自动改用系统应用目录，禁止便携模式静默回退。
    let root = data.ok_or_else(|| std::io::Error::other("数据目录不可用"))?;
    storage::check_directory(root)?;
    let path = root.join("webview");
    if let Err(e) = std::fs::create_dir(&path)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e);
    }
    storage::check_directory(&path)?;
    // 已存在的只读目录也无法承载 WebView2。匿名临时文件关闭即释放。
    tempfile::tempfile_in(&path)?;
    Ok(Some(path))
}

fn startup_failed(app: &AppHandle, description: &str) {
    // Tauri 对 setup 返回的错误会直接 panic。此时尚无可显示错误的业务窗口。
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("素稿 · 无法启动主窗口")
        .set_description(description)
        .show();
    // 启动未成功，退出钩子不得清理历史批次，也不能因数据目录不可写阻止退出。
    lock(&app.state::<AppState>().boot).data = Err(CommandError::new(Code::IoFailed));
    app.exit(1);
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            bind_pdfium(&handle);
            let boot = boot(&handle);
            let data = boot.data.as_ref().ok().cloned();
            let state = AppState::new(boot);
            settings::configure(&state, state.prefs().quick_settings.recognition_mode);
            let bounds = state.prefs().window_bounds;
            app.manage(state);
            let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("素稿 · VeilDraft")
                .inner_size(1100., 720.)
                .min_inner_size(880., 600.)
                // 原生桌面：关闭网页缩放快捷键与 WebView2 的刷新、查找、打印等浏览器快捷键。
                .zoom_hotkeys_enabled(false)
                .browser_accelerator_keys(false)
                .on_navigation(local_page)
                .on_new_window(|_, _| NewWindowResponse::Deny);
            if let Some(b) = bounds {
                builder = builder
                    .inner_size(b.width.max(880) as f64, b.height.max(600) as f64)
                    .position(b.x as f64, b.y as f64)
                    .maximized(b.maximized);
            }
            builder = match webview_directory(data.as_deref(), cfg!(target_os = "macos")) {
                Ok(Some(path)) => builder.data_directory(path),
                Ok(None) => builder.incognito(true),
                Err(_) => {
                    startup_failed(&handle, "无法创建或访问界面数据目录。请检查数据目录下的 webview 是否为可写的普通文件夹。便携版请将完整程序包解压到可写目录后重试。");
                    return Ok(());
                }
            };
            if builder.build().and_then(|window| window.set_zoom(1.0)).is_err() {
                startup_failed(&handle, "无法初始化应用窗口。请检查程序包是否完整、系统网页运行库是否可用，以及数据目录是否可写。");
                return Ok(());
            }
            let background = handle.clone();
            std::thread::spawn(move || {
                let state = background.state::<AppState>();
                if let Ok(project) = veildraft_core::model::Project::new("预热".into()) {
                    project.detect("王总");
                }
                let _ = lock(&state.quick).purge(&state);
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && !allow_close(window.app_handle())
            {
                api.prevent_close();
            }
            let WindowEvent::DragDrop(e) = event else {
                return;
            };
            forward_file_drop(&window.state::<AppState>(), e);
        })
        .invoke_handler({
            // 保留首版命令表独立可审计，增量命令由同一入口按命令名分派。
            let base: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                app_get_bootstrap,
                app_read_notices,
                app_open_in_file_manager,
                app_pick_files,
                app_pick_folder,
                app_watch_file_drops,
                app_watch_close_blocked,
                app_quit,
                vault_list_projects,
                vault_create,
                vault_unlock,
                vault_lock,
                vault_get_snapshot,
                vault_forget_remembered,
                vault_list_history,
                vault_acknowledge_scale_warning,
                entity_add,
                entity_add_aliases,
                entity_confirm_alias,
                entity_retire,
                entity_merge,
                mask_plan_update,
                entity_register_detected,
                rules_get_global,
                rules_save_and_apply,
                doc_inspect_files,
                doc_preview_mask,
                doc_export_masked,
                doc_scan_residue,
                doc_preview_restore,
                doc_save_restored,
                text_mask_inline,
                text_restore_inline,
                clipboard_read_text,
                clipboard_write_text,
                quick_inspect_input,
                doc_get_context_samples,
                quick_get_context_samples,
                quick_export_masked,
                quick_match_batches,
                quick_preview_restore,
                quick_save_restored,
                quick_list_batches,
                quick_delete_batch,
                quick_clear_all_batches,
                quick_export_key_file,
                quick_import_key_file,
                quick_convert_to_project,
                app_get_settings,
                app_update_settings,
                app_get_ner_status,
                rules_quick_upsert,
                task_cancel,
            ];
            let workflow: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                get_app_settings,
                update_app_settings,
                doc_inspect_text,
                doc_export_masked_text,
                doc_get_scan_document,
                quick_get_scan_document,
                doc_commit_restored_text,
                entity_preview_bulk_import,
                entity_commit_bulk_import,
                quick_preview_merge_to_project,
                quick_merge_to_project,
            ];
            let extended: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
                app_scan_folder,
                vault_export_pack,
                vault_inspect_pack,
                vault_import_pack,
                doc_export_audit_report,
                quick_export_audit_report
            ];
            move |invoke: tauri::ipc::Invoke<tauri::Wry>| match invoke.message.command() {
                "get_app_settings"
                | "update_app_settings"
                | "doc_inspect_text"
                | "doc_export_masked_text"
                | "doc_get_scan_document"
                | "quick_get_scan_document"
                | "doc_commit_restored_text"
                | "entity_preview_bulk_import"
                | "entity_commit_bulk_import"
                | "quick_preview_merge_to_project"
                | "quick_merge_to_project" => workflow(invoke),
                "app_scan_folder"
                | "vault_export_pack"
                | "vault_inspect_pack"
                | "vault_import_pack"
                | "doc_export_audit_report"
                | "quick_export_audit_report" => extended(invoke),
                _ => base(invoke),
            }
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event
                && !allow_close(app)
            {
                api.prevent_exit();
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_startup_respects_platform_and_storage_boundaries() {
        let root = tempfile::tempdir().unwrap();
        let data = Some(root.path());
        let path = root.path().join("webview");
        assert_eq!(webview_directory(data, true).unwrap(), None);
        assert!(!path.exists(), "WKWebView 启动不得要求在程序旁创建缓存目录");
        assert!(
            webview_directory(None, false).is_err(),
            "禁止 WebView2 回退系统目录"
        );
        assert_eq!(webview_directory(None, true).unwrap(), None);
        assert_eq!(
            webview_directory(data, false).unwrap().as_ref(),
            Some(&path)
        );
        assert_eq!(
            webview_directory(data, false).unwrap().as_ref(),
            Some(&path)
        );
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"test").unwrap();
        assert!(
            webview_directory(data, false).is_err(),
            "目录被文件占用必须在创建窗口前阻断"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"test");
        assert_eq!(webview_directory(data, true).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn webview_rejects_linked_cache_directory() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("webview")).unwrap();
        assert!(webview_directory(Some(root.path()), false).is_err());
    }

    #[test]
    fn navigation_only_allows_bundled_page() {
        let root = if cfg!(windows) {
            "http://tauri.localhost/"
        } else {
            "tauri://localhost/"
        };
        assert!(local_page(&Url::parse(root).unwrap()));
        for input in [
            "https://example.invalid/",
            "file:///test",
            "http://tauri.localhost.example.invalid/",
            "tauri://localhost/other",
        ] {
            assert!(!local_page(&Url::parse(input).unwrap()));
        }
    }
}
#[cfg(test)]
mod quick_tests;

#[tauri::command(async)]
fn doc_inspect_text(
    state: State<'_, AppState>,
    request: doc::InspectText,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<doc::DocInspectResponse> {
    doc::inspect_text(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_export_masked_text(
    state: State<'_, AppState>,
    request: doc::DocExportMaskedRequest,
    on_progress: Channel<ProgressDto>,
) -> CmdResult<Value> {
    doc::export_text(&state, request, Some(&sink(on_progress)))
}

#[tauri::command(async)]
fn doc_get_scan_document(
    state: State<'_, AppState>,
    request: doc::ViewRequest,
) -> CmdResult<Value> {
    doc::project_view(&state, request)
}

#[tauri::command(async)]
fn quick_get_scan_document(
    state: State<'_, AppState>,
    request: doc::ViewRequest,
) -> CmdResult<Value> {
    quick::quick_view(&state, request)
}

#[tauri::command(async)]
fn doc_commit_restored_text(
    state: State<'_, AppState>,
    request: doc::CommitRestored,
) -> CmdResult<Value> {
    doc::commit_restored(&state, request)
}

#[tauri::command(async)]
fn entity_preview_bulk_import(
    state: State<'_, AppState>,
    request: doc::BulkRequest,
) -> CmdResult<Value> {
    doc::preview_bulk(&state, request)
}

#[tauri::command(async)]
fn entity_commit_bulk_import(
    state: State<'_, AppState>,
    request: doc::BulkCommit,
) -> CmdResult<Value> {
    doc::commit_bulk(&state, request)
}

#[tauri::command(async)]
fn quick_preview_merge_to_project(
    state: State<'_, AppState>,
    request: quick::MergePreview,
) -> CmdResult<Value> {
    quick::preview_merge(&state, request)
}

#[tauri::command(async)]
fn quick_merge_to_project(state: State<'_, AppState>, request: quick::Merge) -> CmdResult<Value> {
    quick::merge(&state, request)
}
