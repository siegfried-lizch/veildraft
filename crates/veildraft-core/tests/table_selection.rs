//! 全部样件在内存内合成，无真实文档依赖。
#[allow(dead_code)]
mod office_cases;
use std::io::{Cursor, Read, Write};
use veildraft_core::{
    ConflictKind, Error,
    document::*,
    model::{AmountMode, Form, GlobalRules, Kind, Project},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
fn project() -> Project {
    Project::new("合成数值".into()).unwrap()
}
fn modes() -> Options {
    Options {
        ratio_mode: NumericMode::Mask,
        quantity_mode: NumericMode::Mask,
        ..Default::default()
    }
}
fn part(bytes: &[u8], path: &str) -> String {
    let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(path).unwrap().read_to_string(&mut s).unwrap();
    s
}
fn replace(bytes: &[u8], path: &str, text: &str) -> Vec<u8> {
    let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..z.len() {
        let f = z.by_index(i).unwrap();
        if f.name().unwrap() == path {
            out.start_file(path, SimpleFileOptions::default()).unwrap();
            out.write_all(text.as_bytes()).unwrap()
        } else {
            out.raw_copy_file(f).unwrap()
        }
    }
    out.finish().unwrap().into_inner()
}
#[test]
fn independent_modes_and_three_levels() {
    let text = "合计34.56万元，持股51.23%，毛利率２８．４５％，3.5‰，150bp，8万平方米、7万吨、10万股、12万人、9户、3兆瓦。3天/5个工作日/第5条/3次/2024年/30日/12个月/第2款/2份/1项。";
    let mut p = project();
    let pass = p.text_mask_inline(text, &Options::default(), true).unwrap();
    assert_eq!(pass.amounts, 1);
    assert_eq!(
        String::from_utf8(pass.data).unwrap(),
        text.replace("34.56万元", "[金额1]")
    );
    assert!(p.batches()[0].indicators.is_empty());
    let out = p
        .text_mask_inline(
            text,
            &Options {
                mode: AmountMode::Scale,
                scale_confirmed: true,
                ..modes()
            },
            true,
        )
        .unwrap();
    let s = String::from_utf8(out.data).unwrap();
    assert_eq!(s.matches("[比率").count(), 4);
    assert_eq!(s.matches("[数值").count(), 6);
    assert!(s.ends_with("3天/5个工作日/第5条/3次/2024年/30日/12个月/第2款/2份/1项。"));
    assert_eq!(out.amounts, 1);
    assert_eq!(
        p.text_restore_inline(&s, Selection::default(), false)
            .unwrap()
            .data,
        text.as_bytes()
    );
    let back = p
        .text_restore_inline(
            "【比率１】［数值1］ 比率2 Quantity 2 [数值987]",
            Selection::default(),
            false,
        )
        .unwrap();
    assert_eq!(back.report.total_variant_count, 2);
    assert_eq!(back.report.total_suspect_count, 3);
    assert!(back.report.suspect_items[0].suggestion.confirmable);
    assert!(
        String::from_utf8(back.data)
            .unwrap()
            .starts_with("51.23%8万平方米")
    );
    assert!(collision("【数值３】"));
    assert!(p.text_mask_inline("[比率1]", &modes(), false).is_err());
}
fn cell(text: &str, props: &str) -> String {
    format!("<w:tc><w:tcPr>{props}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>")
}
fn row(cells: &[&str]) -> String {
    format!(
        "<w:tr>{}</w:tr>",
        cells.iter().map(|v| cell(v, "")).collect::<String>()
    )
}
fn word(merged: bool) -> Vec<u8> {
    let mut d = office_cases::Doc::new(&[if merged { "对照" } else { "单位：万元" }, "合成表"]);
    d.body.push_str("<w:tbl>");
    if merged {
        d.body.push_str(&format!(
            "<w:tr>{}</w:tr>",
            cell("单位：万元", r#"<w:gridSpan w:val="8"/>"#)
        ));
    }
    d.body.push_str(&format!(
        "<w:tr>{}{}</w:tr>",
        cell("项目", r#"<w:vMerge w:val="restart"/>"#),
        cell("对照组", r#"<w:gridSpan w:val="2"/>"#)
    ));
    d.body.push_str(&format!(
        "<w:tr>{}{}",
        cell("", "<w:vMerge/>"),
        &row(&[
            "2024年末",
            "比例",
            "建筑面积",
            "序号",
            "证券代码",
            "页码",
            "日期",
            "金额"
        ])[6..]
    ));
    d.body.push_str(&row(&[
        "营业收入",
        "1,000.00",
        "12.38",
        "384.27",
        "1",
        "003821",
        "30",
        "20241231",
        "2024",
    ]));
    d.body.push_str("</w:tbl>");
    d.build()
}
const WORD: &str = "word/document.xml";
#[test]
fn word_table_selection_and_scale() {
    for merged in [false, true] {
        let data = word(merged);
        let mut p = project();
        let policy = Policy::default();
        let input = Input {
            data: &data,
            format: Format::Docx,
            policy: &policy,
        };
        let ins = p.doc_inspect_files(&[input]).remove(0).unwrap();
        let sheet = &ins.risks.word_tables[0];
        assert_eq!(sheet.columns.len(), 3);
        assert!(sheet.columns["B"].suggested);
        assert_eq!(sheet.columns["C"].numeric_kind, NumericKind::Ratio);
        assert!(sheet.columns.values().all(|c| c.suggested));
        assert_eq!(
            ins.fragments
                .iter()
                .flat_map(|f| &f.amounts)
                .next()
                .unwrap()
                .unit,
            veildraft_core::amount::Unit::TenThousand
        );
        for mode in [AmountMode::Mask, AmountMode::Pass, AmountMode::Scale] {
            let out = p
                .doc_export_masked(
                    &[input],
                    &Options {
                        mode,
                        scale_confirmed: true,
                        ..Default::default()
                    },
                )
                .unwrap()
                .files
                .remove(0);
            assert_eq!(out.amounts, usize::from(mode != AmountMode::Pass));
            let back = p
                .doc_preview_restore(
                    Input {
                        data: &out.data,
                        ..input
                    },
                    Selection::default(),
                )
                .unwrap();
            assert_eq!(part(&back.data, WORD), part(&data, WORD));
        }
        let chosen = Policy {
            word_columns: Some([(sheet.name.clone(), ["C".into(), "D".into()].into())].into()),
            ..Default::default()
        };
        let out = p
            .doc_export_masked(
                &[Input {
                    policy: &chosen,
                    ..input
                }],
                &modes(),
            )
            .unwrap()
            .files
            .remove(0);
        let body = part(&out.data, WORD);
        assert!(body.contains("[数值1]") && body.contains("[比率1]") && body.contains("1,000.00"));
        assert_eq!(
            part(&data, "word/styles.xml"),
            part(&out.data, "word/styles.xml")
        );
        let edited = replace(
            &out.data,
            WORD,
            &body
                .replace("[数值1]", "［数值１］")
                .replace("合成表", "修订表"),
        );
        let back = p
            .doc_preview_restore(
                Input {
                    data: &edited,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(
            part(&back.data, WORD),
            part(&data, WORD).replace("合成表", "修订表")
        );
    }
}
#[test]
fn csv_mask_requires_both_global_mode_and_column() {
    let data = "金额,产量,员工数,毛利率\r\n86.2,905,201,38.70\r\n";
    let mut p = project();
    let policy = Policy {
        columns: [("CSV".into(), ["A".into(), "B".into()].into())].into(),
        ..Default::default()
    };
    let input = Input {
        data: data.as_bytes(),
        format: Format::Csv,
        policy: &policy,
    };
    let pass = project()
        .doc_export_masked(&[input], &Options::default())
        .unwrap();
    assert!(
        std::str::from_utf8(&pass.files[0].data)
            .unwrap()
            .contains("[金额1],905,201,38.70")
    );
    let opts = modes();
    let out = p
        .doc_export_masked(&[input], &opts)
        .unwrap()
        .files
        .remove(0);
    assert!(
        std::str::from_utf8(&out.data)
            .unwrap()
            .contains("[金额1],[数值1],201,38.70")
    );
    assert_eq!(
        p.doc_preview_restore(
            Input {
                data: &out.data,
                ..input
            },
            Selection::default()
        )
        .unwrap()
        .data,
        data.as_bytes()
    );
}
#[test]
fn correction_merges_and_preserves_alias() {
    let mut p = project();
    let src = p
        .add(
            Kind::Company,
            "合成北屿有限公司".into(),
            vec![(Form::Short, "北屿".into())],
        )
        .unwrap();
    let target = p
        .add(
            Kind::Company,
            "合成南屿有限公司".into(),
            vec![(Form::Short, "南屿".into())],
        )
        .unwrap();
    p.confirm(src, "北屿").unwrap();
    let input = Input {
        format: Format::Txt,
        data: "合成北屿有限公司。合成南屿有限公司。北屿。南屿。".as_bytes(),
        policy: &Policy::default(),
    };
    let i = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    plan.include(i.file, &i.fragments).unwrap();
    assert!(matches!(
        plan.edit(1, PlanEdit::RenameFull(src, "南屿".into(), Kind::Company)),
        Err(Error::Conflict {
            kind: ConflictKind::Alias,
            ..
        })
    ));
    plan.edit(
        1,
        PlanEdit::RenameFull(src, "合成 南屿有限公司".into(), Kind::Company),
    )
    .unwrap();
    assert!(plan.find("合成北屿有限公司").is_none());
    let (e, a) = plan.find("北屿").unwrap();
    assert!(e.id == target && a.confirmed);
    assert!(plan.selected("合成南屿有限公司"));
    let mut p = project();
    p.apply_rules(&GlobalRules {
        block: ["合成北屿有限公司".into()].into(),
        ..Default::default()
    })
    .unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    let i = p.doc_inspect_files(&[input]).remove(0).unwrap();
    plan.include(i.file, &i.fragments).unwrap();
    let src = plan.find("合成北屿有限公司").unwrap().0.id;
    assert!(matches!(
        plan.edit(
            1,
            PlanEdit::RenameFull(src, "合成南屿有限公司".into(), Kind::Company)
        ),
        Err(Error::Conflict {
            kind: ConflictKind::Mandatory,
            ..
        })
    ));
}
const EXCEL: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.xlsx");
fn modify(data: &[u8], path: &str, from: &str, to: &str) -> Vec<u8> {
    replace(data, path, &part(data, path).replace(from, to))
}
#[test]
fn excel_numeric_type_and_edited_return() {
    let path = "xl/worksheets/sheet1.xml";
    let doc = modify(EXCEL, path, "数量", "车辆数");
    let doc = modify(&doc, path, "73129", "72317.9");
    let text = part(&doc, path)
        .replacen(
            "</row>",
            r#"<c r="C1" t="inlineStr"><is><t>利率</t></is></c></row>"#,
            1,
        )
        .replace("-100", "0.3876")
        .replace("<v>60</v>", "<v>0.2345</v>")
        .replace("<v>3</v>", "<v>32789</v>");
    let doc = replace(&doc, path, &text);
    let mut p = project();
    let policy = Policy {
        columns: [("Sheet1".into(), ["B".into(), "C".into()].into())].into(),
        ..Default::default()
    };
    let input = Input {
        data: &doc,
        format: Format::Xlsx,
        policy: &policy,
    };
    let out = p
        .doc_export_masked(&[input], &modes())
        .unwrap()
        .files
        .remove(0);
    let body = part(&out.data, path);
    assert!(body.contains("[数值1]") && body.contains("[比率1]"));
    let changed = modify(&out.data, path, "[数值1]", "【数值１】");
    for doc in [&out.data, &changed] {
        let back = p
            .doc_preview_restore(Input { data: doc, ..input }, Selection::default())
            .unwrap();
        let xml = part(&back.data, path);
        assert!(
            xml.contains(r#"t="n" r="B2"><v>72317.9</v>"#)
                && xml.contains(r#"t="n" r="C2"><v>0.3876</v>"#)
        );
    }
}
#[test]
fn numeric_gate_checks_text_formulas_and_caches_not_layout_or_substrings() {
    let mut p = project();
    let text = "5%和10万股。";
    p.text_mask_inline(text, &modes(), true).unwrap();
    let doc = word(false);
    let input = Input {
        data: &doc,
        format: Format::Docx,
        policy: &Policy::default(),
    };
    p.doc_export_masked(&[input], &Options::default()).unwrap();
    let leaks = |s: &str| {
        p.doc_scan_residue(Format::Docx, &office_cases::Doc::new(&[s]).build())
            .unwrap()
    };
    assert!(leaks("15%、2.5% 和210万股，普通序号1,000.00。").is_empty());
    assert!(leaks("5%").iter().any(|h| h.tag.starts_with("[比率")));
    assert!(leaks("10万股").iter().any(|h| h.tag.starts_with("[数值")));
    assert!(
        leaks("收入1,000.00")
            .iter()
            .any(|h| h.tag.starts_with("[金额"))
    );
    assert!(
        p.doc_scan_residue(Format::Docx, &doc)
            .unwrap()
            .iter()
            .any(|h| h.tag.starts_with("[金额"))
    );
    let mut doc = office_cases::Doc::new(&["版式"]);
    doc.body
        .push_str(r#"<w:p w:pct="5%"><w:r><w:t>15%</w:t></w:r></w:p>"#);
    assert!(
        p.doc_scan_residue(Format::Docx, &doc.build())
            .unwrap()
            .is_empty()
    );
    let mut table = office_cases::Doc::new(&["合成表"]);
    table.body.push_str(&format!(
        "<w:tbl>{}{}</w:tbl>",
        row(&["金额", "比例", "股数"]),
        row(&["1,000.00", "5%", "10万股"]),
    ));
    let in_table = p.doc_scan_residue(Format::Docx, &table.build()).unwrap();
    let path = "xl/worksheets/sheet1.xml";
    for marker in ["1,000.00", "5%", "10万股"] {
        assert!(
            in_table.iter().any(|h| h.original == marker),
            "Word 表格必须拦截 {marker}"
        );
        for tag in ["f", "v"] {
            let xml = modify(
                EXCEL,
                path,
                "<v>73129</v>",
                &format!("<{tag}>{marker}</{tag}>"),
            );
            let found = p.doc_scan_residue(Format::Xlsx, &xml).unwrap();
            assert!(
                found.iter().any(|h| h.original == marker),
                "{tag} 必须拦截 {marker}"
            );
        }
    }
}

#[test]
fn scaled_word_value_that_looks_like_a_year_uses_its_exact_mapping() {
    let mut doc = office_cases::Doc::new(&["单位：千元"]);
    doc.body.push_str("<w:tbl>");
    doc.body.push_str(&row(&["项目", "2024年度"]));
    doc.body.push_str(&row(&["合成对照", "2027"]));
    doc.body.push_str("</w:tbl>");
    let bytes = doc.build();
    let mut p = project();
    let input = Input {
        data: &bytes,
        format: Format::Docx,
        policy: &Policy::default(),
    };
    let ins = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let cell = ins.fragments.iter().find(|f| f.text == "2027").unwrap();
    assert!(cell.amounts.is_empty());
    let mut draft = p.begin_batch(AmountMode::Scale, String::new()).unwrap();
    let id = draft.batch().id;
    let file = [11; 32];
    draft.add_file(file);
    draft.add_amount(veildraft_core::model::AmountEntry {
        file,
        location: format!("{}#1@3", cell.location),
        original: "1358".into(),
        exported: "2027".into(),
        mode: AmountMode::Scale,
        public_anchor: false,
    });
    p.export(draft).unwrap();
    let back = p
        .doc_preview_restore(
            input,
            Selection {
                batch: Some(id),
                file: Some(file),
            },
        )
        .unwrap();
    assert_eq!(
        part(&back.data, WORD),
        part(&bytes, WORD).replace("2027", "1358")
    );
}

#[test]
fn mixed_year_column_keeps_quantity_when_only_amount_is_selected() {
    let mut d = office_cases::Doc::new(&["单位：万元"]);
    d.body.push_str("<w:tbl>");
    d.body.push_str(&row(&["科目", "2024年末", "业务面积"]));
    d.body.push_str(&row(&["毛利率", "12.38", "562.77"]));
    d.body.push_str(&row(&["员工人数", "389", "562.76"]));
    d.body.push_str(&row(&["营业收入", "8765.43", "562.75"]));
    d.body.push_str("</w:tbl>");
    let data = d.build();
    let mut p = project();
    let default = Policy::default();
    let input = Input {
        data: &data,
        format: Format::Docx,
        policy: &default,
    };
    let inspected = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let table = &inspected.risks.word_tables[0];
    assert!(table.columns["B"].suggested);
    assert_eq!(table.columns["B"].count, 1);
    assert_eq!(table.columns["B:Ratio"].numeric_kind, NumericKind::Ratio);
    assert!(table.columns.values().all(|c| c.suggested));
    assert_eq!(table.columns["C"].count, 3);
    for (keys, amount, employees, area, ratio) in [
        (None, true, true, true, true),
        (Some(vec!["B", "C"]), true, false, true, false),
        (Some(vec!["B", "B:Quantity"]), true, true, false, false),
        (Some(vec!["B:Quantity"]), false, true, false, false),
        (Some(vec!["B:Ratio"]), false, false, false, true),
    ] {
        let policy = Policy {
            word_columns: keys.map(|keys| {
                [(
                    table.name.clone(),
                    keys.into_iter().map(String::from).collect(),
                )]
                .into()
            }),
            ..Default::default()
        };
        let out = p
            .doc_export_masked(
                &[Input {
                    policy: &policy,
                    ..input
                }],
                &modes(),
            )
            .unwrap()
            .files
            .remove(0);
        let body = part(&out.data, WORD);
        assert_eq!(body.contains(">8765.43<"), !amount);
        assert_eq!(
            body.contains(">389<"),
            !employees,
            "同一年份列的员工人数必须与营业收入独立选列"
        );
        assert_eq!(body.contains(">562.76<"), !area);
        assert_eq!(body.contains(">12.38<"), !ratio);
        let back = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(part(&back.data, WORD), part(&data, WORD));
    }
}

#[test]
fn word_ratio_values_start_data_but_percent_headings_do_not() {
    for first in ["54.01%", "-3.2%", "120bps", "(-12.5%)", "５４．０１％"] {
        let mut d = office_cases::Doc::new(&[]);
        d.body.push_str("<w:tbl>");
        for r in [
            row(&["金额", "占比（%）", "毛利率(%)", "同比增速%"]),
            row(&[first, "", "", ""]),
            row(&["654.32", "23.4", "34.5", "45.6"]),
        ] {
            d.body.push_str(&r);
        }
        d.body.push_str("</w:tbl>");
        let bytes = d.build();
        let mut p = project();
        let input = Input {
            format: Format::Docx,
            data: &bytes,
            policy: &Policy::default(),
        };
        let ins = p.doc_inspect_files(&[input]).remove(0).unwrap();
        let cols = &ins.risks.word_tables[0].columns;
        assert_eq!(cols["A"].numeric_kind, NumericKind::Amount);
        assert_eq!(cols["A"].count, 1);
        for key in ["B", "C", "D"] {
            assert_eq!(cols[key].numeric_kind, NumericKind::Ratio);
        }
        let out = p
            .doc_export_masked(&[input], &modes())
            .unwrap()
            .files
            .remove(0);
        let body = part(&out.data, WORD);
        assert_eq!(body.matches("[比率").count(), 4);
        assert_eq!(body.matches("[金额").count(), 1);
        let back = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(part(&bytes, WORD), part(&back.data, WORD));
    }
}

#[test]
fn word_nearest_label_and_annual_inheritance() {
    let mut d = office_cases::Doc::new(&[]);
    for rows in [
        vec![
            row(&["注册资本", "100亿", "持股比例", "51%"]),
            row(&["总资产", "1234", "员工人数", "500"]),
            row(&["员工人数", "736", "净利润", "893.41"]),
        ],
        vec![
            row(&["科目", "2024", "2023", "2022"]),
            row(&["营业收入", "7810", "6920", "5430"]),
            row(&["净利润", "", "—", "789"]),
            row(&["毛利率", "(1)", "、", "16.4"]),
            row(&["编号", "9210", "8923", "8612"]),
        ],
    ] {
        d.body
            .push_str(&format!("<w:tbl>{}</w:tbl>", rows.concat()));
    }
    let data = d.build();
    let p = project();
    let input = Input {
        format: Format::Docx,
        data: &data,
        policy: &Policy::default(),
    };
    let ins = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let side = &ins.risks.word_tables[0];
    let year = &ins.risks.word_tables[1];
    assert_eq!(side.columns["D:Quantity"].label, "员工人数");
    assert_eq!(side.columns["D:Ratio"].label, "持股比例");
    assert_eq!(side.columns["D"].label, "净利润");
    assert_eq!(side.columns["B"].count, 2);
    assert_eq!(side.columns["B:Quantity"].count, 1);
    assert_eq!(year.columns["B"].count, 1);
    assert_eq!(year.columns["C"].count, 1);
    assert_eq!(year.columns["D"].count, 2);
    assert_eq!(year.columns["D:Ratio"].count, 1);
    let policy = Policy {
        word_columns: Some([(side.name.clone(), ["D:Quantity".into(), "D".into()].into())].into()),
        ..Default::default()
    };
    for (policy, opts, expected) in [
        (
            &policy,
            Options::default(),
            ["[金额1]", "51%", "1234", "500", "736", "[金额2]"],
        ),
        (
            &policy,
            modes(),
            ["[金额1]", "51%", "1234", "[数值1]", "736", "[金额2]"],
        ),
        (
            input.policy,
            modes(),
            [
                "[金额1]",
                "[比率1]",
                "[金额2]",
                "[数值1]",
                "[数值2]",
                "[金额3]",
            ],
        ),
    ] {
        let mut p = project();
        let out = p
            .doc_export_masked(&[Input { policy, ..input }], &opts)
            .unwrap()
            .files
            .remove(0);
        assert_eq!(out.anchors, 1);
        let body = part(&out.data, WORD);
        for text in expected
            .into_iter()
            .chain(["2024", "2023", "2022", "9210", "8923", "8612"])
        {
            assert!(body.contains(&format!(">{text}<")), "未找到 {text}");
        }
        let back = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(part(&back.data, WORD), part(&data, WORD));
    }
}

#[test]
fn excel_shared_indicators_follow_the_referencing_columns() {
    let path = "xl/worksheets/sheet1.xml";
    let xml = part(EXCEL, path);
    let rows = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>毛利率</t></is></c><c r="B1" t="inlineStr"><is><t>产量</t></is></c><c r="C1" t="inlineStr"><is><t>合同金额</t></is></c></row>
    <row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2" t="s"><v>2</v></c><c r="C2" t="s"><v>3</v></c></row>
    <row r="3"><c r="A3" t="s"><v>1</v></c><c r="B3" t="s"><v>4</v></c><c r="C3" t="inlineStr"><is><t>23.4%</t></is></c></row>"#;
    let data = modify(
        EXCEL,
        path,
        &xml[xml.find("<sheetData>").unwrap() + 11..xml.find("</sheetData>").unwrap()],
        rows,
    );
    let shared = "xl/sharedStrings.xml";
    let data = modify(
        &data,
        shared,
        "</sst>",
        "<si><t>38.56%</t></si><si><t>832吨</t></si><si><t>738.46</t></si><si><t>794</t></si></sst>",
    );
    let src = Input {
        data: &data,
        format: Format::Xlsx,
        policy: &Policy::default(),
    };
    let ins = project().doc_inspect_files(&[src]).remove(0).unwrap();
    let sheet = ins
        .risks
        .sheets
        .iter()
        .find(|s| s.name == "Sheet1")
        .unwrap();
    assert_eq!(sheet.columns["A"].count, 2);
    assert_eq!(sheet.columns["B"].count, 2);
    assert_eq!(sheet.columns["C"].count, 1);
    assert_eq!(sheet.columns["C:Ratio"].count, 1);
    assert_eq!(ins.risks.counts.table_ratios, 3);
    assert!(ins.risks.counts.table_quantities >= 2);
    let conflict = modify(
        &data,
        path,
        r#"<c r="B3" t="s"><v>4</v></c>"#,
        r#"<c r="B3" t="s"><v>1</v></c>"#,
    );
    let one_column = Policy {
        columns: [("Sheet1".into(), ["A".into()].into())].into(),
        ..Default::default()
    };
    let conflicted = Input {
        data: &conflict,
        policy: &one_column,
        ..src
    };
    assert!(
        matches!(
            project().doc_export_masked(&[conflicted], &modes()),
            Err(Error::Risk {
                kind: veildraft_core::RiskKind::AmountColumn,
                ..
            })
        ),
        "同一共享串冲突时禁止连带遮罩"
    );
    assert!(
        project()
            .doc_export_masked(&[conflicted], &Options::default())
            .is_ok()
    );
    for keys in [vec!["A", "C"], vec!["B", "C:Ratio"], vec![]] {
        let policy = Policy {
            columns: [(
                "Sheet1".into(),
                keys.iter().copied().map(String::from).collect(),
            )]
            .into(),
            ..Default::default()
        };
        let mut p = project();
        let out = p
            .doc_export_masked(
                &[Input {
                    policy: &policy,
                    ..src
                }],
                &Options {
                    mode: AmountMode::Scale,
                    scale_confirmed: true,
                    ..modes()
                },
            )
            .unwrap()
            .files
            .remove(0);
        for (key, word) in [
            ("A", "38.56%"),
            ("B", "832吨"),
            ("B", "794"),
            ("C", "738.46"),
        ] {
            assert_eq!(
                part(&out.data, shared).contains(word),
                !keys.contains(&key),
                "{key} {word}"
            );
        }
        assert_eq!(
            part(&out.data, path).contains("23.4%"),
            !keys.contains(&"C:Ratio")
        );
        let back = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..src
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(part(&back.data, shared), part(&data, shared));
        assert_eq!(part(&back.data, path), part(&data, path));
    }
}

#[test]
fn mixed_column_summary_does_not_depend_on_unit_order() {
    for rows in ["3421\n856元", "856元\n3421"] {
        let data = format!("指标\n{rows}\n51%\n730人\n");
        let input = Input {
            format: Format::Csv,
            data: data.as_bytes(),
            policy: &Policy::default(),
        };
        let ins = project().doc_inspect_files(&[input]).remove(0).unwrap();
        let cols = &ins.risks.sheets[0].columns;
        assert_eq!(cols["A"].count, 2);
        assert_eq!(cols["A:Quantity"].count, 1);
        assert_eq!(cols["A:Ratio"].count, 1);
        assert_eq!(ins.risks.counts.table_amounts, 2);
        assert_eq!(ins.fragments.iter().flat_map(|f| &f.amounts).count(), 2);
    }
}

#[test]
fn scaled_word_collisions_restore_without_exempting_hidden_values() {
    // 10 的所有可能整数输出均在另一列原值内，避免依赖随机系数。
    for label in ["净利润", "毛利率", "员工人数"] {
        let mut d = office_cases::Doc::new(&[]);
        d.body.push_str("<w:tbl>");
        for n in 11..=19 {
            d.body
                .push_str(&row(&["总资产", "10", label, &n.to_string()]));
        }
        d.body.push_str("</w:tbl>");
        let data = d.build();
        let opts = Options {
            mode: AmountMode::Scale,
            scale_confirmed: true,
            ..modes()
        };
        let input = Input {
            data: &data,
            format: Format::Docx,
            policy: &Policy::default(),
        };
        let mut p = project();
        let out = p
            .doc_export_masked(&[input], &opts)
            .expect("逐位置核实本批缩放产出，禁止按同值全局误拦")
            .files
            .remove(0);
        assert_eq!(out.amounts, if label == "净利润" { 18 } else { 9 });
        let restored = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(part(&restored.data, WORD), part(&data, WORD));
        // 非正文部件没有金额写入凭据，即使与合法产出相同也必须拦截。
        let mut z = ZipWriter::new_append(Cursor::new(data.clone())).unwrap();
        z.start_file("custom/extra.xml", SimpleFileOptions::default())
            .unwrap();
        write!(z, "<root>11|12|13|14|15|16|17|18|19</root>").unwrap();
        let hidden = z.finish().unwrap().into_inner();
        assert!(
            matches!(project().doc_export_masked(&[Input{data:&hidden,..input}],&opts), Err(Error::Leaks(hits)) if hits.iter().any(|h|h.part=="custom/extra.xml"))
        );
    }
}

#[test]
fn scaled_small_values_change_and_zero_stays_zero() {
    let opts = Options {
        mode: AmountMode::Scale,
        scale_confirmed: true,
        ..modes()
    };
    let mut p = project();
    let src = "付款１元，尾款２元，另付0.01元、0.00元。";
    let out = p.text_mask_inline(src, &opts, true).unwrap();
    let s = String::from_utf8(out.data).unwrap();
    assert!(s.contains("付款２元") && s.contains("0.02元") && s.contains("0.00元"));
    assert_eq!(
        p.text_restore_inline(&s, Selection::default(), false)
            .unwrap()
            .data,
        src.as_bytes()
    );
    assert_eq!(p.batches().len(), 1);
    assert!(
        p.batches()[0]
            .amounts
            .iter()
            .filter(|a| a.original == a.exported)
            .all(|a| a.original == "0.00元")
    );
}

#[test]
fn scaled_constant_matches_masked_ratio_in_csv_and_excel() {
    let sheet = "xl/worksheets/sheet1.xml";
    let xml = part(EXCEL, sheet);
    let body = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>净利润</t></is></c><c r="B1" t="inlineStr"><is><t>毛利率</t></is></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c></row></sheetData>"#;
    let start = xml.find("<sheetData>").unwrap();
    let end = xml.find("</sheetData>").unwrap() + "</sheetData>".len();
    let book = replace(
        EXCEL,
        sheet,
        &format!("{}{}{}", &xml[..start], body, &xml[end..]),
    );
    let second = "xl/worksheets/sheet2.xml";
    let conflict = modify(&book, second, "PMT(0.05,1,", "PMT(0.05,2,");
    let book = modify(&book, second, "PMT(0.05,1,", "PMT(0.05,7,");
    for (format, name, data) in [
        (
            Format::Csv,
            "CSV",
            "净利润,毛利率\r\n\"1\",2\r\n".as_bytes(),
        ),
        (Format::Xlsx, "Sheet1", book.as_slice()),
    ] {
        let policy = Policy {
            columns: [(name.into(), ["A".into(), "B".into()].into())].into(),
            ..Default::default()
        };
        let input = Input {
            format,
            policy: &policy,
            data,
        };
        let mut p = project();
        let out = p
            .doc_export_masked(
                &[input],
                &Options {
                    mode: AmountMode::Scale,
                    scale_confirmed: true,
                    ..modes()
                },
            )
            .unwrap()
            .files
            .remove(0);
        assert_eq!(out.amounts, 1);
        assert_eq!(p.batches()[0].indicators.len(), 1);
        assert_eq!(p.batches()[0].amounts[0].exported, "2");
        let back = p
            .doc_preview_restore(
                Input {
                    data: &out.data,
                    ..input
                },
                Selection::default(),
            )
            .unwrap();
        if format == Format::Csv {
            assert_eq!(back.data, data);
        } else {
            let err = project().doc_export_masked(
                &[Input {
                    data: &conflict,
                    ..input
                }],
                &Options {
                    mode: AmountMode::Scale,
                    scale_confirmed: true,
                    ..modes()
                },
            );
            assert!(
                matches!(err,Err(Error::Leaks(hits)) if hits.iter().any(|h|h.part==second && h.original=="2")),
                "另一工作表公式里的同值常量必须独立拦截"
            );
            assert!(
                part(&back.data, sheet).contains("<v>1</v>")
                    && part(&back.data, sheet).contains("<v>2</v>")
            );
        }
    }
}

#[test]
fn scaled_substring_is_local_and_unchanged_zero_is_unprotected() {
    let opts = Options {
        mode: AmountMode::Scale,
        scale_confirmed: true,
        ..modes()
    };
    // 已遮罩的裸比率 2 恰好是 1 元缩放产出的子串。未改写的零仍必须受拦截。
    for (money, ratio) in [("1元", "2"), ("0.00", "0.00")] {
        let mut d = office_cases::Doc::new(&[]);
        d.body.push_str(&format!(
            "<w:tbl>{}</w:tbl>",
            row(&["总资产", money, "毛利率", ratio])
        ));
        let data = d.build();
        let input = Input {
            format: Format::Docx,
            data: &data,
            policy: &Policy::default(),
        };
        let mut p = project();
        let result = p.doc_export_masked(&[input], &opts);
        if money == "0.00" {
            assert!(
                matches!(result,Err(Error::Leaks(hits)) if hits.iter().any(|h|h.original==ratio))
            );
            assert!(p.batches().is_empty());
        } else {
            let out = result.unwrap().files.remove(0);
            let body = part(&out.data, WORD);
            assert!(body.contains("2元") && body.contains("[比率1]"));
            let back = p
                .doc_preview_restore(
                    Input {
                        data: &out.data,
                        ..input
                    },
                    Selection::default(),
                )
                .unwrap();
            assert_eq!(part(&back.data, WORD), part(&data, WORD));
        }
    }
}
