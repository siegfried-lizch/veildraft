//! 强制加载两套真实模型，推理失败即失败，不允许回退到纯规则。
#[path = "../../../../crates/veildraft-core/tests/office_cases/corpus.rs"]
mod support;
use std::path::Path;
use veildraft_core::ner::EntityModel;
#[test]
#[ignore = "需配套 PDFium、双模型及本机 ONNX Runtime"]
fn office_corpus_dual() {
    veildraft_core::document::bind_pdfium(Path::new(
        &std::env::var_os("VEILDRAFT_TEST_PDFIUM").unwrap(),
    ))
    .unwrap();
    for mode in [veildraft_ner::Variant::Lite, veildraft_ner::Variant::Large] {
        let model = veildraft_ner::LocalModel::load(
            Path::new(&std::env::var_os("VEILDRAFT_TEST_NER").unwrap()),
            mode,
        )
        .unwrap();
        // 语料未必有人名，另设不计入 47 份的合成人名阳性对照。
        let positive = "法定代表人：李晓明。经办人：王建华。";
        let names = model.predict(positive, &|| false).unwrap();
        assert!(
            names.iter().any(|s| s.label == "person"
                && matches!(&positive[s.range.clone()], "李晓明" | "王建华")),
            "请核对双模型和运行库，禁止静默回退"
        );
        let mut failed = vec![];
        for (case, data) in support::corpus() {
            if let Err(e) = support::run_with(&case, &data, Some(&model)) {
                failed.push((case.file, e));
            }
        }
        assert!(failed.is_empty(), "{mode:?} 未通过 {failed:?}");
    }
}
