//! 引用实际桌面错误翻译，不改二进制入口。
#[allow(dead_code)]
#[path = "../../../../crates/veildraft-app/src/error.rs"]
mod error;
use error::CommandError;
use veildraft_core::Error;
#[test]
fn fig1_alias_conflict() {
    let e = CommandError::from(Error::conflict(veildraft_core::ConflictKind::Alias));
    assert!(
        !e.message.contains("项目中登记") && !e.message.contains("相同代号"),
        "{}",
        e.message
    );
}
#[test]
fn fig2_export_document() {
    let e = CommandError::from(Error::Document);
    assert!(!e.message.contains("密码"), "{}", e.message);
}
#[test]
fn fig4_missing_view() {
    let e = CommandError::from(Error::Risk {
        kind: veildraft_core::RiskKind::DanglingRelation,
        part: Some("word/document.xml".into()),
    });
    assert!(!e.message.contains("对比与风险检查"), "{}", e.message);
}

mod guards {
    use super::*;
    use veildraft_core::{ConflictKind as C, RiskKind as R};

    #[test]
    fn typed_errors_have_machine_reason_and_action() {
        let check = |e: Error, reason: serde_json::Value| {
            let out = serde_json::to_value(CommandError::from(e)).unwrap();
            assert_eq!(out["detail"]["reason"], reason);
            assert!(
                out["detail"]["action"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            assert!(!out["message"].as_str().unwrap().contains("对比与风险检查"));
        };
        for kind in [
            R::RasterRestore,
            R::PdfImage,
            R::Workbook,
            R::PresentationProperties,
            R::ChartSource,
            R::Thumbnail,
            R::Properties,
            R::ChartCache,
            R::Cdata,
            R::Formula,
            R::SheetFormula,
            R::PivotSource,
            R::ExternalLink,
            R::ExternalData,
            R::Signature,
            R::Images,
            R::Embedded,
            R::Revisions,
            R::AmountColumn,
            R::EmbeddedFile,
            R::Binary,
            R::CachedData,
            R::ExternalRelation,
            R::DanglingRelation,
            R::Coordinates,
            R::CsvLimit,
            R::CsvWidth,
            R::CsvFormula,
            R::CsvHeader,
            R::CsvColumn,
        ] {
            check(Error::Risk { kind, part: None }, serde_json::json!(kind));
        }
        for kind in [
            C::Rules,
            C::Mandatory,
            C::Duplicate,
            C::Alias,
            C::Batch,
            C::Literal,
            C::VaultIdentity,
            C::History,
            C::AmountTag,
            C::AmountRoundtrip,
            C::Overlap,
            C::Selection,
            C::DuplicateFile,
            C::SheetName,
            C::Coordinates,
        ] {
            check(Error::conflict(kind), serde_json::json!(kind));
        }
    }

    #[test]
    fn version_error_never_blames_password() {
        let e = CommandError::from(Error::NewerVersion);
        assert_eq!(e.code, super::error::Code::NewerVersion);
        assert_eq!(e.message, "由更高版本素稿生成，请升级软件后再试");
    }

    #[test]
    fn no_error_guessing_or_secondary_preview_registry() {
        for src in [
            include_str!("../../../../crates/veildraft-app/src/error.rs"),
            include_str!("../../../../crates/veildraft-app/src/doc.rs"),
            include_str!("../../../../crates/veildraft-app/src/doc/quick.rs"),
            include_str!("../../../../crates/veildraft-app/src/doc/plan.rs"),
            include_str!("../../../../crates/veildraft-core/src/document/mod.rs"),
        ] {
            let compact = src.split_whitespace().collect::<String>();
            for name in ["reason.contains(", "对比与风险检查", "preview_scanned_tags"] {
                assert!(
                    !compact.contains(name),
                    "请使用类型化错误和扫描阶段的 MaskPlan，移除 {name}"
                );
            }
        }
    }
}
