use std::collections::BTreeSet;
use veildraft_core::{
    model::{Kind, Project},
    ner::recognize,
};

#[path = "securities/cases.rs"]
mod cases;

#[test]
fn synthetic_finance() {
    let mut seen = BTreeSet::new();
    let mut negatives = 0;
    let mut labels = 0;
    for row in include_str!("securities.txt").lines() {
        let (text, gold) = cases::parse(row);
        assert!(!text.is_empty() && seen.insert(text.clone()));
        negatives += usize::from(gold.is_empty());
        labels += gold.len();
        let pred: Vec<_> = recognize(&text)
            .iter()
            .map(|h| {
                assert!(!h.review);
                (h.start, h.end, h.kind)
            })
            .collect();
        assert_eq!(pred, gold, "请核对证券字段、表列、括注与负例边界 {row}");
        let mut p = Project::new("合成证券".into()).unwrap();
        let masked = p.mask_detected(text.as_bytes()).unwrap();
        assert_eq!(p.entities().len(), gold.len(), "{row}");
        assert!(p.entities().iter().all(|e| e.kind == Kind::Identifier));
        for (a, b, _) in gold {
            assert!(
                !String::from_utf8_lossy(&masked).contains(&text[a..b]),
                "{row}"
            );
        }
        assert_eq!(p.restore(&masked).unwrap(), text.as_bytes(), "{row}");
    }
    assert!(seen.len() >= 150 && negatives >= 60);
    println!("{} 句，纯负 {negatives}，严格命中 {labels}", seen.len());
}

#[test]
fn bound_company_owns_stock_name() {
    for text in [
        "云屿科技股份有限公司（以下简称“云屿科技”）。股票简称：云屿科技。",
        "云屿科技股份有限公司。证券简称：云屿科技。",
        "云屿科技股份有限公司（简称云屿科技）。云屿科技（600998.SH）。",
    ] {
        let mut project = Project::new("合成绑定".into()).unwrap();
        let masked = project.mask_detected(text.as_bytes()).unwrap();
        let rendered = std::str::from_utf8(&masked).unwrap();
        assert!(
            rendered.starts_with("[公司A]")
                && (rendered.ends_with("[公司A简称]。")
                    || rendered.ends_with("[公司A简称]（[标识A]）。")),
            "{rendered}"
        );
        assert_eq!(project.restore(&masked).unwrap(), text.as_bytes());
    }
}

#[test]
fn security_fields_cannot_bind_generic_terms() {
    let text = "雾岬幻舟股份有限公司（证券简称：普通股）。";
    let hits = recognize(text);
    assert_eq!(hits.len(), 1);
    assert_eq!(&text[hits[0].start..hits[0].end], "雾岬幻舟股份有限公司");
    assert_eq!(hits[0].kind, "org");
}

#[test]
fn selected_region_cannot_split_a_security() {
    use veildraft_core::document::{Options, Selection};
    let mut project = Project::new("合成优先级".into()).unwrap();
    let input = "股票简称：上海霁舟。位于上海。";
    let options = Options {
        included_regions: ["上海".into()].into(),
        ..Default::default()
    };
    let data = project
        .text_mask_inline(input, &options, true)
        .unwrap()
        .data;
    let masked = std::str::from_utf8(&data).unwrap();
    assert_eq!(masked, "股票简称：[标识A]。位于[地区A]。");
    assert_eq!(
        project
            .text_restore_inline(masked, Selection::default(), false)
            .unwrap()
            .data,
        input.as_bytes()
    );
}

#[test]
fn registered_weak_names_recur_without_bare_guessing() {
    for (field, word) in [
        ("证券简称", "C幻航"),
        ("A股简称", "N幻航"),
        ("债券简称", "幻航债"),
        ("债项简称", "幻航次"),
        ("债券简称", "25幻航03"),
    ] {
        let mut p = Project::new("同篇复现".into()).unwrap();
        assert!(p.detect(word).hits.is_empty());
        let text = format!("{field}：{word}。下文另列：{word}。");
        let masked = p.mask_detected(text.as_bytes()).unwrap();
        assert_eq!(
            masked,
            format!("{field}：[标识A]。下文另列：[标识A]。").as_bytes()
        );
        assert_eq!(p.detect(word).hits.len(), 1);
        assert_eq!(p.restore(&masked).unwrap(), text.as_bytes());
    }
}
