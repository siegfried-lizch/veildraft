use veildraft_core::{
    Error,
    document::{Options, Selection},
    model::{Kind, Project},
    ner::recognize,
};
fn check(text: &str, expected: &[(&str, &str)]) {
    let found: Vec<_> = recognize(text)
        .into_iter()
        .map(|h| (&text[h.start..h.end], h.kind))
        .collect();
    assert_eq!(found, expected, "请检查独立地区匹配与重叠优先级 {text}");
}

#[test]
fn region_boundaries() {
    check(
        "江苏省、广东省、上海市。",
        &[
            ("江苏省", "region"),
            ("广东省", "region"),
            ("上海市", "region"),
        ],
    );
    for short in ["彭水", "融水", "长白", "肃南", "陵水", "巴州"] {
        check(&format!("位于{short}。"), &[(short, "region")]);
    }
    check(
        "📎江苏省财政厅，苏州市投资集团有限公司。上海市浦东新区世纪大道100号。位于苏州市。",
        &[
            ("江苏省财政厅", "public"),
            ("苏州市投资集团有限公司", "org"),
            ("上海市浦东新区世纪大道100号", "address"),
            ("苏州市", "region"),
        ],
    );
    check(
        "位于重庆市，浙江省内城投平台。朝阳区一般公共预算收入。",
        &[
            ("重庆市", "region"),
            ("浙江省", "region"),
            ("朝阳区", "region"),
        ],
    );
    check(
        "江苏省南京市鼓楼区。",
        &[
            ("江苏省", "region"),
            ("南京市", "region"),
            ("鼓楼区", "region"),
        ],
    );
    for name in [
        "内蒙古",
        "西藏",
        "广西",
        "香港",
        "澳门",
        "台湾",
        "苏州",
        "延边州",
        "神农架",
        "昆山市",
        "浦东新区",
        "苏州工业园区",
        "合肥高新区",
        "深圳经济技术开发区",
        "长沙经开区",
        "青屿高新技术产业开发区",
        "上海自贸试验区",
        "福建自贸区",
        "雄安新区",
    ] {
        check(&format!("位于{name}。"), &[(name, "region")]);
    }
}

#[test]
fn homographs_and_person_rules() {
    check("阿里木到庭。", &[]);
    check("位于阿里。", &[("阿里", "region")]);
    check(
        "方案已于上月获批。金额已于上周核实。由金融负责。工程经理、资金总监。",
        &[],
    );
    for word in [
        "和平", "建设", "朝阳", "光明", "新华", "中山", "长安", "前进", "红旗", "幸福", "吉林",
        "海南",
    ] {
        check(word, &[]);
        check(&format!("位于{word}。"), &[(word, "region")]);
        check(&format!("{word}一般公共预算收入。"), &[(word, "region")]);
    }
    check(
        "和平解决、建设方案、朝阳产业、光明前景、新华字典、中山装。",
        &[],
    );
    check(
        "由项目负责。平方米已于2025年核实。项目经理负责融资。项目总投资约九亿元。",
        &[],
    );
}

#[test]
fn batch_only_and_restore() {
    let mut p = Project::new("合成".into()).unwrap();
    let raw = "📎位于江苏省，南京市，浙江省。江苏省。\r\n";
    let opts = Options {
        included_regions: ["江苏省".into(), "南京市".into()].into(),
        ..Default::default()
    };
    for _ in 0..2 {
        assert_eq!(
            p.text_mask_inline(raw, &Options::default(), true)
                .unwrap()
                .data,
            raw.as_bytes()
        );
        let out = p.text_mask_inline(raw, &opts, true).unwrap();
        assert_eq!(
            out.data,
            "📎位于[地区A]，[地区B]，浙江省。[地区A]。\r\n".as_bytes()
        );
        assert_eq!(p.restore(&out.data).unwrap(), raw.as_bytes());
        let changed = String::from_utf8(out.data)
            .unwrap()
            .replace("[地区A]", "【地区Ａ】");
        assert_eq!(
            p.text_restore_inline(&changed, Selection::default(), false)
                .unwrap()
                .data,
            raw.as_bytes()
        );
    }
    assert_eq!(p.entities().len(), 2);
    assert!(
        p.entities()
            .iter()
            .all(|e| e.kind == Kind::Region && !e.active)
    );
    let conflict = Options {
        excluded_originals: ["江苏省".into()].into(),
        ..opts
    };
    assert!(matches!(
        p.text_mask_inline(raw, &conflict, false),
        Err(Error::Conflict { .. })
    ));
}

#[test]
fn manual_region_is_also_opt_in() {
    let mut p = Project::new("合成".into()).unwrap();
    p.add(Kind::Region, "星棠市".into(), vec![]).unwrap();
    let text = "位于星棠市。";
    assert_eq!(
        p.text_mask_inline(text, &Options::default(), true)
            .unwrap()
            .data,
        text.as_bytes()
    );
    let opts = Options {
        included_regions: ["星棠市".into()].into(),
        ..Default::default()
    };
    assert_eq!(
        p.text_mask_inline(text, &opts, false).unwrap().data,
        "位于[地区A]。".as_bytes()
    );
}

#[test]
fn never_rewrite_region_inside_kept_institution() {
    let mut p = Project::new("合成".into()).unwrap();
    let text = "江苏省财政厅。位于江苏省。";
    assert_eq!(
        p.text_mask_inline(text, &Options::default(), true)
            .unwrap()
            .data,
        text.as_bytes()
    );
    let mut opts = Options {
        included_regions: ["江苏省".into()].into(),
        ..Default::default()
    };
    assert_eq!(
        p.text_mask_inline(text, &opts, true).unwrap().data,
        "江苏省财政厅。位于[地区A]。".as_bytes(),
        "保留机构的地区子串不应阻断独立地区替换"
    );
    opts.included_public.insert("江苏省财政厅".into());
    assert_eq!(
        p.text_mask_inline(text, &opts, true).unwrap().data,
        "[机构A]。位于[地区A]。".as_bytes()
    );
}

#[test]
fn dictionary_roundtrips_full_names_and_aliases_with_location_context() {
    let mut counts = [0; 3];
    let mut missed = vec![];
    for row in include_str!("../src/ner/regions.txt").lines() {
        let mut fields = row.split_whitespace();
        let level = match fields.next().unwrap() {
            "P" => 0,
            "C" => 1,
            "A" => 2,
            _ => panic!("未知区划级别"),
        };
        counts[level] += 1;
        for term in fields {
            let text = format!("位于{term}。");
            if !recognize(&text)
                .iter()
                .any(|h| h.kind == "region" && &text[h.start..h.end] == term)
            {
                missed.push(term);
            }
        }
    }
    assert_eq!(counts, [34, 333, 2844]);
    assert!(missed.is_empty(), "核对词表回切及嵌套优先级 {missed:?}");
}

#[test]
fn whitelisting_does_not_expose_inner_names() {
    let mut p = Project::new("合成".into()).unwrap();
    let mut rules = veildraft_core::model::GlobalRules::default();
    rules.allow.insert("江苏省财政厅".into());
    p.apply_rules(&rules).unwrap();
    assert!(p.detect("江苏省财政厅").hits.is_empty());
    check("项目位于苏州工业园区。", &[("苏州工业园区", "region")]);
    check("在建设项目中，采用和平解决方案。", &[]);
}
