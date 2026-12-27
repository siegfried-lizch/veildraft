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

#[test]
fn equity_fields_require_names_and_leave_ambiguous_control_for_review() {
    let text = "签字律师：林若弦；自然人股东：顾云澈。实际控制人：江栖禾。";
    check(
        text,
        &[
            ("林若弦", "person"),
            ("顾云澈", "person"),
            ("江栖禾", "person"),
        ],
    );
    assert!(recognize(text)[2].review);
    for text in [
        "保荐代表人：高质量。",
        "签字会计师：董事会。",
        "实际控制人：待确认。",
        "保荐代表人：林若弦未签字。",
        "股东：顾云澈。",
        "未指定签字律师：林若弦。",
        "发行人：某地城投集团。",
        "发行人：地方建设投资集团（以下简称“地方城投”）。",
        "发行人：星涧城市建设投资集团（以下简称“另一城投”）。",
    ] {
        check(text, &[]);
    }
}

#[test]
fn explicit_aliases_do_not_override_public_or_bind_a_collection() {
    let p = Project::new("合成释义".into()).unwrap();
    for text in [
        "岚涧智能科技有限公司（下文简称“中国证监会”）。中国证监会。",
        "岚涧智能科技有限公司（以下称“国务院”）。国务院。",
        "岚涧智能科技有限公司（以下简称“岚涧科技”（又称“上交所”））。上交所。",
        "岚涧智能科技有限公司（以下合称“岚涧科技”）。岚涧科技。",
    ] {
        let d = p.detect(text);
        assert!(
            d.bindings
                .iter()
                .all(|b| &text[b.alias.clone()] == "岚涧科技" && text.contains("又称"))
        );
        for h in &d.hits {
            if matches!(&text[h.start..h.end], "中国证监会" | "国务院" | "上交所") {
                assert_eq!(h.kind, "public");
            }
        }
    }
    let text = "标的公司：岚涧智能科技（下文简称“岚涧科技”）。岚涧科技。";
    check(
        text,
        &[
            ("岚涧智能科技", "org"),
            ("岚涧科技", "alias"),
            ("岚涧科技", "alias"),
        ],
    );
}

#[test]
fn quoted_private_names_survive_roundtrip() {
    for (text, masked, kept) in [
        (
            "星涧证券股份有限公司（下文简称“星涧证券”）。星涧证券拟承销。",
            "星涧证券",
            "拟承销。",
        ),
        (
            "星涧市栖桥律师事务所（下文简称“栖桥所”）。栖桥所签字。",
            "栖桥所",
            "签字。",
        ),
        (
            "发行人：雾涧城市建设投资集团（以下简称“雾涧城投”（简称“雾涧投”））。雾涧城投和雾涧投发行债券。",
            "雾涧",
            "发行债券。",
        ),
    ] {
        let mut p = Project::new("合成回传".into()).unwrap();
        let out = p.text_mask_inline(text, &Options::default(), true).unwrap();
        let visible = std::str::from_utf8(&out.data).unwrap();
        assert!(
            !visible.contains(masked) && visible.contains(kept),
            "{visible}"
        );
        assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
    }
}

#[test]
fn headers_and_pronouns_are_not_signatories() {
    for text in [
        "自然人股东\t金额数",
        "保荐代表人\t任职期",
        "自然人股东：任一方。",
        "签字律师：任一方。",
    ] {
        check(text, &[]);
    }
}

#[test]
fn new_definitions_reject_generic_subjects() {
    for lead in ["以下称", "下文简称"] {
        for word in ["上市公司", "监管机构", "项目公司", "本次发行", "公共数据"]
        {
            let text = format!("星涧投资有限公司（{lead}“{word}”）。{word}。");
            let mut p = Project::new("合成定义".into()).unwrap();
            assert!(p.detect(&text).bindings.is_empty(), "{text}");
            let out = p
                .text_mask_inline(&text, &Options::default(), true)
                .unwrap();
            assert_eq!(
                std::str::from_utf8(&out.data)
                    .unwrap()
                    .matches(word)
                    .count(),
                2,
                "{text}"
            );
        }
    }
    check(
        "标的公司：公共数据智能科技（以下简称“公共数据”）。公共数据。",
        &[],
    );
}

#[test]
fn regional_company_shorthands_are_whole_and_reversible() {
    for suffix in "集团 控股 实业 资本 资产 信托 租赁 保理 财险 寿险 城投 产投 产控 交投 建投 城建 国投 发投 旅投 水投 农投 科投 金控 港务 交控 轨交 水务 城发 产发 高新投 药业 医药 科技 电子 能源 电力 钢铁 化工 建材 置业 地产 航空 物流 环保 生物 光电 半导体 新材 智造 食品 酒业 乳业".split_whitespace() {
        let name = format!("临川星屿{suffix}");
        check(&name, &[(&name, "org")]);
        let mut p = Project::new("合成".into()).unwrap();
        p.register_detected(&name).unwrap();
        let out = p.text_mask_inline(&name, &Options::default(), true).unwrap();
        assert_eq!(out.data, "[公司A]".as_bytes(), "{name}");
        assert_eq!(p.restore(&out.data).unwrap(), name.as_bytes());
    }
    for name in [
        "云海港口集团",
        "青江星屿控股",
        "东洲高新产控",
        "南城城投",
        "临川瑞信药业",
        "江苏XX控股",
        "泰州星屿科技集团",
        "盐城市霁岚星海云帆产投",
    ] {
        check(&format!("由{name}签署。"), &[(name, "org")]);
    }
    check(
        "南城城投与东洲产投。",
        &[("南城城投", "org"), ("东洲产投", "org")],
    );
    check(
        "南城城投为东洲产投提供担保。",
        &[("南城城投", "org"), ("东洲产投", "org")],
    );
    let nested = "霁云帆科技有限公司（以下简称“霁云帆”）。江苏霁云帆控股。";
    let mut project = Project::new("合成".into()).unwrap();
    let masked = project
        .text_mask_inline(nested, &Options::default(), true)
        .unwrap();
    assert!(String::from_utf8_lossy(&masked.data).ends_with("。[公司B]。"));
    assert_eq!(project.restore(&masked.data).unwrap(), nested.as_bytes());
    let text =
        "江苏、盐城、泰州、连云港。江苏星屿控股、盐城霁岚产控、泰州星屿药业、连云港霁岚港口集团。";
    let mut p = Project::new("合成".into()).unwrap();
    let opts = Options {
        included_regions: ["江苏", "盐城", "泰州", "连云港"].map(String::from).into(),
        ..Default::default()
    };
    let out = p.text_mask_inline(text, &opts, true).unwrap();
    assert_eq!(
        out.data,
        "[地区A]、[地区B]、[地区C]、[地区D]。[公司A]、[公司B]、[公司C]、[公司D]。".as_bytes()
    );
    assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
}

#[test]
fn regional_shorthands_do_not_consume_public_or_generic_words() {
    for suffix in [
        "委员会",
        "管理局",
        "人民政府",
        "财政局",
        "法院",
        "检察院",
        "协会",
        "大学",
        "医院",
        "发改委",
        "行业协会",
        "监督管理委员会",
        " 大学",
        " 管理局",
    ] {
        let text = format!("临川星屿科技{suffix}");
        let mut p = Project::new("合成".into()).unwrap();
        assert_eq!(
            p.text_mask_inline(&text, &Options::default(), true)
                .unwrap()
                .data,
            text.as_bytes(),
            "{text}"
        );
    }
    for text in [
        "全省城投",
        "全市港口",
        "某省经济",
        "某市辖区",
        "某省内",
        "地方国企",
        "江苏经济",
        "全省港口集团",
        "省内企业控股",
        "江苏省内城投平台",
        "江苏城投债",
        "浙江各地城投",
        "江苏省国有资产监督管理委员会",
        "江苏省财政局与当地城投",
        "盐城水务管理局",
        "南城城建局",
        "江苏省属国有企业集团",
    ] {
        assert!(!recognize(text).iter().any(|h| h.kind == "org"), "{text}");
    }
}

#[test]
fn regional_policy_sentences_are_not_issuers() {
    for text in [
        "盐城市大力发展新能源，推动产业升级。",
        "近年来，江苏重点发展物流、化工等产业。",
        "泰州市着力推进城建，完善基础设施。",
        "广东积极布局半导体",
        "江苏统筹推进城建",
        "安徽深化改革国投",
        "江苏省级平台控股",
        "江苏南部城市集团",
        "四川盛产酒业",
        "苏州传统丝绸食品",
        "江苏2023年城投",
        "江苏2023城投",
        "江苏年度城投",
        "广东加快培育电子",
        "临川霁岚星屿帆药业",
        "临川AB药业",
        "盐城市霁药业",
        "江苏省级城投",
    ] {
        assert!(!recognize(text).iter().any(|h| h.kind == "org"), "{text}");
        let mut project = Project::new("合成".into()).unwrap();
        let masked = project
            .text_mask_inline(text, &Options::default(), true)
            .unwrap();
        assert_eq!(masked.data, text.as_bytes(), "{text}");
    }
}

#[test]
fn regional_issuers_end_before_litigation_and_business_terms() {
    let text = "原告临川瑞信药业诉称，被告东洲高新产控答辩。";
    check(text, &[("临川瑞信药业", "org"), ("东洲高新产控", "org")]);
    let mut project = Project::new("合成".into()).unwrap();
    let masked = project
        .text_mask_inline(text, &Options::default(), true)
        .unwrap();
    assert_eq!(masked.data, "原告[公司A]诉称，被告[公司B]答辩。".as_bytes());
    assert_eq!(project.restore(&masked.data).unwrap(), text.as_bytes());
    for tail in ["认为", "主张", "负责人", "公司", "称", "指出", "表示"] {
        check(
            &format!("盐城市霁岚星屿药业{tail}。"),
            &[("盐城市霁岚星屿药业", "org")],
        );
    }
}
