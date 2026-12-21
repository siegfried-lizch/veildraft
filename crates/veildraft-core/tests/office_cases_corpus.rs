//! 合成办公文档。每份独立项目，逐文件继续，绝不放行残留。
#[path = "office_cases/corpus.rs"]
mod support;
#[cfg(feature = "pdf")]
use std::path::Path;
use support::*;
#[cfg(feature = "pdf")]
use veildraft_core::document::bind_pdfium;
fn run(case: &Case, data: &[u8]) -> Result<(), String> {
    run_with(case, data, None)
}
#[test]
fn manifest_matches_client_files() {
    let samples = corpus();
    for client in [
        "Microsoft Word",
        "Microsoft Excel",
        "WPS 文字",
        "WPS 表格",
        "Word 导出 PDF",
    ] {
        assert!(
            samples.iter().any(|(c, _)| c.client == client),
            "缺少 {client}"
        );
    }
    for (case, data) in samples {
        if case.file.ends_with(".pdf") {
            #[cfg(feature = "pdf")]
            {
                let doc = lopdf::Document::load_mem(&data).unwrap();
                let page = doc.get_pages()[&1];
                assert!(!doc.get_page_images(page).unwrap().is_empty());
                assert!(!doc.get_page_fonts(page).unwrap().is_empty());
            }
        } else {
            let words: Vec<_> = case.terms.into_iter().chain(case.remove).collect();
            assert!(
                missing(&data, &words).is_empty(),
                "{} 预埋不完整",
                case.file
            );
        }
    }
}
#[test]
#[ignore = "需配套 PDFium，独立运行首轮导出与还原基线"]
#[cfg(feature = "pdf")]
fn office_corpus() {
    let cases = corpus();
    bind_pdfium(Path::new(
        &std::env::var_os("VEILDRAFT_TEST_PDFIUM").unwrap(),
    ))
    .unwrap();
    let mut failed = 0;
    for (case, data) in &cases {
        let result = run(case, data);
        failed += usize::from(result.is_err());
        println!(
            "| {} | {} | {} | {} |",
            case.file,
            case.client,
            case.features.join("、"),
            result
                .err()
                .unwrap_or_else(|| "无预埋残留，正文词可还原".into())
        );
    }
    assert_eq!(failed, 0, "{} 份中有 {failed} 份未通过", cases.len());
}

#[test]
fn corpus_probe_control() {
    // 用仓内原有小样核对测量手段，绝不计入客户端文件数。
    let input = include_bytes!("../../../fixtures/ooxml/synthetic.xlsx");
    let words = vec!["虚构Q7样本".to_owned()];
    assert!(matches(input, &words).contains("ZIP/xl/sharedStrings.xml=虚构Q7样本"));
    let org = "苏州星屿零号示例有限公司";
    let case = Case {
        file: "control.txt".into(),
        client: "Rust".into(),
        features: vec![],
        sha256: String::new(),
        terms: vec![org.into()],
        remove: vec![],
        keep_images: false,
        correct_company: None,
    };
    run(&case, org.as_bytes()).unwrap();
    let case = Case {
        terms: vec!["预埋未识别".into()],
        ..case
    };
    assert!(
        run(&case, "预埋未识别".as_bytes())
            .unwrap_err()
            .contains("导出残留")
    );
}

#[test]
fn s1_office_roundtrip() {
    let names = [
        "K02", "W02", "W25", "W26", "W03", "W06", "W08", "W10", "W11", "W19", "W23", "W27", "K13",
        "X06",
    ];
    let mut seen = 0;
    for (case, data) in corpus() {
        if names.contains(&case.file.split_once('.').unwrap().0) {
            run(&case, &data).unwrap_or_else(|e| {
                panic!("{}：{e}，请检查跨节点命中、计划别称及逐部件残留", case.file)
            });
            seen += 1;
        }
    }
    assert_eq!(seen, names.len());
}

#[test]
fn s2_office_roundtrip_including_k01_adjacent_definition() {
    let mut seen = 0;
    for (case, data) in corpus() {
        if case.file.ends_with(".pdf") {
            continue;
        }
        run(&case, &data).unwrap_or_else(|e| {
            panic!(
                "{} {e}，请核对 K01 同级紧邻段落的简称定义、嵌套表及金额的完整替换和还原",
                case.file
            )
        });
        seen += 1;
    }
    assert_eq!(seen, 45);
}
