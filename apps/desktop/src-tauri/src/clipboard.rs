use super::{CmdResult, Code, CommandError, Value, json};
use serde::Deserialize;
use veildraft_core::document;
// ---------- 手动剪贴板（仅在用户点击时调用，绝不轮询） ----------

fn clipboard_error(reading: bool) -> CommandError {
    CommandError::with(
        Code::ClipboardFailed,
        "无法访问系统剪贴板",
        if reading {
            "系统暂时阻止了读取剪贴板，请直接把文字粘贴（Cmd/Ctrl + V）到下方输入框中处理。"
        } else {
            "系统限制了剪贴板写入，请在结果框中全选后手动复制。"
        },
    )
}

pub fn clipboard_read_text() -> CmdResult<Value> {
    let mut cb = arboard::Clipboard::new().map_err(|_| clipboard_error(true))?;
    match cb.get_text() {
        Ok(t) => Ok(json!({ "isEmpty": t.trim().is_empty(), "text": t })),
        Err(arboard::Error::ContentNotAvailable) => Ok(json!({ "isEmpty": true, "text": "" })),
        Err(_) => Err(clipboard_error(true)),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardWriteRequest {
    pub text: String,
    pub prepend_ai_notice: bool,
}

pub fn clipboard_write_text(req: ClipboardWriteRequest) -> CmdResult<Value> {
    let text = document::for_ai(&req.text, req.prepend_ai_notice);
    let mut cb = arboard::Clipboard::new().map_err(|_| clipboard_error(false))?;
    cb.set_text(text).map_err(|_| clipboard_error(false))?;
    Ok(json!({ "written": true, "aiNoticeIncluded": req.prepend_ai_notice }))
}
