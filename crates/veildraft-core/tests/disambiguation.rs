use veildraft_core::{
    document::{Format, Input, MaskPlan, Options, PlanEdit, Policy, view},
    model::{Form, GlobalRules, Kind, Project},
    ner::recognize,
};

fn new_project() -> Project {
    Project::new("合成消歧".into()).unwrap()
}
fn broker() -> Project {
    let mut p = new_project();
    p.add(
        Kind::Company,
        "星涧投资股份有限公司".into(),
        vec![(Form::Short, "上海证券".into())],
    )
    .unwrap();
    p
}
fn roundtrip(p: &mut Project, text: &str, opts: &Options, want: &str) {
    let preview = p.text_mask_inline(text, opts, false).unwrap();
    let out = p.text_mask_inline(text, opts, true).unwrap();
    assert_eq!(out.data, preview.data);
    assert_eq!(std::str::from_utf8(&out.data).unwrap(), want);
    assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
    assert!(
        p.doc_scan_residue(Format::Txt, &out.data)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn ipo_definition_and_registered_acronym_only_protect_actual_exchange() {
    let text = "上海证券股份有限公司（以下简称“上海证券”）。上海证券向上海证券交易所报送材料。";
    roundtrip(
        &mut new_project(),
        text,
        &Options::default(),
        "[公司A]（以下简称“[公司A简称]”）。[公司A简称]向上海证券交易所报送材料。",
    );
    let mut p = broker();
    let raw = "上海证券。上海证券交易所。上海证券交易所需材料。上海证券\n交易所：上交所。";
    let want =
        "[公司A简称]。上海证券交易所。[公司A简称]交易所需材料。[公司A简称]\n交易所：上交所。";
    roundtrip(&mut p, raw, &Options::default(), want);
    let raw = "上海证券交易所。上海证券。";
    let opts = Options {
        included_public: ["上海证券交易所".into()].into(),
        ..Default::default()
    };
    roundtrip(&mut p, raw, &opts, "[机构A]。[公司A简称]。");
    assert_eq!(
        p.mask(raw.as_bytes()).unwrap(),
        "上海证券交易所。[公司A简称]。".as_bytes()
    );
    assert!(p.check_residue("上海证券交易所".as_bytes()).is_ok());
    assert!(p.check_residue(raw.as_bytes()).is_err());
    let hits = p.doc_scan_residue(Format::Txt, raw.as_bytes()).unwrap();
    assert_eq!(hits.iter().map(|h| h.count).sum::<usize>(), 1);
}

#[test]
fn mandatory_and_unrelated_private_terms_are_never_exempt() {
    let mut p = broker();
    p.apply_rules(&GlobalRules {
        block: ["上海证券".into()].into(),
        ..Default::default()
    })
    .unwrap();
    roundtrip(
        &mut p,
        "上海证券交易所。",
        &Options::default(),
        "[公司A简称]交易所。",
    );
    assert!(p.check_residue("上海证券交易所".as_bytes()).is_err());
    let mut p = new_project();
    p.add(
        Kind::Company,
        "星涧资本有限公司".into(),
        vec![(Form::Short, "星涧证券".into())],
    )
    .unwrap();
    roundtrip(
        &mut p,
        "星涧证券交易所需材料。星涧证券交易所。",
        &Options::default(),
        "[公司A简称]交易所需材料。[公司A简称]交易所。",
    );
}

#[test]
fn regional_institutions_and_unregistered_issuers_are_distinct() {
    let names = [
        "南京",
        "苏州",
        "江苏",
        "江苏省",
        "连云港",
        "武汉",
        "北京",
        "上海",
        "杭州",
        "深圳",
    ];
    let mut p = new_project();
    let mut opts = Options::default();
    for name in names {
        p.add(Kind::Region, name.into(), vec![]).unwrap();
        opts.included_regions.insert(name.into());
    }
    roundtrip(
        &mut p,
        "南京大学、苏州银行、江苏省人民医院、武汉理工大学、北京大学第一医院、上海交通大学医学院附属瑞金医院、杭州师范大学、深圳市儿童医院。连云港港口集团。南京聚焦电子产业，江苏多家城投表示。",
        &opts,
        "南京大学、苏州银行、江苏省人民医院、武汉理工大学、北京大学第一医院、上海交通大学医学院附属瑞金医院、杭州师范大学、深圳市儿童医院。[地区E]港口集团。[地区A]聚焦电子产业，[地区C]多家城投表示。",
    );
    roundtrip(
        &mut p,
        "南京推动大学建设，苏州支持商业银行发展，江苏省推进医院改革。",
        &opts,
        "[地区A]推动大学建设，[地区B]支持商业银行发展，[地区D]推进医院改革。",
    );
}

#[test]
fn public_administration_ipo_debt_litigation_and_accounting_fields() {
    for label in [
        "经办人",
        "保荐代表人",
        "实际控制人",
        "原告",
        "复核人",
        "签字会计师",
    ] {
        for colon in ["：", ": "] {
            for word in [
                "高管团",
                "高管团队",
                "高新区",
                "高管层",
                "开发区",
                "经开区",
                "高质量",
            ] {
                let raw = format!("{label}{colon}{word}。");
                assert!(!recognize(&raw).iter().any(|h| h.kind == "person"), "{raw}");
            }
            for name in ["高云舟", "欧阳若溪"] {
                let raw = format!("{label}{colon}{name}。");
                assert!(
                    recognize(&raw)
                        .iter()
                        .any(|h| h.kind == "person" && &raw[h.start..h.end] == name),
                    "{raw}"
                );
            }
        }
    }
}

#[test]
fn region_samples_match_short_only_export_and_view() {
    let text = "江苏、江苏省。江苏省内。江苏省人民医院。江苏省财政厅。";
    let mut p = new_project();
    let input = Input {
        format: Format::Txt,
        data: text.as_bytes(),
        policy: &Policy::default(),
    };
    let ins = p.doc_inspect_files(&[input]).pop().unwrap().unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    plan.include(ins.file, &ins.fragments).unwrap();
    for (word, on) in [("江苏", true), ("江苏省", false)] {
        plan.edit(plan.version(), PlanEdit::Toggle(word.into(), on))
            .unwrap();
    }
    let ranges = plan.region_context("江苏").unwrap();
    assert_eq!(ranges(text).len(), 3);
    let terms: Vec<_> = plan
        .occurrences
        .iter()
        .map(|o| view::Term {
            original: o.word.clone(),
            tag: plan.tag(&o.word),
            state: if plan.selected(&o.word) {
                view::State::WillMask
            } else {
                view::State::PublicKept
            },
        })
        .collect();
    let page = view::scan_page(
        ins.fragments
            .iter()
            .map(|f| (f.location.as_str(), f.text.as_str())),
        ins.file,
        &plan,
        &terms,
        None,
        view::Request::default(),
    )
    .unwrap();
    assert_eq!(
        page.blocks[0]
            .highlights
            .iter()
            .filter(|h| h.state == view::State::WillMask && h.original == "江苏")
            .count(),
        3
    );
    let out = plan
        .preview(&p, &[input], &Options::default())
        .unwrap()
        .commit(&mut p)
        .unwrap();
    assert_eq!(
        std::str::from_utf8(&out.files[0].data).unwrap(),
        "[地区A]、[地区A]省。[地区A]省内。江苏省人民医院。江苏省财政厅。"
    );
    assert_eq!(p.restore(&out.files[0].data).unwrap(), text.as_bytes());
}

#[test]
fn synthetic_office_corpus_checks_complete_outputs() {
    let mut domains = std::collections::BTreeSet::new();
    for line in include_str!("../../../fixtures/eval/office-disambiguation.jsonl").lines() {
        let (domain, text, want): (String, String, String) = serde_json::from_str(line).unwrap();
        domains.insert(domain);
        let mut p = broker();
        let mut opts = Options::default();
        for place in ["南京", "苏州", "江苏省", "连云港"] {
            p.add(Kind::Region, place.into(), vec![]).unwrap();
            opts.included_regions.insert(place.into());
        }
        roundtrip(&mut p, &text, &opts, &want);
    }
    for name in ["公文", "IPO", "发债", "诉讼", "财会"] {
        assert!(domains.contains(name));
    }
}

#[test]
fn manual_market_name_roundtrips_without_becoming_a_global_exception() {
    for (short, full) in [
        ("上海证券", "上海证券交易所"),
        ("深圳证券", "深圳证券交易所"),
        ("北京证券", "北京证券交易所"),
        ("上海期货", "上海期货交易所"),
        ("中国银行", "中国银行保险监督管理委员会"),
    ] {
        let mut p = new_project();
        p.add(Kind::Company, short.into(), vec![]).unwrap();
        let text = format!("📎{full}。{short}签收。{full}。");
        let plan = MaskPlan::new(&p).unwrap();
        let intervals = plan.term_context(short).unwrap()(&text);
        assert_eq!(intervals.len(), 1);
        assert!(text[intervals[0].start..].starts_with(&format!("{short}签收")));
        roundtrip(
            &mut p,
            &text,
            &Options::default(),
            &format!("📎{full}。[公司A]签收。{full}。"),
        );
    }
}

#[test]
fn alias_checks_are_encoding_and_position_specific() {
    for little in [true, false] {
        let raw = "上海证券交易所。上海证券。";
        let encode = |s: &str| {
            std::iter::once(0xfeff)
                .chain(s.encode_utf16())
                .flat_map(|u| {
                    if little {
                        u.to_le_bytes()
                    } else {
                        u.to_be_bytes()
                    }
                })
                .collect::<Vec<_>>()
        };
        let data = encode(raw);
        let mut p = broker();
        let src = Input {
            format: Format::Txt,
            data: &data,
            policy: &Policy::default(),
        };
        let out = p
            .doc_export_masked(&[src], &Options::default())
            .unwrap()
            .files
            .remove(0);
        assert_eq!(out.data, encode("上海证券交易所。[公司A简称]。"));
        assert_eq!(
            p.doc_save_restored(
                Input {
                    data: &out.data,
                    ..src
                },
                Default::default()
            )
            .unwrap()
            .data,
            data
        );
        assert!(!p.doc_scan_residue(Format::Txt, &data).unwrap().is_empty());
    }
}

#[test]
fn public_lookalikes_do_not_override_explicit_sensitive_text() {
    let mut p = new_project();
    p.add(Kind::Sensitive, "上海证券".into(), vec![]).unwrap();
    roundtrip(
        &mut p,
        "上海证券交易所。",
        &Options::default(),
        "[敏感词A]交易所。",
    );
}

#[test]
fn registered_region_guards_also_apply_to_plain_text_and_respect_explicit_blocks() {
    let mut p = new_project();
    p.add(Kind::Region, "南京".into(), vec![]).unwrap();
    let text = "南京大学生命科学学院。南京医科大学。南京市第一人民医院。南京农村商业银行。南京大学生就业。南京银行业。南京。";
    let want = "南京大学生命科学学院。南京医科大学。南京市第一人民医院。南京农村商业银行。[地区A]大学生就业。[地区A]银行业。[地区A]。";
    let masked = p.mask(text.as_bytes()).unwrap();
    assert_eq!(masked, want.as_bytes());
    p.check_residue(&masked).unwrap();
    assert!(p.check_residue(text.as_bytes()).is_err());
    assert_eq!(p.restore(&masked).unwrap(), text.as_bytes());
    p.apply_rules(&GlobalRules {
        block: ["南京".into()].into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        p.mask("南京大学".as_bytes()).unwrap(),
        "[地区A]大学".as_bytes()
    );
}

#[test]
fn selected_regions_in_roads_and_generic_institutions_are_not_exempt() {
    for (place, phrase, want, count) in [
        (
            "海淀区",
            "公司位于北京市海淀区，海淀区学院路沿线有三处物业。",
            "公司位于北京市[地区A]，[地区A]学院路沿线有三处物业。",
            2,
        ),
        ("温州", "温州学院中路", "[地区A]学院中路", 1),
        ("杭州", "杭州学院二路", "[地区A]学院二路", 1),
        ("杭州", "杭州学院支路", "[地区A]学院支路", 1),
        ("上海", "上海大学一路", "[地区A]大学一路", 1),
        ("厦门", "厦门大学环路", "[地区A]大学环路", 1),
        ("苏州", "苏州医院前街", "[地区A]医院前街", 1),
        ("苏州", "苏州医院后巷", "[地区A]医院后巷", 1),
        ("北京", "北京学院桥", "[地区A]学院桥", 1),
        ("杭州", "杭州学院新村", "[地区A]学院新村", 1),
        ("杭州", "杭州学院 路", "[地区A]学院 路", 1),
        ("杭州", "杭州学院\n路", "[地区A]学院\n路", 1),
        ("杭州", "杭州学院外环2路", "[地区A]学院外环2路", 1),
        ("广州", "广州大学城", "[地区A]大学城", 1),
        ("杭州", "杭州学院路", "[地区A]学院路", 1),
        ("上海", "上海大学路", "[地区A]大学路", 1),
        ("苏州", "苏州医院路", "[地区A]医院路", 1),
        (
            "苏州",
            "苏州银行街、苏州医院大道、苏州大学巷、苏州学院站",
            "[地区A]银行街、[地区A]医院大道、[地区A]大学巷、[地区A]学院站",
            4,
        ),
        (
            "江苏省",
            "江苏省医院由项目组跟进",
            "[地区A]医院由项目组跟进",
            1,
        ),
        ("武汉市", "武汉市医院门诊楼", "[地区A]医院门诊楼", 1),
        ("南京市", "南京市大学出资", "[地区A]大学出资", 1),
        ("海淀区", "海淀区学院", "[地区A]学院", 1),
        ("长兴县", "长兴县银行", "[地区A]银行", 1),
        ("北京", "北京大学第一医院", "北京大学第一医院", 0),
        ("上海", "上海交通大学", "上海交通大学", 0),
        ("南京", "南京大学", "南京大学", 0),
        ("苏州", "苏州银行", "苏州银行", 0),
        ("江苏省", "江苏省人民医院", "江苏省人民医院", 0),
        ("武汉市", "武汉市第一医院", "武汉市第一医院", 0),
        ("南京市", "南京市附属医院", "南京市附属医院", 0),
    ] {
        let mut p = new_project();
        p.add(Kind::Region, place.into(), vec![]).unwrap();
        let opts = Options {
            included_regions: [place.into()].into(),
            ..Default::default()
        };
        let leaks = p.doc_scan_residue(Format::Txt, phrase.as_bytes()).unwrap();
        assert_eq!(
            leaks
                .iter()
                .filter(|h| h.original == place)
                .map(|h| h.count)
                .sum::<usize>(),
            count,
            "{phrase}"
        );
        assert_eq!(
            p.check_residue(phrase.as_bytes()).is_err(),
            count > 0,
            "{phrase}"
        );
        roundtrip(&mut p, phrase, &opts, want);
        assert!(p.check_residue(want.as_bytes()).is_ok(), "{phrase}");
    }
}
