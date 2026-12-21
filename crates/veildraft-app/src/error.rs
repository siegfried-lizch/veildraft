//! 统一错误对象。绝不拼接原文、口令或文件内容。
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[allow(clippy::upper_case_acronyms)]
pub enum Code {
    #[serde(rename = "ERR_FOLDER_BATCH_LIMIT")]
    FolderLimit,
    #[serde(rename = "ERR_FOLDER_NO_SUPPORTED_FILES")]
    FolderEmpty,
    #[serde(rename = "ERR_PACK_INVALID_OR_UNSUPPORTED")]
    PackInvalid,
    #[serde(rename = "ERR_PACK_OVERWRITE_REQUIRES_AUTH")]
    PackAuth,
    #[serde(rename = "ERR_REPORT_CONTAINS_SENSITIVE_ORIGINALS")]
    ReportLeak,
    #[serde(rename = "ERR_SESSION_EXPIRED")]
    Expired,
    #[serde(rename = "ERR_SUSPECT_CONFIRM_MISMATCH")]
    SuspectMismatch,
    #[serde(rename = "ERR_BULK_IMPORT_LIMIT")]
    BulkLimit,
    #[serde(rename = "ERR_MERGE_CONFLICT_UNRESOLVED")]
    Unresolved,
    #[serde(rename = "ERR_NER_ENGINE_LOADING")]
    Loading,
    #[serde(rename = "ERR_QUICK_MEMORY_MODE_KEY_REQUIRED")]
    QuickMemory,
    #[serde(rename = "ERR_QUICK_BATCH_AMBIGUOUS")]
    QuickAmbiguous,
    #[serde(rename = "ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST")]
    QuickForeign,
    #[serde(rename = "ERR_QUICK_BATCH_NOT_FOUND")]
    QuickMissing,
    #[serde(rename = "ERR_QUICK_PDF_REQUIRES_PROJECT")]
    QuickPdf,
    #[serde(rename = "ERR_INVALID_INPUT")]
    InvalidInput,
    #[serde(rename = "ERR_CONFLICT")]
    Conflict,
    #[serde(rename = "ERR_ALIAS_CONFLICT")]
    AliasConflict,
    #[serde(rename = "ERR_BLOCKLIST_REQUIRED")]
    Mandatory,
    #[serde(rename = "ERR_REVIEW_CANDIDATES")]
    Candidates,
    #[serde(rename = "ERR_DOCUMENT_RISK")]
    DocumentRisk,
    #[serde(rename = "ERR_DOCUMENT_INVALID")]
    DocumentInvalid,
    #[serde(rename = "ERR_PLAN_STALE")]
    PlanStale,
    #[serde(rename = "ERR_NEWER_VERSION")]
    NewerVersion,
    #[serde(rename = "ERR_CRYPTO_UNLOCK_FAILED")]
    CryptoUnlockFailed,
    #[serde(rename = "ERR_VAULT_STALE")]
    VaultStale,
    #[serde(rename = "ERR_VAULT_CLEANUP_WARN")]
    VaultCleanupWarn,
    #[serde(rename = "ERR_IO_FAILED")]
    IoFailed,
    #[serde(rename = "ERR_OUTPUT_EXISTS")]
    OutputExists,
    #[serde(rename = "ERR_CREDENTIALS_UNAVAILABLE")]
    CredentialsUnavailable,
    #[serde(rename = "ERR_RANDOM_UNAVAILABLE")]
    RandomUnavailable,
    #[serde(rename = "ERR_RESIDUE_DETECTED")]
    ResidueDetected,
    #[serde(rename = "ERR_SHORT_ALIAS_UNCONFIRMED")]
    ShortAliasUnconfirmed,
    #[serde(rename = "ERR_PROJECT_LOCKED")]
    ProjectLocked,
    #[serde(rename = "ERR_UNSUPPORTED_FORMAT")]
    UnsupportedFormat,
    #[serde(rename = "ERR_SCANNED_PDF_BLOCKED")]
    ScannedPdfBlocked,
    #[serde(rename = "ERR_EMBEDDED_OLE_BLOCKED")]
    EmbeddedOleBlocked,
    #[serde(rename = "ERR_PORTABLE_DIR_BROKEN")]
    PortableDirBroken,
    #[serde(rename = "ERR_CLIPBOARD_FAILED")]
    ClipboardFailed,
    #[serde(rename = "ERR_CANCELLED")]
    Cancelled,
    #[serde(rename = "ERR_INTERNAL")]
    Internal,
}

impl Code {
    fn text(self) -> (&'static str, &'static str, bool) {
        use Code::*;
        match self {
            FolderLimit => (
                "文件夹内待处理文件超出单批上限",
                "单批最多处理 200 份文件且总大小不超过 512 MB。请按子文件夹分批处理，或在筛选区取消部分格式后重试。",
                false,
            ),
            FolderEmpty => (
                "所选文件夹中没有可处理的文档",
                "文件夹内没有支持的文档格式，或全部文件因旧版格式、权限或安全规则被跳过。请查看跳过原因清单，或更换文件夹重试。",
                false,
            ),
            PackInvalid => (
                "无法识别这份交接包",
                "文件不是有效的素稿交接包、在传输中已损坏，或由更高版本的素稿生成。请确认文件完整或升级软件后再试。",
                false,
            ),
            PackAuth => (
                "覆盖已有项目前需要先验证身份",
                "为防止误覆盖本机已有对照表，请勾选确认覆盖并输入原项目当前主口令，或改为「另存为新项目」。",
                false,
            ),
            ReportLeak => (
                "核对单自检发现疑似原文残留，已阻止写出",
                "生成的核对单内容未能通过零原文自检，为防敏感信息外泄已中止导出。请检查项目名或外发备注后重试。",
                false,
            ),
            Expired => (
                "本次预览会话已失效",
                "项目已锁定、切换或上次处理已完成，请返回重新选择文件或粘贴文字后再试。",
                false,
            ),
            SuspectMismatch => (
                "待确认项位置核对未通过，未改动文件",
                "待确认项与预览记录不一致或发生区间冲突，为防写错位置已中止操作。请返回重新预览还原后再勾选。",
                false,
            ),
            BulkLimit => (
                "导入内容超出单次上限",
                "单次批量导入最多支持 5,000 行且文件不超过 4 MB，请拆分成多份后分批导入。",
                false,
            ),
            Unresolved => (
                "还有冲突词条未选择处理方式",
                "请先为每一条冲突词条选择处理方式，再点击确认并入项目。",
                false,
            ),
            QuickPdf => (
                "极速模式暂不支持 PDF 文件",
                "请切到项目模式进行文字提取脱敏或单向涂黑。",
                false,
            ),
            QuickMissing => (
                "这条极速记录已销毁",
                "请导入还原钥匙或打开已转换的项目。",
                false,
            ),
            QuickForeign => (
                "该临时记录由其他电脑生成，本机无法解密",
                "请回原电脑点击「转为新项目」后跨机使用。",
                false,
            ),
            QuickAmbiguous => (
                "请选择这份文件对应的外发记录",
                "有多条相似记录，请核对后再还原。",
                true,
            ),
            QuickMemory => (
                "当前为内存模式，请导出还原钥匙或转为项目",
                "关闭后未保存的记录将丢失。",
                false,
            ),
            Loading => (
                "正在准备本地识别引擎，请稍候重试",
                "准备完成后即可识别。",
                false,
            ),
            InvalidInput => (
                "输入信息或规则格式有误",
                "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。",
                false,
            ),
            Conflict => ("词条或处理选择冲突", "请核对冲突项后重试。", false),
            AliasConflict => ("简称归属冲突", "请核对简称对应的全称后改词或合并。", false),
            Mandatory => ("黑名单词必须替换", "请保持勾选或调整全局词表。", false),
            Candidates => ("复查发现新候选", "请回到摘要核对新候选，再导出。", false),
            DocumentRisk => ("文档仍有风险", "请核对原件或排除此文件。", false),
            DocumentInvalid => (
                "无法安全处理文件",
                "请核对文件格式、大小与完整性，另存后重试。",
                false,
            ),
            PlanStale => ("摘要已更新", "请刷新摘要后重试。", true),
            NewerVersion => (
                "需要升级素稿",
                "由更高版本素稿生成，请升级软件后再试",
                false,
            ),
            CryptoUnlockFailed => (
                "口令不正确或加密文件损坏",
                "请检查大小写与输入法后重新输入；若忘记主口令，请改用建库时抄录的纸面恢复码打开。",
                true,
            ),
            VaultStale => (
                "项目内容已在别处更新",
                "检测到该项目被其他窗口或程序改动过，为防覆盖记录，本次保存已暂停。请重新打开最新版本后再试。",
                true,
            ),
            VaultCleanupWarn => (
                "当前版本已安全保存，旧备份暂未清理",
                "最新内容已完整落盘，旧备份文件正被系统占用，下次保存时会自动重新清理，不影响继续使用。",
                false,
            ),
            IoFailed => (
                "读写文件失败",
                "无法读取或保存文件，请确认文件未被 Excel/Word 独占打开、磁盘空间充足且文件夹有写入权限。",
                true,
            ),
            OutputExists => (
                "目标位置已有同名文件",
                "为防止误覆盖原件或历史结果，已停止写入。请更换文件名或让软件自动加序号另存。",
                true,
            ),
            CredentialsUnavailable => (
                "无法使用本机记密功能",
                "请手动输入主口令解锁项目。极速处理可开启公用电脑内存模式，并在关闭前导出还原钥匙。",
                false,
            ),
            RandomUnavailable => (
                "系统安全随机数暂时不可用",
                "无法生成加密密钥或随机缩放倍数，请重启软件或检查系统状态后重试。",
                true,
            ),
            ResidueDetected => (
                "检测到未替换的敏感原文，已禁止导出",
                "在待导出文件内部仍发现已登记的敏感词，请返回核对替换范围，或逐项确认公开信息后再导出。",
                false,
            ),
            ShortAliasUnconfirmed => (
                "有两字以内短简称未确认，已禁止导出",
                "短简称容易误伤正文普通词，请先返回核对并逐条选择「确认替换」或「不替换」。",
                false,
            ),
            ProjectLocked => (
                "请先打开并解锁项目",
                "当前没有已解锁的项目，请先选择一个项目并输入口令。",
                false,
            ),
            UnsupportedFormat => (
                "暂不支持这种文件格式",
                "当前支持 .docx、.xlsx、.txt、.md 和文字版 .pdf；旧版 .doc/.xls 或带宏 .xlsm 请先另存为标准格式。",
                false,
            ),
            ScannedPdfBlocked => (
                "疑似扫描版 PDF，已停止处理",
                "这份 PDF 缺少可识别文字信息，直接处理会漏脱敏。当前版本暂不支持扫描件识别，请使用原始文字版文档。",
                false,
            ),
            EmbeddedOleBlocked => (
                "文档含内嵌附件，已暂停导出",
                "请在风险项里选择「剥离附件」或「排除此文件」。",
                false,
            ),
            PortableDirBroken => (
                "便携模式目录配置异常",
                "程序同级的便携标记或 data 文件夹不可用，为防数据写到其他位置，已暂停读写。请检查文件夹后重试。",
                true,
            ),
            ClipboardFailed => (
                "无法访问系统剪贴板",
                "系统限制了剪贴板读写，请手动复制或粘贴到输入框中继续操作。",
                true,
            ),
            Cancelled => (
                "已取消当前操作",
                "本次扫描或处理已停止，原文件和项目内容未发生改动。",
                true,
            ),
            Internal => (
                "处理过程中遇到意外问题",
                "本次操作未完成，您的原文件未受影响。请重试一次；若反复出现，请保存当前步骤说明联系维护人员。",
                true,
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: Code,
    pub title: String,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Map<String, Value>>,
}

pub type CmdResult<T> = Result<T, CommandError>;

impl CommandError {
    pub fn new(code: Code) -> Self {
        let (title, message, retryable) = code.text();
        Self {
            code,
            title: title.into(),
            message: message.into(),
            retryable,
            detail: None,
        }
    }

    /// 仅用于界面文案中固定的场景化说明，调用方不得传入用户内容。
    pub fn with(code: Code, title: &str, message: &str) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            ..Self::new(code)
        }
    }

    pub fn detail(mut self, key: &str, value: Value) -> Self {
        self.detail
            .get_or_insert_with(Map::new)
            .insert(key.into(), value);
        self
    }
}

impl From<std::io::Error> for CommandError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            Self::new(Code::OutputExists)
        } else {
            Self::new(Code::IoFailed)
        }
    }
}

impl From<veildraft_core::Error> for CommandError {
    fn from(e: veildraft_core::Error) -> Self {
        use veildraft_core::Error as E;
        match e {
            E::SuspectMismatch => Self::new(Code::SuspectMismatch),
            E::BulkLimit => Self::new(Code::BulkLimit),
            E::Unresolved => Self::new(Code::Unresolved),
            E::Legacy => Self::new(Code::UnsupportedFormat),
            E::Document => Self::new(Code::DocumentInvalid),
            E::Risk { kind, part } => {
                use veildraft_core::RiskKind::*;
                let code = if matches!(kind, Embedded | EmbeddedFile | Workbook) {
                    Code::EmbeddedOleBlocked
                } else {
                    Code::DocumentRisk
                };
                Self::with(code, &kind.to_string(), kind.action())
                    .detail("reason", serde_json::json!(kind))
                    .detail("part", serde_json::json!(part))
                    .detail("action", kind.action().into())
            }
            E::Pdfium => Self::with(
                Code::Internal,
                "缺少 PDF 处理组件",
                "当前安装包没有附带 PDF 处理组件，暂时无法处理 PDF。请改用 Word 或文本文件，或安装完整版本后再试。",
            ),
            E::Scanned(pages) => Self::new(Code::ScannedPdfBlocked).detail(
                "pages",
                Value::Array(pages.into_iter().map(Value::from).collect()),
            ),
            E::Selection(_) => Self::with(
                Code::InvalidInput,
                "请选择这份文件对应的外发批次",
                "当前项目有多个可能对应的外发批次，请按外发时间和备注选出正确批次后再还原。",
            ),
            E::Leaks(_) | E::Residue => Self::new(Code::ResidueDetected),
            E::Invalid => Self::new(Code::InvalidInput),
            E::Conflict { kind, detail } => {
                use veildraft_core::ConflictKind::*;
                let code = match kind {
                    Mandatory => Code::Mandatory,
                    Alias => Code::AliasConflict,
                    _ => Code::Conflict,
                };
                Self::with(code, &kind.to_string(), kind.action())
                    .detail("reason", serde_json::json!(kind))
                    .detail("conflict", serde_json::json!(detail))
                    .detail("action", kind.action().into())
            }
            E::NewerVersion => Self::new(Code::NewerVersion),
            E::Crypto => Self::new(Code::CryptoUnlockFailed),
            E::Stale => Self::new(Code::VaultStale),
            E::Cleanup => Self::new(Code::VaultCleanupWarn),
            E::Io(e) => e.into(),
            E::Credentials => Self::new(Code::CredentialsUnavailable),
            E::Random => Self::new(Code::RandomUnavailable),
            E::ScaleRisk => Self::with(
                Code::InvalidInput,
                "请先确认等比例缩放的保密边界",
                "选择等比例缩放前需要在确认弹窗中勾选已了解风险，或改用占位符遮罩。",
            ),
            E::Amount => Self::with(
                Code::InvalidInput,
                "金额格式暂不支持",
                "文中有金额的格式、精度或范围无法精确处理。请核对原文金额写法，或改用占位符遮罩后再试。",
            ),
            E::Review => Self::new(Code::ShortAliasUnconfirmed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_contract_shape() {
        let v = serde_json::to_value(CommandError::new(Code::VaultStale)).unwrap();
        assert_eq!(v["code"], "ERR_VAULT_STALE");
        assert_eq!(v["retryable"], true);
        assert!(v.get("detail").is_none());
    }

    #[test]
    fn io_already_exists_maps_to_output_exists() {
        let e: CommandError = std::io::Error::from(std::io::ErrorKind::AlreadyExists).into();
        assert_eq!(e.code, Code::OutputExists);
    }

    #[test]
    fn scanned_pages_go_to_detail_only() {
        let e: CommandError = veildraft_core::Error::Scanned(vec![2, 5]).into();
        assert_eq!(e.code, Code::ScannedPdfBlocked);
        assert_eq!(e.detail.unwrap()["pages"], serde_json::json!([2, 5]));
    }
}
