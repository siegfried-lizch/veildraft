use serde::Deserialize;
use veildraft_core::{
    Error, Result,
    model::{Form, GlobalRules, Kind, Project},
    ner::{self, GlinerMultiV21, Suggestion},
    vault::Vault,
};

fn project() -> Project {
    Project::new("合成识别回归".into()).unwrap()
}

fn roundtrip(p: &mut Project, input: &str) -> String {
    let masked = p.mask_detected(input.as_bytes()).unwrap();
    assert_eq!(p.restore(&masked).unwrap(), input.as_bytes());
    String::from_utf8(masked).unwrap()
}

#[test]
fn definitions_bind_once_and_reuse_across_files() {
    let mut p = project();
    let full = "澜屿智造（虚城）股份有限公司";
    let input = format!(
        "{full}（以下简称“澜屿智造”或“澜屿集团”）（英文名：Isle Sample Ltd.）。签字：赵虚舟。"
    );
    let preview = p.detect(&input);
    assert_eq!(preview.bindings.len(), 3);
    assert!(p.entities().is_empty());
    assert_eq!(
        roundtrip(&mut p, &input),
        "[公司A]（以下简称“[公司A简称1]”或“[公司A简称2]”）（英文名：[公司A英文名]）。签字：[人员A]。"
    );
    let second = format!("澜屿智造、澜屿集团、Isle Sample Ltd. 与赵虚舟。{full}");
    assert_eq!(
        roundtrip(&mut p, &second),
        "[公司A简称1]、[公司A简称2]、[公司A英文名] 与[人员A]。[公司A]"
    );
    p.register_detected(&input).unwrap();
    assert_eq!(p.entities().len(), 2);
    assert_eq!(p.entities()[0].aliases.len(), 4);
}

#[test]
fn glossary_roles_groups_and_conflicting_owners() {
    let mut p = project();
    let s = "| 简称 | 指 | 全称 |\r\n| 岚山样例 | 指 | 星砂岚山科技有限公司 |\r\n发行人｜指｜星砂岚山科技有限公司\n标的公司\t指\t澜舟样例股份有限公司\n澜舟实业  指  澜舟样例股份有限公司\n甲方、发行人和标的公司。";
    let masked = roundtrip(&mut p, s);
    assert!(masked.contains("[公司A简称] | 指 | [公司A]"));
    assert!(masked.contains("[公司B简称]  指  [公司B]"));
    assert!(masked.ends_with("甲方、发行人和标的公司。"));
    for e in p.entities() {
        assert!(
            e.aliases
                .iter()
                .any(|a| a.form == Form::Role && a.tag.is_none())
        );
    }
    let conflict = "光岛样例有限公司（以下简称“岚山样例”）";
    assert!(matches!(
        p.register_detected(conflict),
        Err(Error::Conflict { .. })
    ));
    assert_eq!(p.entities().len(), 2);
    let mut empty = project();
    let ambiguous = "星海合成有限公司（下称“虚构群岛”）、星陆合成有限公司（下称“虚构群岛”）";
    assert!(matches!(
        empty.mask_detected(ambiguous.as_bytes()),
        Err(Error::Conflict { .. })
    ));
    assert!(empty.entities().is_empty());
    for phrase in ["以下合称", "以下统称"] {
        assert!(
            p.detect(&format!("星海合成有限公司（{phrase}“星海诸方”）"))
                .bindings
                .is_empty()
        );
    }
}

#[test]
fn unconfirmed_terms_never_substitute_or_commit_on_failure() {
    let mut p = project();
    let s = "蓝桐样例有限公司（以下简称“蓝桐”）。蓝桐。";
    assert!(matches!(p.mask_detected(s.as_bytes()), Err(Error::Review)));
    assert!(p.entities().is_empty() && p.batches().is_empty());
    p.register_detected(s).unwrap();
    assert!(p.detect("蓝桐开花").hits[0].review);
    assert!(matches!(
        p.mask_detected("蓝桐开花".as_bytes()),
        Err(Error::Review)
    ));
    assert_eq!(roundtrip(&mut p, "蓝桐样例有限公司"), "[公司A]");
    p.confirm(p.entities()[0].id, "蓝桐").unwrap();
    assert_eq!(
        roundtrip(&mut p, s),
        "[公司A]（以下简称“[公司A简称]”）。[公司A简称]。"
    );
    let mut rules = GlobalRules::default();
    rules.allow.insert("蓝桐".into());
    p.apply_rules(&rules).unwrap();
    assert_eq!(roundtrip(&mut p, "蓝桐开花"), "蓝桐开花");
}

#[test]
fn longest_beats_earlier_partial_match_and_no_grapheme_splits() {
    let mut p = project();
    for word in ["甲星", "星石合成", "株式", "Café"] {
        p.add(Kind::Sensitive, word.into(), vec![]).unwrap();
    }
    let s = "甲星石合成，㍿，Cafe\u{301}";
    let hits = p.detect(s).hits;
    let found: Vec<_> = hits.iter().map(|h| &s[h.start..h.end]).collect();
    assert_eq!(found, ["星石合成", "Cafe\u{301}"]);
    // 残留扫描对展开后的兼容字符仍采取保守策略。
    assert!(matches!(p.mask_detected(s.as_bytes()), Err(Error::Residue)));
    assert_eq!(roundtrip(&mut p, "甲星石合成"), "甲[敏感词B]");
}

#[test]
fn escaped_literals_and_nfkc_variants_survive_vault_reopen() {
    let mut p = project();
    let input = "📎[公司A]、[原文1]、［人员Ａ］\r\n星屿样例有限公司 (hereinafter \"Sample Isle\")。Ｓample Isle。";
    let output = roundtrip(&mut p, input);
    assert!(output.starts_with("📎[原文1]、[原文2]、[原文3]\r\n[公司A]"));
    assert!(output.contains("[公司A英文名异体1]"));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("synthetic");
    let (v, key) = Vault::create(&dir, p, "synthetic-password".into()).unwrap();
    drop(v);
    let mut v = Vault::recover(&dir, key).unwrap();
    let p = v.project_mut();
    assert_eq!(roundtrip(p, input), output);
    p.retire(p.entities()[0].id).unwrap();
    assert_eq!(p.restore(output.as_bytes()).unwrap(), input.as_bytes());
}

#[test]
fn optional_plugin_cannot_override_or_publish() {
    struct Local(Vec<std::ops::Range<usize>>);
    impl GlinerMultiV21 for Local {
        fn suggest(&self, _: &str) -> Result<Vec<Suggestion>> {
            Ok(self
                .0
                .iter()
                .map(|r| Suggestion {
                    range: r.clone(),
                    kind: Kind::Person,
                })
                .collect())
        }
    }
    let s = "甲方，合成名，岚梦有限公司";
    let p = project();
    let r = p
        .detect_with_gliner(s, &Local(vec![0..6, 9..18, 21..s.len(), 9..s.len()]))
        .unwrap();
    assert_eq!(r.hits.len(), 2);
    assert!(r.hits[0].review && !r.hits[1].review);
    assert!(p.entities().is_empty());
    assert!(
        p.detect_with_gliner(s, &Local(vec![1..4, 3..usize::MAX]))
            .is_err()
    );
}

#[test]
fn structured_boundaries() {
    let s = "（2025）虚 01 民初 999 号，证券代码 ６８０００１，银行账号 9909000000000003，电话 0999-00000001，手机 19900000001，test@example.invalid。";
    let kinds: Vec<_> = ner::recognize(s).into_iter().map(|h| h.kind).collect();
    assert_eq!(
        kinds,
        ["case", "security", "account", "tel", "mobile", "email"]
    );
    assert!(ner::recognize("条款编号 680001，流水号 9909000000000003。甲方：待定。").is_empty());
}

#[derive(Deserialize)]
struct Document {
    id: String,
    text: String,
    gold: Vec<(usize, usize, String)>,
}

#[test]
fn exact_corpus_and_roundtrip() {
    let mut counts = [0usize; 6];
    for line in include_str!("../../../fixtures/eval/synthetic.jsonl").lines() {
        let d: Document = serde_json::from_str(line).unwrap();
        let mut p = project();
        let preview = p.detect(&d.text);
        let pred: Vec<_> = preview
            .hits
            .iter()
            .map(|h| (h.start, h.end, h.kind.to_owned()))
            .collect();
        assert_eq!(pred, d.gold, "{} 核对类型和原文 UTF-8 区间", d.id);
        counts[0] += 1;
        counts[1] += preview.hits.iter().filter(|h| h.review).count();
        p.register_detected(&d.text).unwrap();
        for (start, end, kind) in d.gold {
            counts[match kind.as_str() {
                "org" => 2,
                "person" => 3,
                "alias" => 4,
                _ => 5,
            }] += 1;
            if kind == "alias" {
                let term = &d.text[start..end];
                // 这批语料每篇有简称时，其唯一归属是首个以“公司”结尾的金标机构（生成器的变量 a）。
                let owner = preview
                    .hits
                    .iter()
                    .find(|h| h.kind == "org" && d.text[h.start..h.end].ends_with("公司"))
                    .unwrap();
                let e = p
                    .entities()
                    .iter()
                    .find(|e| e.aliases[0].original == d.text[owner.start..owner.end])
                    .unwrap();
                let alias = e.aliases.iter().find(|a| a.original == term).unwrap();
                assert_eq!(
                    alias.form,
                    if term.is_ascii() {
                        Form::English
                    } else {
                        Form::Short
                    }
                );
                assert_eq!(alias.confirmed, term.chars().count() > 2);
            }
        }
        // 仅在回归中模拟逐条确认，生产入口不会自动通过复核。
        let pending: Vec<_> = p
            .entities()
            .iter()
            .flat_map(|e| {
                e.aliases
                    .iter()
                    .filter(|a| !a.confirmed)
                    .map(|a| (e.id, a.original.clone()))
            })
            .collect();
        for (id, s) in pending {
            p.confirm(id, &s).unwrap();
        }
        let masked = p.mask_detected(d.text.as_bytes()).unwrap();
        p.check_residue(&masked).unwrap();
        assert_eq!(p.restore(&masked).unwrap(), d.text.as_bytes());
    }
    assert_eq!(counts, [200, 40, 446, 376, 133, 322]);
    println!("文书、短称待确认、机构、人名、简称、结构化标识 {counts:?}");
}

#[test]
fn suffixes_and_intro_words_keep_the_complete_legal_name() {
    for (prefix, full) in [
        ("", "澜屿创投有限公司"),
        ("甲方：", "和舟有限公司"),
        ("本合同由", "幻岛有限公司"),
        ("", "星屿零号示例公司"),
        ("与被上诉人", "澜屿银行股份有限公司西城分行云桥支行"),
        ("", "北溪投资合伙企业（有限合伙）"),
        ("", "北溪会计师事务所（特殊普通合伙）"),
        ("", "星桥资产管理计划"),
    ] {
        let text = format!("{prefix}{full}（以下简称“测试别称”）");
        let d = project().detect(&text);
        assert_eq!(d.bindings.len(), 1, "检查 {full} 的左边界和法定后缀");
        assert_eq!(&text[d.bindings[0].full.clone()], full);
    }
}

#[test]
fn old_and_new_tags_are_distinct_even_if_the_input_contains_both() {
    let mut p = project();
    roundtrip(&mut p, "星海合成有限公司（下称“星海样例”）");
    let s = "[公司A]、[公司A简称]、[公司B]、星海样例、星陆合成有限公司。";
    let masked = roundtrip(&mut p, s);
    assert_eq!(masked, "[原文1]、[原文2]、[原文3]、[公司A简称]、[公司B]。");
}

#[test]
fn separate_roles_without_splitting_english_company_names() {
    let mut p = project();
    let input = "澜岛合成有限公司（以下简称甲方，发行人）（英文名“Isle Sample Co., Ltd.”）。";
    assert_eq!(
        roundtrip(&mut p, input),
        "[公司A]（以下简称甲方，发行人）（英文名“[公司A英文名]”）。"
    );
    assert_eq!(
        p.entities()[0]
            .aliases
            .iter()
            .filter(|a| a.form == Form::Role)
            .count(),
        2
    );
    assert!(ner::recognize("占位数字 000000000000000000").is_empty());
}

#[test]
fn case_numbers_keep_original_bounds() {
    for number in [
        "（２０２４）最高法知民终８８号",
        "（2013）虚中民二终字第13号",
        "（2012）民一终字第76号",
        "(2022)虚0302执复21号",
        "（ 2021 ）虚 03 行赔终 79 号",
        "(2020)虚民辖监7号",
        "(2025)虚01刑医解2号",
        "(2025)虚01财保3号",
        "(2025)虚01破申4号",
        "(2025)虚01协外认5号",
    ] {
        let text = format!("📎案号：{number}。");
        let hits = ner::recognize(&text);
        assert_eq!(hits.len(), 1, "请补齐类型代字或修复区间冲突：{number}");
        assert_eq!(hits[0].kind, "case");
        assert_eq!(&text[hits[0].start..hits[0].end], number);
        assert!(!hits[0].review);
    }
    for text in [
        "（2024）虚政办发第17号",
        "（2024）虚01民初号",
        "（2024）虚01民初2",
        "（2024）虚01民初\n23号",
        "（2024）民初3号",
        "（2024）虚01合同第22号",
    ] {
        assert!(
            ner::recognize(text).iter().all(|h| h.kind != "case"),
            "请收紧案号边界：{text}"
        );
    }
}
