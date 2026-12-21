//! 离线项目、加密映射本与合成样例回归。
#![forbid(unsafe_code)]

use model::{Kind, Project};

pub fn self_check() -> bool {
    golden().unwrap_or(false)
}

fn golden() -> Result<bool> {
    let sample = include_bytes!("../../../fixtures/m0.txt");
    let expected = include_bytes!("../../../fixtures/m0.masked.txt");
    let mut p = Project::new("内置自检".into())?;
    p.add(Kind::Company, "星屿零号示例公司".into(), vec![])?;
    let masked = p.mask(sample)?;
    Ok(masked == expected && p.restore(&masked)? == sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_roundtrip() {
        assert!(self_check(), "核对合成样例、替身和逐字节还原结果");
    }

    #[test]
    fn rejects_empty_duplicate_and_colliding_tokens() {
        let mut p = Project::new("内置自检".into()).unwrap();
        assert!(p.add(Kind::Person, String::new(), vec![]).is_err());
        p.add(Kind::Person, "虚构甲".into(), vec![]).unwrap();
        assert!(p.add(Kind::Person, "虚构甲".into(), vec![]).is_err());
        assert!(p.mask("虚构甲[人员A]".as_bytes()).is_err());
    }

    #[test]
    fn preserves_bom_and_line_endings() {
        let mut p = Project::new("内置自检".into()).unwrap();
        p.add(Kind::Person, "虚构甲".into(), vec![]).unwrap();
        assert_eq!(
            p.mask("\u{feff}虚构甲\r\n".as_bytes()).unwrap(),
            "\u{feff}[人员A]\r\n".as_bytes()
        );
    }
}

/// 十进制金额识别、缩放、遮罩与还原。
pub mod amount;
pub mod bulk;
pub mod document;
pub mod ner;

mod fault;
pub use fault::*;
pub mod model;
pub mod remember;
pub use remember::CredentialStore;
pub mod storage;
pub mod text;
pub mod vault;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("待确认项位置核对未通过")]
    SuspectMismatch,
    #[error("导入内容超出单次上限")]
    BulkLimit,
    #[error("还有冲突词条未选择处理方式")]
    Unresolved,
    #[error("旧版或含宏文件无法安全处理，请另存为 .docx 或 .xlsx 后重试")]
    Legacy,
    #[error("格式不支持、内容损坏或超出处理上限")]
    Document,
    #[error("{kind}")]
    Risk {
        kind: RiskKind,
        part: Option<String>,
    },
    #[error("PDFium 不可用，请检查本地配套运行库")]
    Pdfium,
    #[error("以下页疑似扫描页或缺少文字映射，已拦截：{0:?}")]
    Scanned(Vec<usize>),
    #[error("请指定对应的外发批次或原文件")]
    Selection(Vec<model::Id>),
    #[error("文档中仍有未替换的敏感原文，禁止导出")]
    Leaks(Vec<document::Leak>),
    #[error("项目数据或映射规则无效")]
    Invalid,
    #[error("{kind}")]
    Conflict {
        kind: ConflictKind,
        detail: Option<Box<ConflictDetail>>,
    },
    #[error("由更高版本素稿生成，请升级软件后再试")]
    NewerVersion,
    #[error("密钥无效或映射本损坏")]
    Crypto,
    #[error("映射本已变更，请重新打开")]
    Stale,
    #[error("当前版已保存，旧备份清理失败")]
    Cleanup,
    #[error("文件读写失败")]
    Io(#[from] std::io::Error),
    #[error("无法使用系统记密")]
    Credentials,
    #[error("加密随机源不可用")]
    Random,
    #[error("检测到映射原文残留，禁止导出")]
    Residue,
    #[error("缩放会保留比例，已知任一真实金额就可能反推其余金额，请先确认风险")]
    ScaleRisk,
    #[error("金额格式、精度或范围不受支持，请核对原文")]
    Amount,
    #[error("短简称需确认，禁止导出")]
    Review,
}

pub type Result<T> = std::result::Result<T, Error>;
pub mod folder;
pub mod quick;
pub mod report;
