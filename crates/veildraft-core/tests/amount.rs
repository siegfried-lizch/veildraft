use proptest::prelude::*;
use rust_decimal::{Decimal, RoundingStrategy::MidpointAwayFromZero};
use veildraft_core::{
    Error,
    amount::{Context, DocumentKind, Segment, Unit, detect},
    model::{AmountMode::*, Project},
    vault::Vault,
};

fn project() -> Project {
    Project::new("合成金额回归".into()).unwrap()
}
fn segment(text: &str) -> Segment<'_> {
    Segment {
        file: [1; 32],
        location: "正文",
        text,
        context: Context::Text,
    }
}
fn column(text: &str) -> Segment<'_> {
    Segment {
        file: [2; 32],
        location: "合成表!B2",
        text,
        context: Context::ConfirmedColumn {
            unit: Unit::TenThousand,
            label: "收入",
        },
    }
}

#[test]
fn units_accounting_and_header_offsets() {
    let s = "📎单位：万元\r\n收入：1,234.56\n(1,234.56)\n支出 -2.30\n\nUSD 4千美元，人民币5万元，6百万元，7亿元，8万亿元，￥9，EUR 10.01，港币11元";
    let h = detect(s, Context::Text).unwrap();
    assert_eq!(
        h.iter().map(|x| x.unit as u32).collect::<Vec<_>>(),
        [4, 4, 4, 3, 4, 6, 8, 12, 0, 0, 0]
    );
    assert_eq!(h[1].value, Decimal::new(-123456, 2));
    assert_eq!(h[2].value.to_string(), "-2.30");
    for x in &h {
        assert_eq!(&s[x.range.clone()], &x.original);
    }
    assert!(
        detect("99\n(99件)\n数量12万\n", Context::Text)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn non_amounts_never_enter_restore() {
    let s = "单位：万元\n2026\n2026-12-15\n2026年1月2日\n第3.2条，条款号：2.3.4，金额增长率5%，利率3.25％，汇率1美元=7.10元，数量3万股，面积20平方米，合计12件，库存1,000吨，编号1001，年度2025，人数20人，比例2:3";
    assert!(detect(s, Context::Text).unwrap().is_empty());
    let mut p = project();
    p.process_amounts(&[segment("收入100元")], Scale, true, String::new())
        .unwrap();
    let batch = &p.batches()[0];
    let sample = format!(
        "数量{}件，条款第3条，折扣5%，2026-01-02",
        batch.amounts[0].exported.trim_end_matches('元')
    );
    let result = batch.preview_amount_restore(segment(&sample)).unwrap();
    assert_eq!(result.text, sample);
    assert!(result.exact.is_empty() && result.review.is_empty());
    assert!(
        detect(
            "99",
            Context::ConfirmedColumn {
                unit: Unit::One,
                label: "数量"
            }
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn defaults_confirmation_and_transactionality() {
    assert!(DocumentKind::default().recommended_mode() == Mask);
    assert!(DocumentKind::Financial.recommended_mode() == Scale);
    let mut p = project();
    let a = segment("资产123.00元");
    assert!(matches!(
        p.process_amounts(&[a], Scale, false, String::new()),
        Err(Error::ScaleRisk)
    ));
    for bad in [
        "[金额1]",
        "12,34元",
        "79228162514264337593543950335元",
        "壹仟仟元整",
        "小写1元（大写贰元整）",
    ] {
        assert!(
            p.process_amounts(&[a, column(bad)], Scale, true, String::new())
                .is_err(),
            "{bad}"
        );
    }
    assert!(
        p.process_amounts(&[a, a], Mask, false, String::new())
            .is_err()
    );
    assert!(p.batches().is_empty());
}

#[test]
fn anchors_override_all_modes_and_follow_the_pair() {
    let s = "每股面值人民币 1.00 元，注册资本2万元（大写：贰万元整），法定费率3%，货款1,200.00元。";
    for mode in [Pass, Mask, Scale] {
        let mut p = project();
        let masked = p
            .process_amounts(&[segment(s)], mode, true, String::new())
            .unwrap();
        let b = &p.batches()[0];
        assert_eq!(b.amounts.len(), 5);
        assert!(
            b.amounts[..4]
                .iter()
                .all(|e| e.public_anchor && e.mode == Mask)
        );
        assert!(b.amounts[4].mode == mode && !b.amounts[4].public_anchor);
        let exported = &masked.texts[0];
        assert!(
            exported
                .starts_with("每股面值[金额1]，注册资本[金额2]（大写：[金额3]），法定费率[金额4]")
        );
        let result = b.preview_amount_restore(segment(exported)).unwrap();
        assert_eq!(result.text, s);
        assert!(result.review.is_empty());
    }
}

#[test]
fn exact_table_precedes_inference_and_survives_insertions() {
    let mut p = project();
    let input = "金额：000123.40元，数量10件";
    let r = p
        .process_amounts(
            &[segment(input), column("000123.40")],
            Scale,
            true,
            String::new(),
        )
        .unwrap();
    let b = &p.batches()[0];
    assert_eq!(r.batch_id, b.id);
    assert_eq!(b.files.len(), 2);
    assert_eq!(r.texts[0], format!("金额：{}元，数量10件", r.texts[1]));
    let edited = format!("新增20.00元，{}，数量99件", r.texts[0]);
    let result = b.preview_amount_restore(segment(&edited)).unwrap();
    assert_eq!(result.text, format!("新增20.00元，{input}，数量99件"));
    assert_eq!(result.exact.len(), 1);
    assert_eq!(result.review.len(), 1);
    let item = &result.review[0];
    assert_eq!(&edited[item.range.clone()], "20.00元");
    assert_eq!(
        item.inferred_value,
        (Decimal::from(20) / b.factor.unwrap()).round_dp_with_strategy(2, MidpointAwayFromZero)
    );
    assert_eq!(
        b.preview_amount_restore(column(&r.texts[1])).unwrap().text,
        "000123.40"
    );
    let updated = b.preview_amount_restore(column("12.34")).unwrap();
    assert_eq!(updated.review.len(), 1);
    assert_eq!(updated.text, "12.34");
    assert!(
        b.preview_amount_restore(segment(&r.texts[1]))
            .unwrap()
            .exact
            .is_empty()
    );
    assert!(b.preview_amount_restore(segment("[金额999]")).is_err());
}

#[test]
fn pairing_in_either_order_and_changed_half() {
    for s in [
        "壹万贰仟叁佰肆拾伍元陆角柒分（小写：¥12,345.67）",
        "人民币1.23万元（大写：壹万贰仟叁佰元整）",
        "0.050元（大写零元伍分）",
        "负壹拾元整，小写：-10元",
    ] {
        let mut p = project();
        let r = p
            .process_amounts(&[segment(s)], Scale, true, String::new())
            .unwrap();
        let exported = &r.texts[0];
        let hits = detect(exported, Context::Text).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|x| x.paired_group == Some(1)), "{exported}");
        let b = &p.batches()[0];
        let restored = b.preview_amount_restore(segment(exported)).unwrap();
        assert_eq!(restored.text, s);
        assert_eq!(restored.exact.len(), 2);
        let changed = exported.replace(&hits.iter().find(|x| x.upper).unwrap().original, "叁元整");
        assert_eq!(
            b.preview_amount_restore(segment(&changed))
                .unwrap()
                .review
                .len(),
            1
        );
    }
}

#[test]
fn vault_reopens_decimal_strings_and_both_batch_modes() {
    let mut p = project();
    let s = "注册资本20万元，金额100元";
    let r = p
        .process_amounts(&[segment(s)], Scale, true, String::new())
        .unwrap();
    p.process_amounts(&[segment(s)], Scale, true, String::new())
        .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("synthetic");
    let (_, key) = Vault::create(&path, p, "synthetic-only".into()).unwrap();
    let v = Vault::recover(&path, key).unwrap();
    let b = v.project().batches();
    assert_ne!(b[0].factor, b[1].factor);
    assert!(serde_json::to_value(&b[0]).unwrap()["factor"].is_string());
    assert_eq!(
        b[0].preview_amount_restore(segment(&r.texts[0]))
            .unwrap()
            .text,
        s
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn mixed_batch_roundtrip(m in -10000000000i64..10000000000, q in 0..=6u32) {
        let mut p=project();
        let x=Decimal::new(m,q);
        let input=format!("注册资本123万元，货款{x}元，数量12件，税率6%，单价{x}美元");
        let result=p.process_amounts(&[segment(&input)],Scale,true,String::new()).unwrap();
        let b=&p.batches()[0];
        let preview=b.preview_amount_restore(segment(&result.texts[0])).unwrap();
        prop_assert_eq!(preview.text,input);
        prop_assert_eq!(preview.exact.len(),3);
        prop_assert!(preview.review.is_empty());
    }
}

#[test]
fn currencies_in_exchange_quotes_and_ambiguous_totals_are_not_money() {
    for text in [
        "汇率：1美元兑7.20元，年利率3.5%，数量合计100",
        "1美元兑换人民币7.10元，1 EUR = 8.00 CNY",
        "单位：万元\n2026.12\n20261215\n2026年12月15日\n数量合计 120",
        "第（一）条，利率：年化 5%，共 12 万股，合同编号 2026-01-02",
    ] {
        assert!(detect(text, Context::Text).unwrap().is_empty(), "{text}");
    }
}

#[test]
fn header_context_does_not_cross_blank_lines_or_override_inline_units() {
    let input = "单位：万元\n合计：1234.56\n净利润 20\n营业收入 1.2亿元\n\n200.00";
    let hits = detect(input, Context::Text).unwrap();
    assert_eq!(
        hits.iter().map(|h| h.unit as u32).collect::<Vec<_>>(),
        [4, 4, 8]
    );
    let s = Segment {
        context: Context::ConfirmedColumn {
            unit: Unit::One,
            label: "注册资本（元）",
        },
        ..column("100.00")
    };
    let mut p = project();
    let r = p.process_amounts(&[s], Scale, true, String::new()).unwrap();
    assert_eq!(r.texts[0], "[金额1]");
    assert!(p.batches()[0].amounts[0].public_anchor);
}

#[test]
fn tags_are_scoped_and_repeated_values_use_each_mapping_once() {
    let mut p = project();
    let one = p
        .process_amounts(&[segment("10元")], Mask, false, String::new())
        .unwrap();
    let two = p
        .process_amounts(&[segment("20元")], Mask, false, String::new())
        .unwrap();
    assert_ne!(one.texts, two.texts);
    assert!(
        p.batches()[1]
            .preview_amount_restore(segment(&one.texts[0]))
            .is_err()
    );
    let s = "金额010.00元，金额10.00元";
    let scaled = p
        .process_amounts(&[segment(s)], Scale, true, String::new())
        .unwrap();
    let b = &p.batches()[2];
    let more = format!("{}，{}", scaled.texts[0], b.amounts[0].exported);
    let preview = b.preview_amount_restore(segment(&more)).unwrap();
    assert!(preview.text.starts_with(s));
    assert_eq!(preview.review.len(), 1);
    assert_eq!(preview.exact.len(), 2);
}

#[test]
fn header_unit_change_blocks_exact_lookup() {
    let mut p = project();
    let r = p
        .process_amounts(&[column("100")], Scale, true, String::new())
        .unwrap();
    let edited = Segment {
        context: Context::ConfirmedColumn {
            unit: Unit::One,
            label: "收入",
        },
        ..column(&r.texts[0])
    };
    let result = p.batches()[0].preview_amount_restore(edited).unwrap();
    assert!(result.exact.is_empty());
    assert_eq!(result.review.len(), 1);
}

#[test]
fn formulas_and_partial_numeric_tokens_are_not_rewritten() {
    let mut p = project();
    for text in ["=SUM(1.25)", "=100+20", "=IF(A1>0,\"100元\",0)"] {
        assert!(detect(text, column(text).context).unwrap().is_empty());
    }
    for bad in ["金额1.2万3千元", "金额1,2,3元"] {
        assert!(
            p.process_amounts(&[segment(bad)], Scale, true, String::new())
                .is_err(),
            "{bad}"
        );
    }
    assert!(p.batches().is_empty());
    let values = detect("人民币.50元，-.25元，(1,234.56)万元", Context::Text).unwrap();
    assert_eq!(
        values.iter().map(|v| v.value).collect::<Vec<_>>(),
        [
            Decimal::new(50, 2),
            Decimal::new(-25, 2),
            Decimal::new(-123456, 2)
        ]
    );
}

#[test]
fn financial_upper_examples() {
    for (text, cents) in [
        ("壹万亿零叁万零壹元零伍分", 100000003000105i64),
        ("壹亿零壹万元正", 10001000000),
        ("人民币壹仟贰佰叁拾肆圆伍角陆分", 123456),
        ("负拾元整", -1000),
        ("人民币伍角叁分", 53),
    ] {
        let h = detect(text, Context::Text).unwrap();
        assert_eq!(h.len(), 1, "{text}");
        assert_eq!(h[0].value, Decimal::new(cents, 2), "{text}");
        assert!(h[0].upper);
    }
}

#[test]
fn anchored_assignments_are_not_exchange_quotes() {
    let mut p = project();
    let s = "注册资本=100万元，每股面值＝1.00元，法定费率=3%，汇率1美元=7.2元";
    let result = p
        .process_amounts(&[segment(s)], Scale, true, String::new())
        .unwrap();
    assert_eq!(
        result.texts[0],
        "注册资本=[金额1]，每股面值＝[金额2]，法定费率=[金额3]，汇率1美元=7.2元"
    );
    assert!(
        p.batches()[0]
            .amounts
            .iter()
            .all(|e| e.mode == Mask && e.public_anchor)
    );
}

#[test]
fn restore_never_rewrites_formula_literals() {
    let mut p = project();
    p.process_amounts(&[column("100")], Mask, false, String::new())
        .unwrap();
    let formula = "=IF(A1>0,\"[金额1]\",0)";
    let reply = p.batches()[0]
        .preview_amount_restore(column(formula))
        .unwrap();
    assert_eq!(reply.text, formula);
    assert!(reply.exact.is_empty());
}

#[test]
fn full_width_money_preserves_original_offsets_and_bytes() {
    let mut p = project();
    let input = "📌注册资本＝１００万元，金额：￥１，２３４．５６元，利率３％";
    let hits = detect(input, Context::Text).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].value, Decimal::new(123456, 2));
    assert_eq!(&input[hits[1].range.clone()], "￥１，２３４．５６元");
    let masked = p
        .process_amounts(&[segment(input)], Scale, true, String::new())
        .unwrap();
    assert!(masked.texts[0].contains("注册资本＝[金额1]"));
    assert_eq!(
        p.batches()[0]
            .preview_amount_restore(segment(&masked.texts[0]))
            .unwrap()
            .text,
        input
    );
}

#[test]
fn complete_tokens_scale_and_restore_exactly() {
    for (s, n) in [
        ("1e3元", "1000"),
        ("金额1.2E+11元", "120000000000"),
        ("-1.42E-14元", "-0.0000000000000142"),
        ("人民币12元5角", "12.5"),
        ("10元5角3分", "10.53"),
        ("3亿2000万元", "32000"),
        ("(-100.00)元", "-100.00"),
    ] {
        let hits = detect(s, Context::Text).unwrap();
        assert_eq!(hits.len(), 1, "{s}");
        assert_eq!(hits[0].value, Decimal::from_str_exact(n).unwrap());
        let mut p = project();
        let result = p
            .process_amounts(&[segment(s)], Scale, true, String::new())
            .unwrap();
        assert_ne!(result.texts[0], s);
        assert_eq!(
            p.batches()[0]
                .preview_amount_restore(segment(&result.texts[0]))
                .unwrap()
                .text,
            s
        );
    }
    let s = "金额12,34元，小写1元（大写贰元整）";
    let mut p = project();
    let result = p
        .process_amounts(&[segment(s)], Mask, false, String::new())
        .unwrap();
    assert_eq!(result.texts[0], "金额[金额1]，小写[金额2]（大写[金额3]）");
    assert_eq!(
        p.batches()[0]
            .preview_amount_restore(segment(&result.texts[0]))
            .unwrap()
            .text,
        s
    );
}

#[test]
fn placeholder_ranges_bound_amount_context() {
    for tag in [
        "[金额9]",
        "[比率12]",
        "[数值345]",
        "[原文67]",
        "[公司A简称1]",
        "[机构AB英文名23]",
        "[人员Z曾用名2]",
        "[地址B异体3]",
        "[地区A]",
        "[标识X英文简称3异体45]",
        "[敏感词C1]",
    ] {
        let text =
            format!("股东{tag}注册资本８８元，按面值的{tag}发行，注册资本{tag}普通价款６６元");
        let hits = detect(&text, Context::Text).unwrap();
        assert_eq!(hits.len(), 2, "代号内数字不得参与金额识别 {tag}");
        assert_eq!(&text[hits[0].range.clone()], "８８元");
        assert!(hits[0].anchor_reason.is_some());
        assert_eq!(&text[hits[1].range.clone()], "６６元");
        assert!(hits[1].anchor_reason.is_none(), "公开锚点不能跨越 {tag}");
        let context = Context::ConfirmedColumn {
            unit: Unit::One,
            label: "注册资本",
        };
        assert!(detect(tag, context).unwrap().is_empty());
    }
    for mode in [Pass, Mask, Scale] {
        let mut p = project();
        assert!(matches!(
            p.process_amounts(&[segment("输入含[金额17]")], mode, true, String::new()),
            Err(Error::Conflict {
                kind: veildraft_core::ConflictKind::AmountTag,
                ..
            })
        ));
        assert!(p.batches().is_empty());
    }
}
