use veildraft_core::{document::Options, model::Project, ner::recognize};

fn check(text: &str, expected: &[(&str, &str)]) {
    let hits = recognize(text);
    let words: Vec<_> = hits
        .iter()
        .map(|h| (&text[h.start..h.end], h.kind))
        .collect();
    assert_eq!(
        words, expected,
        "{text}：请检查左截断、续词与泛指守卫，不可按段尾采纳弱后缀"
    );
}

#[test]
fn generic_suffixes_and_adversarial_sentences() {
    for text in [
        "支撑区域科创投",
        "若本次划转事项需要国投公司",
        "若本次划转事项需要国投公司出具书面同意。",
        "进一步支撑区域科创投资体系建设，促进区域科创投早投小",
        "支持有条件的国有企业设立专业化创投基金",
        "如果未来合作银行提出追加担保要求。",
        "各商业银行应当审慎设立政府引导基金和天使投资公司",
        "该公司成立于 2015 年。",
    ] {
        check(text, &[]);
    }
    check(
        "本期债券主承销商为海岚证券股份有限公司",
        &[("海岚证券股份有限公司", "org")],
    );
    check(
        "拟将东江市城建投资集团有限公司持有的股权划转。",
        &[("东江市城建投资集团有限公司", "org")],
    );
    check(
        "同意向青禾银行股份有限公司滨江支行申请授信",
        &[("青禾银行股份有限公司滨江支行", "org")],
    );
    check(
        "会议由周明远主持，王静、刘海峰列席，会议纪要由陈思琪整理",
        &[
            ("周明远", "person"),
            ("王静", "person"),
            ("刘海峰", "person"),
            ("陈思琪", "person"),
        ],
    );
    check(
        "星澜创投已于 2025 年完成对青峰医药的 A 轮投资",
        &[("星澜创投", "org"), ("青峰医药", "org")],
    );
    check(
        "根据中国人民银行和上海证券交易所的相关规定",
        &[("中国人民银行", "public"), ("上海证券交易所", "public")],
    );
    check(
        "甲方：澄湖新材料科技有限公司／法定代表人：赵一鸣",
        &[("澄湖新材料科技有限公司", "org"), ("赵一鸣", "person")],
    );
}

#[test]
fn retired_candidate_must_not_return() {
    let mut p = Project::new("合成".into()).unwrap();
    let s = "桐梦有限公司";
    p.register_detected(s).unwrap();
    p.retire(p.entities()[0].id).unwrap();
    let out = p.text_mask_inline(s, &Options::default(), true).unwrap();
    assert_eq!(out.data, s.as_bytes(), "请在二次登记前排除已停用词条");
}

#[test]
fn title_and_public_policy_roundtrip() {
    let mut p = Project::new("合成".into()).unwrap();
    let s = "王总、李律师、张经理、欧阳律师。雾笺市国资委、雾笺市中级人民法院、中国人民银行、上海证券交易所、证监会。";
    let expected = "[人员A]、[人员B]、[人员C]、[人员D]。雾笺市国资委、雾笺市中级人民法院、中国人民银行、上海证券交易所、证监会。";
    p.register_detected(s).unwrap();
    let out = p.text_mask_inline(s, &Options::default(), true).unwrap();
    assert_eq!(
        String::from_utf8(out.data).unwrap(),
        expected,
        "公共机构默认保留，单姓和复姓加称谓须整体登记"
    );
    let opts = Options {
        included_public: ["雾笺市国资委".into()].into(),
        ..Default::default()
    };
    let out = p.text_mask_inline(s, &opts, true).unwrap();
    assert_eq!(
        String::from_utf8(out.data.clone()).unwrap(),
        expected.replace("雾笺市国资委", "[机构A]"),
        "仅替换显式选中的机构"
    );
    assert_eq!(p.restore(&out.data).unwrap(), s.as_bytes());
    assert_eq!(
        p.text_mask_inline(s, &Options::default(), false)
            .unwrap()
            .data,
        expected.as_bytes(),
        "公共机构本批勾选不能改掉下一批默认值"
    );
    assert_eq!(
        p.text_mask_inline(s, &opts, true).unwrap().data,
        out.data,
        "再次勾选公共机构须复用原代号"
    );
    check(
        "王总和李律师、张经理",
        &[
            ("王总", "person"),
            ("李律师", "person"),
            ("张经理", "person"),
        ],
    );
    check(
        "各地法院、有关部门、交易所应建立制度。《中国人民银行法》",
        &[],
    );
    check(
        "周明远经理、王静律师",
        &[("周明远", "person"), ("王静", "person")],
    );
}

#[test]
fn exclusion_is_batch_local_for_new_and_existing_terms() {
    use veildraft_core::document::{Format, Input, Policy};
    for existing in [false, true] {
        let mut p = Project::new("合成".into()).unwrap();
        let word = "雾笺智造有限公司";
        let text = "雾笺智造有限公司，王总。雾笺智造有限公司。";
        if existing {
            p.register_detected(text).unwrap();
        }
        let policy = Policy::default();
        let files = [
            Input {
                data: text.as_bytes(),
                format: Format::Txt,
                policy: &policy,
            },
            Input {
                data: word.as_bytes(),
                format: Format::Md,
                policy: &policy,
            },
        ];
        let opts = Options {
            excluded_originals: [word.into()].into(),
            ..Default::default()
        };
        let preview = p.doc_preview_mask(&files, &opts).unwrap();
        assert_eq!(
            preview.files[0].data,
            text.replace("王总", "[人员A]").as_bytes(),
            "预览应只替换仍勾选的其他词"
        );
        let out = preview.commit(&mut p).unwrap();
        assert_eq!(
            out.files[1].data,
            word.as_bytes(),
            "请在每个文件二次登记前排除本批取消的原文"
        );
        assert_eq!(out.files[1].diff[0].count, 0);
        assert_eq!(p.entities().len(), if existing { 2 } else { 1 });
        assert!(p.rules().allow.is_empty());
        assert_eq!(
            p.text_mask_inline(word, &Options::default(), true)
                .unwrap()
                .data,
            "[公司A]".as_bytes(),
            "本批放行不能污染下批或项目词表"
        );
    }
}

#[test]
fn exclusions_cover_definition_bindings_but_never_blocklist() {
    use veildraft_core::model::GlobalRules;
    let mut p = Project::new("合成".into()).unwrap();
    let s = "雾笺智造有限公司（以下简称“雾笺”）。雾笺签收。";
    let opts = Options {
        excluded_originals: ["雾笺".into()].into(),
        ..Default::default()
    };
    let out = p.text_mask_inline(s, &opts, true).unwrap();
    assert_eq!(
        out.data,
        "[公司A]（以下简称“雾笺”）。雾笺签收。".as_bytes(),
        "已取消简称不得由定义绑定再次登记"
    );
    assert_eq!(p.entities()[0].aliases.len(), 1);
    p.apply_rules(&GlobalRules {
        block: ["雾笺".into()].into(),
        ..Default::default()
    })
    .unwrap();
    assert!(
        p.text_mask_inline("雾笺", &opts, true).is_err(),
        "本批放行不允许越过强制替换词表"
    );
    assert_eq!(p.batches().len(), 1);
}

#[test]
fn generic_and_continuation_guards() {
    for text in [
        "合作银行已于上月答复。商业银行、平台公司、标的公司。",
        "专业化创投已于上月启动。",
        "雾笺创投资、雾笺创投基金、雾笺创投机构、雾笺创投体系。",
        "雾笺银行业、雾笺银行卡、雾笺银行账户。",
        "若本次划转事项需要国投公司\n",
        "附件：合作银行",
    ] {
        check(text, &[]);
    }
    check(
        "雾笺国有投资有限公司（下称‘国投公司’）。国投公司。",
        &[
            ("雾笺国有投资有限公司", "org"),
            ("国投公司", "alias"),
            ("国投公司", "alias"),
        ],
    );
}

#[test]
fn all_e1_styles_guard_against_overreach_and_truncation() {
    use std::collections::BTreeSet;
    let mut styles = BTreeSet::new();
    for line in include_str!("../../../fixtures/eval/e1.jsonl").lines() {
        let doc: serde_json::Value = serde_json::from_str(line).unwrap();
        styles.insert(doc["kind"].to_string());
        let text = doc["text"].as_str().unwrap();
        for h in recognize(text)
            .iter()
            .filter(|h| matches!(h.kind, "org" | "public" | "alias"))
        {
            for span in doc["guards"]
                .as_array()
                .unwrap()
                .iter()
                .chain(doc["gold"].as_array().unwrap())
            {
                let a = span[0].as_u64().unwrap() as usize;
                let b = span[1].as_u64().unwrap() as usize;
                let overlap = h.start < b && a < h.end;
                let bad = match span[2].as_str().unwrap() {
                    "swallow" => overlap,
                    "cut" => (a < h.start && h.start < b) || (a < h.end && h.end < b),
                    "org" | "alias" | "public" => overlap && (h.start, h.end) != (a, b),
                    _ => false,
                };
                assert!(
                    !bad,
                    "{}：请修复机构锚点的词性左截断或续词守卫，错误区间 {}..{}",
                    doc["id"], h.start, h.end
                );
            }
        }
    }
    assert!(styles.len() >= 12, "请恢复全套 E1 对抗文体");
}

#[test]
fn model_must_respect_graphemes_project_and_rule_spans() {
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Suggestion},
    };
    struct Local(Vec<std::ops::Range<usize>>);
    impl EntityModel for Local {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            Ok(self
                .0
                .iter()
                .map(|span| Suggestion {
                    range: span.clone(),
                    kind: Kind::Person,
                })
                .collect())
        }
    }
    let p = Project::new("合成".into()).unwrap();
    let s = "证监会。霁晓。";
    let result = p.detect_with_model(s, &Local(vec![0..9, 12..18])).unwrap();
    assert_eq!(result.hits[0].kind, "public");
    assert!(result.hits[1].review);
    assert!(
        p.detect_with_model("e\u{301}", &Local(std::iter::once(0..1).collect()))
            .is_err(),
        "模型不得切断组合字素"
    );
    check(
        "联系人：王静经理。请将授权交赵清和核验。",
        &[("王静", "person"), ("赵清和", "person")],
    );
    check(
        "雾笺市国资委（下称“19900000001”）。",
        &[("雾笺市国资委", "public"), ("19900000001", "mobile")],
    );
    check(
        "雾笺市国资委（下称“雾资委”）。雾资委。",
        &[
            ("雾笺市国资委", "public"),
            ("雾资委", "public"),
            ("雾资委", "public"),
        ],
    );
}
