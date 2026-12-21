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
