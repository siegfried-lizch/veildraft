//! 仅合成数据。保护已写入的代号、原文 UTF-8 区间与独立数值策略。
use veildraft_core::{
    document::*,
    model::{AmountMode, Form, Kind, Project},
};

fn project() -> Project {
    let mut p = Project::new("合成混排".into()).unwrap();
    p.add(
        Kind::Company,
        "合成青屿示例有限公司".into(),
        vec![
            (Form::Short, "青屿示例".into()),
            (Form::Short, "虚构青屿".into()),
        ],
    )
    .unwrap();
    p
}

#[test]
fn anchor_context_and_numeric_tags_are_disjoint() {
    let text = "占注册资本的 100%，按面值的 100% 发行，注册资本实缴比例 51.00%，注册资本对应股数 1,000 万股，股东青屿示例注册资本 800元，法定利率 3.85%，(-12.5%)。";
    let mut p = project();
    let out = p
        .text_mask_inline(
            text,
            &Options {
                mode: AmountMode::Pass,
                ratio_mode: NumericMode::Mask,
                quantity_mode: NumericMode::Mask,
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let s = String::from_utf8(out.data).unwrap();
    assert_eq!(
        s,
        "占注册资本的 [比率1]，按面值的 [比率2] 发行，注册资本实缴比例 [比率3]，注册资本对应股数 [数值1]，股东[公司A简称1]注册资本 [金额1]，法定利率 [金额2]，([比率4])。"
    );
    assert_eq!(
        p.text_restore_inline(&s, Selection::default(), false)
            .unwrap()
            .data,
        text.as_bytes()
    );
}

#[test]
fn all_orders_preserve_fullwidth_offsets() {
    let parts = ["青屿示例", "５１．００％", "1,000 万股", "６５．４３元"];
    let mut rows = Vec::new();
    for a in 0..4 {
        for b in (0..4).filter(|i| *i != a) {
            for c in (0..4).filter(|i| ![a, b].contains(i)) {
                let d = 6 - a - b - c;
                rows.push(format!(
                    "📎{}{}{}{}",
                    parts[a], parts[b], parts[c], parts[d]
                ));
            }
        }
    }
    let text = rows.join("；");
    for mode in [AmountMode::Pass, AmountMode::Mask, AmountMode::Scale] {
        let mut p = project();
        let out = p
            .text_mask_inline(
                &text,
                &Options {
                    mode,
                    scale_confirmed: true,
                    ratio_mode: NumericMode::Mask,
                    quantity_mode: NumericMode::Mask,
                    ..Default::default()
                },
                true,
            )
            .unwrap();
        let s = String::from_utf8(out.data).unwrap();
        for tag in ["[公司A简称1]", "[比率", "[数值"] {
            assert_eq!(s.matches(tag).count(), 24, "{tag}");
        }
        let batch = &p.batches()[0];
        assert_eq!(batch.amounts.len(), 24);
        for (i, (line, entry)) in s.split('；').zip(&batch.amounts).enumerate() {
            assert_eq!(entry.original, parts[3]);
            let expected = rows[i]
                .replace(parts[0], "[公司A简称1]")
                .replace(parts[1], &format!("[比率{}]", i + 1))
                .replace(parts[2], &format!("[数值{}]", i + 1))
                .replace(parts[3], &entry.exported);
            assert_eq!(line, expected);
        }
        assert_eq!(
            p.text_restore_inline(&s, Selection::default(), false)
                .unwrap()
                .data,
            text.as_bytes()
        );
    }
}

#[test]
fn residue_distinguishes_alias_serial_from_bare_amount() {
    let mut p = project();
    let text = "股东青屿示例注册资本1";
    let out = p.text_mask_inline(text, &Options::default(), true).unwrap();
    assert_eq!(out.data, "股东[公司A简称1]注册资本[金额1]".as_bytes());
    assert!(
        p.doc_scan_residue(Format::Txt, &out.data)
            .unwrap()
            .is_empty()
    );
    assert!(
        !p.doc_scan_residue(Format::Txt, "股东[公司A简称1]注册资本1".as_bytes())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn scale_restore_keeps_the_same_placeholder_boundaries() {
    let mut p = project();
    let text =
        "注册资本青屿示例价款６６元，按面值的100%发行价款28元，注册资本对应股数9万股合计177元。";
    let out = p
        .text_mask_inline(
            text,
            &Options {
                mode: AmountMode::Scale,
                scale_confirmed: true,
                ratio_mode: NumericMode::Mask,
                quantity_mode: NumericMode::Mask,
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let s = String::from_utf8(out.data).unwrap();
    assert_eq!(
        p.batches()[0]
            .amounts
            .iter()
            .filter(|a| a.mode == AmountMode::Scale)
            .count(),
        3
    );
    for returned in [s.clone(), s.replace('[', "【").replace(']', "】")] {
        assert_eq!(
            p.text_restore_inline(&returned, Selection::default(), false)
                .unwrap()
                .data,
            text.as_bytes()
        );
    }
}

#[test]
fn statutory_rate_does_not_consume_adjacent_ordinary_ratios() {
    let mut p = project();
    let text = "法定利率 3.85%及实缴比例 51.00%和持股 12.5%。";
    let out = p
        .text_mask_inline(
            text,
            &Options {
                mode: AmountMode::Pass,
                ratio_mode: NumericMode::Mask,
                ..Default::default()
            },
            true,
        )
        .unwrap();
    let masked = String::from_utf8(out.data).unwrap();
    assert_eq!(masked, "法定利率 [金额1]及实缴比例 [比率1]和持股 [比率2]。");
    assert_eq!(
        p.text_restore_inline(&masked, Selection::default(), false)
            .unwrap()
            .data,
        text.as_bytes()
    );
}

#[test]
fn select_all_overlapping_model_and_registered_terms_round_trip() {
    for (phrase, rule, model, optional) in [
        ("青屿示例", "青屿", "青屿示例", false),
        ("青屿示例", "青屿示例", "青屿", false),
        ("青屿示例", "青屿示", "屿示例", false),
        ("江苏省", "江苏省", "江苏", true),
        (
            "江苏省发展和改革委员会",
            "江苏省发展和改革委员会",
            "江苏省发展",
            true,
        ),
    ] {
        check_overlap(phrase, rule, model, optional);
    }
}

#[test]
fn crossing_overlap_preserves_control_characters_on_restore() {
    for separator in ["\n", "\r\n", "\t"] {
        // 词典命中「青屿示」，模型命中「屿示例」，合并后必须保留原始断行。
        check_overlap(&format!("青{separator}屿示例"), "青屿示", "屿示例", false);
    }
}

fn check_overlap(phrase: &str, rule: &str, model: &str, optional: bool) {
    // 模型只报告第一处，第二处也要按同样的重叠规则处理。
    let text = format!("甲方：{phrase}。乙方：{phrase}。");
    let mut p = Project::new("合成".into()).unwrap();
    if !optional {
        p.add(Kind::Organization, rule.into(), vec![]).unwrap();
    }
    let input = Input {
        format: Format::Txt,
        data: text.as_bytes(),
        policy: &Policy::default(),
    };
    let ins = p.doc_inspect_files(&[input]).pop().unwrap().unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    plan.include(ins.file, &ins.fragments).unwrap();
    if optional {
        assert!(
            ins.fragments[0]
                .candidates
                .hits
                .iter()
                .any(|hit| matches!(hit.kind, "region" | "public"))
        );
        assert!(!plan.selected(rule));
        plan.edit(plan.version(), PlanEdit::Toggle(rule.into(), true))
            .unwrap();
    }
    let start = text.find(model).unwrap();
    plan.record_model_hints(
        &text,
        vec![ModelLocation {
            occurrence: Occurrence {
                file: ins.file,
                location: ins.fragments[0].location.clone(),
                word: model.into(),
                source: "ModelFusion",
                snippet: String::new(),
            },
            range: start..start + model.len(),
            anchor: None,
        }],
    )
    .unwrap();
    plan.edit(
        plan.version(),
        PlanEdit::ConfirmHint(
            model.into(),
            LowConfidenceMeta {
                source: "ModelFusion",
                suggested_kind: Kind::Organization,
                suggested_form: Form::Full,
                linked_entity_original: None,
            },
        ),
    )
    .unwrap();
    if let Some(ranges) = plan.region_context(rule) {
        let spans = ranges(&text);
        assert_eq!(spans.len(), 2);
        assert!(spans.into_iter().all(|r| &text[r] == rule));
    }
    if !phrase.contains(char::is_control) {
        let terms = [rule, model].map(|word| view::Term {
            original: word.into(),
            tag: plan.tag(word),
            state: view::State::WillMask,
        });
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
        let highlighted: Vec<_> = page
            .blocks
            .iter()
            .flat_map(|b| &b.highlights)
            .filter(|h| h.state == view::State::WillMask)
            .map(|h| h.original)
            .collect();
        assert_eq!(highlighted, [phrase, phrase]);
    }
    let result = plan
        .preview(&p, &[input], &Options::default())
        .unwrap()
        .commit(&mut p)
        .unwrap();
    let masked = std::str::from_utf8(&result.files[0].data).unwrap();
    assert!(!phrase.chars().any(|c| masked.contains(c)), "{masked}");
    assert_eq!(
        p.text_restore_inline(masked, Selection::default(), false)
            .unwrap()
            .data,
        text.as_bytes()
    );
}
