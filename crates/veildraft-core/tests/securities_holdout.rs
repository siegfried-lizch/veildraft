//! 先封存留出样本，候选锁定后单独计分。只输出总体计数，不依赖模型和外部语料。
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt::Write};
use unicode_normalization::UnicodeNormalization;
use veildraft_core::ner::recognize;

#[path = "securities/cases.rs"]
mod cases;

fn key(s: &str) -> String {
    s.nfkc()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

#[test]
fn finance_and_nonfinancial_holdout() {
    let frozen = include_str!("securities/holdout.txt");
    let mut digest = String::new();
    for byte in Sha256::digest(frozen.as_bytes()) {
        write!(digest, "{byte:02x}").unwrap();
    }
    assert_eq!(
        digest, "cb05e9348763c5ba8530e4a04e7ae65ad6d45e73c26d00cc1fdd46f470f512bf",
        "请恢复公开留出集原件，禁止覆盖基准"
    );
    let mut dev = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    for row in include_str!("securities.txt").lines() {
        let (text, spans) = cases::parse(row);
        dev.insert(key(&text));
        for (a, b, kind) in spans {
            if kind == "security_name" {
                aliases.insert(key(&text[a..b]));
            }
        }
    }

    let mut seen = BTreeSet::new();
    let (mut expected, mut predicted, mut correct, mut negative, mut false_alarms) =
        (0, 0, 0, 0, 0);
    for row in frozen.lines() {
        let (text, spans) = cases::parse(row);
        let normalized = key(&text);
        assert!(
            !dev.contains(&normalized) && seen.insert(normalized),
            "留出集需与开发集去重"
        );
        for &(a, b, kind) in &spans {
            assert!(
                kind != "security_name" || !aliases.contains(&key(&text[a..b])),
                "留出简称与开发集重合"
            );
        }
        let hits = recognize(&text);
        expected += spans.len();
        predicted += hits.len();
        correct += hits
            .iter()
            .filter(|h| !h.review && spans.contains(&(h.start, h.end, h.kind)))
            .count();
        if spans.is_empty() {
            negative += 1;
            false_alarms += hits.len();
        }
    }
    println!(
        "总句数 {}，纯负 {negative}，金标 {expected}，预测 {predicted}，命中 {correct}，纯负误报 {false_alarms}",
        seen.len()
    );
    assert_eq!((seen.len(), negative), (260, 160));
    assert!(predicted > 0 && correct * 100 >= 98 * predicted && correct * 100 >= 95 * expected);
    assert_eq!(false_alarms, 0);
}
