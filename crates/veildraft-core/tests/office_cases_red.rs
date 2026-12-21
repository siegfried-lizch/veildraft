//! 导出安全检查。独立执行，不把当前缺陷固化为期望行为。
mod office_cases;
use office_cases::{CO, Doc, pol, sample};
use std::io::{Cursor, Read, Write};
use veildraft_core::{
    Result,
    amount::{Context, Segment, detect},
    document::*,
    model::{AmountMode, GlobalRules, Kind, Project},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn project() -> Project {
    Project::new("合成回归".into()).unwrap()
}
fn quick_export(doc: Doc, policy: Policy, rename: Option<(&str, &str)>) -> Result<Vec<u8>> {
    let data = doc.build();
    let input = Input {
        format: Format::Docx,
        data: &data,
        policy: &policy,
    };
    let mut p = project();
    let ins = p.doc_inspect_files(&[input]).remove(0)?;
    let mut plan = MaskPlan::new(&p)?;
    plan.include(ins.file, &ins.fragments)?;
    if let Some((old, new)) = rename {
        let id = plan.find(old).expect("须命中纠错前词条").0.id;
        plan.edit(
            plan.version(),
            PlanEdit::RenameFull(id, new.into(), Kind::Company),
        )?;
    }
    Ok(plan
        .preview(&p, &[input], &Options::default())?
        .commit(&mut p)?
        .files
        .remove(0)
        .data)
}
fn masked(id: &str) -> Vec<u8> {
    let images = match id {
        "6" | "7" | "13" => Some(Images::Remove),
        "8" => Some(Images::KeepConfirmed),
        _ => None,
    };
    let data = quick_export(sample(id), pol(images, false), None).unwrap();
    let body = part(&data, DOC);
    assert!(!body.contains(CO) && body.contains("[公司"));
    data
}
const DOC: &str = "word/document.xml";
const EXCEL: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";
fn part(bytes: &[u8], path: &str) -> String {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    zip.by_name(path).unwrap().read_to_string(&mut s).unwrap();
    s
}
fn change(data: &[u8], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..zip.len() {
        let f = zip.by_index(i).unwrap();
        if f.name().unwrap() != name {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.start_file(name, SimpleFileOptions::default()).unwrap();
    out.write_all(bytes).unwrap();
    out.finish().unwrap().into_inner()
}
fn modify(data: &[u8], name: &str, from: &str, to: &str) -> Vec<u8> {
    let orig = part(data, name);
    assert!(orig.contains(from), "{from}");
    change(data, name, orig.replacen(from, to, 1).as_bytes())
}
#[test]
#[ignore = "需配套 PDFium"]
fn controls() {
    #[cfg(feature = "pdf")]
    pdf_check(false, false);
    for id in ["0", "13", "14", "15"] {
        masked(id);
    }
    let d = sample("3").build();
    let mut opts = Options::default();
    opts.excluded_originals
        .insert("苏州云帆示例贸易有限公司".into());
    let out = project()
        .doc_export_masked(
            &[Input {
                format: Format::Docx,
                data: &d,
                policy: &Policy::default(),
            }],
            &opts,
        )
        .unwrap();
    assert!(part(&out.files[0].data, DOC).contains("苏州云帆示例贸易有限公司"));
}
#[test]
fn s01_same_alias() {
    let body = part(&masked("1"), DOC);
    assert_eq!(body.matches("[公司A]").count(), 2);
    assert_eq!(body.matches("[公司A简称]").count(), 2);
}
fn renamed(id: &str, old: &str, new: &str, alias: &str) {
    let data = quick_export(sample(id), Policy::default(), Some((old, new))).unwrap();
    let body = part(&data, DOC);
    assert!(!body.contains(new));
    assert_eq!(body.matches(alias).count(), 0, "改全称后简称仍可读");
    assert_eq!(body.matches("[公司A简称]").count(), 2);
}
#[test]
fn s02a_correct() {
    renamed(
        "2a",
        "预祝苏州相城星屿零号资本投资有限公司",
        "苏州相城星屿零号资本投资有限公司",
        "星屿资本",
    );
}
#[test]
fn s02c_shorten() {
    renamed(
        "2c",
        "苏州市相城区星屿零号置业发展有限公司",
        "相城区星屿零号置业发展有限公司",
        "星屿置业",
    );
}
#[test]
fn s04_break() {
    let body = part(&masked("4"), DOC);
    assert!(!body.contains("星屿零号置业"), "软回车前的公司主体泄露");
}
#[test]
fn s05_template() {
    assert!(!part(&masked("5"), "word/settings.xml").contains("attachedTemplate"));
}
#[test]
fn s06_theme() {
    assert!(!part(&masked("6"), "word/theme/theme1.xml").contains("r:embed"));
}
#[test]
fn s07_hdphoto() {
    assert!(!part(&masked("7"), DOC).contains("imgLayer"));
}
#[test]
fn s08_alt() {
    let d = masked("8");
    assert!(
        ZipArchive::new(Cursor::new(&d))
            .unwrap()
            .by_name("word/media/image1.png")
            .is_ok()
    );
    no_org(&d);
}
#[test]
fn s09a_linked() {
    let d = masked("9");
    let mut book = vec![];
    ZipArchive::new(Cursor::new(d))
        .unwrap()
        .by_name("word/embeddings/Microsoft_Excel_Worksheet.xlsx")
        .unwrap()
        .read_to_end(&mut book)
        .unwrap();
    let sst = part(&book, "xl/sharedStrings.xml");
    assert!(!sst.contains(CO) && sst.contains("[公司A]"));
}
#[test]
fn s09b_strip() {
    let d = quick_export(sample("9"), pol(None, true), None).unwrap();
    assert!(!part(&d, "word/charts/chart1.xml").contains("externalData"));
    assert!(
        !ZipArchive::new(Cursor::new(d))
            .unwrap()
            .file_names()
            .any(|n| n.unwrap().contains("embeddings/"))
    );
}
fn no_org(data: &[u8]) {
    let mut z = ZipArchive::new(Cursor::new(data)).unwrap();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut b = vec![];
        f.read_to_end(&mut b).unwrap();
        assert!(
            !String::from_utf8_lossy(&b).contains("苏州云帆示例贸易有限公司"),
            "{}",
            f.name().unwrap()
        );
    }
}
#[test]
fn s10_custom_xml() {
    no_org(&masked("10"));
}
#[test]
fn s11_control() {
    no_org(&masked("11"));
}
#[test]
fn s12_include() {
    assert!(!part(&masked("12"), DOC).contains("INCLUDEPICTURE"));
}
#[test]
fn s16_bookmark() {
    no_org(&masked("16"));
}
#[test]
fn fig5_unknown() {
    if let Err(e) = quick_export(sample("11"), Policy::default(), None) {
        if let veildraft_core::Error::Leaks(h) = &e {
            assert!(
                !h.iter().any(|x| x.entity.is_none()),
                "未登记项进入无可操作实体的残留弹窗"
            );
        }
        panic!("{e}");
    }
}
fn xlsx<'a>(data: &'a [u8], policy: &'a Policy) -> Input<'a> {
    Input {
        data,
        policy,
        format: Format::Xlsx,
    }
}
fn printer(strip_ole: bool) {
    let data = modify(
        EXCEL,
        "[Content_Types].xml",
        "</Types>",
        r#"<Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings"/></Types>"#,
    );
    let data = modify(
        &data,
        SHEET,
        "</worksheet>",
        &format!(
            r#"<pageSetup xmlns:r="{}" r:id="print1"/></worksheet>"#,
            office_cases::R
        ),
    );
    let data = change(&data, "xl/printerSettings/printerSettings1.bin", &[0; 220]);
    let data=change(&data,"xl/worksheets/_rels/sheet1.xml.rels",format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="print1" Type="{}/printerSettings" Target="../printerSettings/printerSettings1.bin"/></Relationships>"#,office_cases::R).as_bytes());
    let pol = Policy {
        strip_ole,
        ..Default::default()
    };
    let mut p = project();
    p.doc_export_masked(&[xlsx(EXCEL, &pol)], &Options::default())
        .unwrap();
    let d = p
        .doc_export_masked(&[xlsx(&data, &pol)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    assert!(p.doc_scan_residue(Format::Xlsx, &d).unwrap().is_empty());
}
#[test]
fn m01_printer() {
    printer(false);
}
#[test]
fn m01_strip() {
    printer(true);
}
#[test]
fn m02_definition() {
    let d = Doc::new(&[
        "苏州市星屿零号置业发展有限公司（以下简称“星屿置业”，下同）",
        "苏州云帆示例贸易有限公司（以下简称“云帆贸易”，下同）",
    ]);
    let body = part(&quick_export(d, Policy::default(), None).unwrap(), DOC);
    assert_eq!(body.matches("下同").count(), 2);
    assert!(!body.contains("星屿置业") && !body.contains("云帆贸易"));
}
fn segment(text: &str) -> Segment<'_> {
    Segment {
        file: [42; 32],
        location: "合成正文",
        text,
        context: Context::Text,
    }
}
fn layout(n: &str, attr: &str) {
    let mut p = project();
    p.process_amounts(
        &[segment(&format!("单位：万元\n{n}"))],
        AmountMode::Mask,
        false,
        String::new(),
    )
    .unwrap();
    assert_eq!(p.batches()[0].amounts[0].original, n);
    let mut d = Doc::new(&["合成对照"]);
    assert!(
        p.doc_scan_residue(Format::Docx, &d.build())
            .unwrap()
            .is_empty()
    );
    d.body.push_str(attr);
    let leaks = p.doc_scan_residue(Format::Docx, &d.build()).unwrap();
    assert!(leaks.is_empty(), "{leaks:?}");
}
#[test]
fn m03_size() {
    layout(
        "20",
        r#"<w:p><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t>字号</w:t></w:r></w:p>"#,
    );
}
#[test]
fn m03_width() {
    layout(
        "10000",
        r#"<w:tbl><w:tblPr><w:tblW w:w="10000" w:type="dxa"/></w:tblPr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl>"#,
    );
}
#[test]
fn m03_emu() {
    let mut d = Doc::new(&["合成排版"]);
    d.body.push_str(r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="13800000000" cy="500000"/></wp:inline></w:drawing></w:r></w:p>"#);
    let leaks = project()
        .doc_scan_residue(Format::Docx, &d.build())
        .unwrap();
    assert!(leaks.is_empty(), "{leaks:?}");
}
fn selected() -> Policy {
    let mut p = Policy::default();
    p.columns
        .entry("Sheet1".into())
        .or_default()
        .insert("B".into());
    p
}
fn money_book(n: &str) -> Vec<u8> {
    modify(
        &modify(EXCEL, SHEET, "数量", "营业收入（万元）"),
        SHEET,
        "73129",
        n,
    )
}
fn exponent(n: &str) {
    let b = money_book(n);
    let ins = project()
        .doc_inspect_files(&[xlsx(&b, &selected())])
        .remove(0)
        .unwrap();
    assert!(
        ins.fragments
            .iter()
            .any(|f| f.location == "Sheet1!B2" && f.amounts.len() == 1)
    );
}
#[test]
fn m04_exponent() {
    exponent("1.2E+11");
}
#[test]
fn m04_small() {
    exponent("-1.42E-14");
}
fn complete_amount(text: &str) {
    let hits = detect(text, Context::Text).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].original, text);
}
#[test]
fn m04_combined() {
    complete_amount("3亿2000万元");
}
#[test]
fn m04_jiao() {
    complete_amount("10元5角");
}
#[test]
fn m04_negative() {
    complete_amount("(-100.00)元");
}
#[test]
fn m04_year() {
    // 1500 × [1.267,1.466] 落入裸年份。每轮独立批次，检查自检冲突是否被内部重采吸收。
    let text = "单位：万元\n1500";
    assert_eq!(detect(text, Context::Text).unwrap().len(), 1);
    for _ in 0..128 {
        let mut p = project();
        let out = p
            .process_amounts(&[segment(text)], AmountMode::Scale, true, String::new())
            .unwrap();
        assert_eq!(
            p.batches()[0]
                .preview_amount_restore(segment(&out.texts[0]))
                .unwrap()
                .text,
            text
        );
    }
}
#[test]
fn m06_brackets() {
    let mut p = project();
    let policy = Policy::default();
    let original = "金额：100万元";
    let src = Input {
        format: Format::Txt,
        data: original.as_bytes(),
        policy: &policy,
    };
    let out = p
        .doc_export_masked(
            &[src],
            &Options {
                mode: AmountMode::Scale,
                scale_confirmed: true,
                ..Default::default()
            },
        )
        .unwrap();
    let scaled = std::str::from_utf8(&out.files[0].data).unwrap();
    assert_ne!(scaled, original);
    let returned = format!("【{scaled}】");
    let restored = p
        .doc_preview_restore(
            Input {
                data: returned.as_bytes(),
                ..src
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(
        String::from_utf8(restored.data).unwrap(),
        format!("【{original}】")
    );
}
fn sst(mode: AmountMode) {
    let mut p = project();
    let pol = selected();
    let book = modify(&money_book("71357"), SHEET, "<v>3</v>", "<v>73216</v>");
    let book = modify(
        &book,
        SHEET,
        r#"<c r="C2"><v>-100</v></c>"#,
        r#"<c r="C2"><f>B2+1</f><v>71358</v></c>"#,
    );
    let out = p
        .doc_export_masked(
            &[xlsx(&book, &pol)],
            &Options {
                mode,
                scale_confirmed: true,
                ..Default::default()
            },
        )
        .unwrap();
    let d = &out.files[0].data;
    let xml = part(d, SHEET);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let cell = doc
        .descendants()
        .find(|n| n.attribute("r") == Some("B2"))
        .unwrap();
    let tag = cell
        .descendants()
        .find(|n| n.is_text())
        .unwrap()
        .text()
        .unwrap();
    assert_ne!(tag, "71357");
    let returned = modify(
        d,
        SHEET,
        &xml[cell.range()],
        r#"<c r="B2" t="s"><v>1</v></c>"#,
    );
    let returned = modify(
        &returned,
        "xl/sharedStrings.xml",
        r#"count="2" uniqueCount="1""#,
        r#"count="3" uniqueCount="2""#,
    );
    let returned = modify(
        &returned,
        "xl/sharedStrings.xml",
        "</sst>",
        &format!("<si><t>{tag}</t></si></sst>"),
    );
    let restored = p
        .doc_preview_restore(xlsx(&returned, &pol), Selection::default())
        .unwrap();
    let xml = part(&restored.data, SHEET);
    assert!(xml.contains("<f>B2+1</f>"));
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let c = doc
        .descendants()
        .find(|n| n.attribute("r") == Some("B2"))
        .unwrap();
    assert_eq!(c.attribute("t").unwrap_or("n"), "n", "{}", &xml[c.range()]);
    assert_eq!(
        c.descendants().find(|n| n.is_text()).unwrap().text(),
        Some("71357")
    );
}
#[test]
fn m08_apply_rules() {
    let mut p = project();
    p.add(Kind::Sensitive, "合成ＡＢＣ".into(), vec![]).unwrap();
    p.apply_rules(&GlobalRules {
        block: ["合成ABC".to_string()].into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(p.entities().len(), 1);
}
#[cfg(feature = "pdf")]
fn electronic_pdf(image: bool, bullet: bool) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let mut font = dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"};
    {
        let cmap=b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n1 beginbfrange\n<20> <7E> <0020>\nendbfrange\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
        let map = String::from_utf8(cmap.to_vec()).unwrap();
        let map = if bullet {
            map.replace(
                "endbfrange",
                "endbfrange\n1 beginbfchar\n<95> <F0B7>\nendbfchar",
            )
        } else {
            map
        };
        let id = doc.add_object(Stream::new(dictionary! {}, map.into_bytes()));
        font.set("ToUnicode", id);
    }
    let font_id = doc.add_object(font);

    let mut commands = b"BT /F1 14 Tf 20 70 Td (TESTQ7) Tj ET".to_vec();
    let mut resources = dictionary! {"Font"=>dictionary!{"F1"=>font_id}};
    if bullet {
        commands.extend(b" BT /F1 14 Tf 10 70 Td <95> Tj ET");
    }
    if image {
        let id=doc.add_object(Stream::new(dictionary!{"Type"=>"XObject","Subtype"=>"Image","Width"=>512,"Height"=>512,"ColorSpace"=>"DeviceGray","BitsPerComponent"=>8},vec![128;512*512]));
        resources.set("XObject", dictionary! {"Im"=>id});
        commands.extend(b" q 12 0 0 12 5 5 cm /Im Do Q");
    }
    let content = doc.add_object(Stream::new(dictionary! {}, commands));
    let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),200.into(),120.into()],"Resources"=>resources,"Contents"=>content});
    doc.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(page)],"Count"=>1}.into(),
    );
    let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    doc.trailer.set("Root", root);
    let mut data = vec![];
    doc.save_to(&mut data).unwrap();
    data
}
#[cfg(feature = "pdf")]
fn pdf_check(image: bool, bullet: bool) {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        bind_pdfium(std::path::Path::new(
            &std::env::var_os("VEILDRAFT_TEST_PDFIUM").expect("请指定绝对路径"),
        ))
        .unwrap()
    });
    {
        let data = electronic_pdf(image, bullet);
        let p = project();
        let ins = p
            .doc_inspect_files(&[Input {
                data: &data,
                format: Format::Pdf,
                policy: &Policy::default(),
            }])
            .remove(0)
            .unwrap();
        assert!(ins.fragments.iter().any(|f| f.text.contains("TESTQ7")));
    }
}
#[test]
#[ignore = "需配套 PDFium"]
#[cfg(feature = "pdf")]
fn m05_illustration() {
    pdf_check(true, false);
    // 低分辨率整页扫描底图即使叠加了 OCR 文字仍须拦截。
    let mut doc = lopdf::Document::load_mem(&electronic_pdf(true, false)).unwrap();
    let id = doc.get_pages()[&1];
    doc.change_page_content(
        id,
        b"BT /F1 14 Tf 20 70 Td (TESTQ7) Tj ET q 200 0 0 120 0 0 cm /Im Do Q".to_vec(),
    )
    .unwrap();
    let mut data = vec![];
    doc.save_to(&mut data).unwrap();
    assert!(
        matches!(project().doc_inspect_files(&[Input{format:Format::Pdf,data:&data,policy:&Policy::default()}]).remove(0),Err(veildraft_core::Error::Scanned(pages)) if pages==[1])
    );
}
#[test]
#[ignore = "需配套 PDFium"]
#[cfg(feature = "pdf")]
fn m05_bullet() {
    pdf_check(false, true);
}

#[test]
fn m07_sst_mask_control() {
    sst(AmountMode::Mask);
}
#[test]
fn m07_sst_scale() {
    sst(AmountMode::Scale);
}
#[test]
fn m08_block_control() {
    let mut p = project();
    let term = "合成强制替换";
    p.apply_rules(&GlobalRules {
        block: [term.to_owned()].into(),
        ..Default::default()
    })
    .unwrap();
    let opts = Options {
        excluded_originals: [term.to_owned()].into(),
        ..Default::default()
    };
    let input = Input {
        format: Format::Txt,
        data: term.as_bytes(),
        policy: &Policy::default(),
    };
    assert!(
        matches!(
            p.doc_export_masked(&[input], &opts),
            Err(veildraft_core::Error::Conflict { .. })
        ),
        "黑名单不得静默放行"
    );
}

#[test]
fn invariant_preview_equals_export_for_edits_and_normalized_words() {
    use veildraft_core::model::Form;
    let mut p = project();
    let first = p
        .add(
            Kind::Company,
            "合成北屿有限公司".into(),
            vec![(Form::Short, "北屿".into())],
        )
        .unwrap();
    let other = p
        .add(
            Kind::Company,
            "合成南屿有限公司".into(),
            vec![(Form::Short, "南屿".into())],
        )
        .unwrap();
    p.confirm(first, "北屿").unwrap();
    p.confirm(other, "南屿").unwrap();
    let text = "合成北屿有限公司，北屿、南屿，合成ＡＢＣ。";
    let input = Input {
        format: Format::Txt,
        data: text.as_bytes(),
        policy: &Policy::default(),
    };
    let i = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    plan.include(i.file, &i.fragments).unwrap();
    assert!(
        plan.edit(
            1,
            PlanEdit::RenameFull(first, "合成南屿有限公司".into(), Kind::Company)
        )
        .is_err()
    );
    assert_eq!(plan.version(), 1);
    plan.edit(
        1,
        PlanEdit::RenameFull(first, "北屿有限公司".into(), Kind::Company),
    )
    .unwrap();
    assert_eq!(plan.find("北屿有限公司").unwrap().0.id, first);
    assert!(
        plan.edit(2, PlanEdit::Merge(other, first, Form::Full))
            .is_err()
    );
    plan.edit(2, PlanEdit::Merge(other, first, Form::Former))
        .unwrap();
    assert!(plan.find("南屿").unwrap().1.confirmed);
    plan.edit(3, PlanEdit::AddTerm("合成ABC".into(), Kind::Sensitive))
        .unwrap();
    plan.edit(
        4,
        PlanEdit::AddTerm("合成\u{200b}Ａ ＢＣ".into(), Kind::Sensitive),
    )
    .unwrap();
    assert_eq!(
        plan.project()
            .entities()
            .iter()
            .filter(|e| e.active)
            .count(),
        2
    );
    let preview = plan.preview(&p, &[input], &Options::default()).unwrap();
    let shown = preview.files[0].data.clone();
    let exported = preview.commit(&mut p).unwrap();
    assert_eq!(exported.files[0].data, shown);
    for w in ["北屿有限公司", "北屿", "南屿"] {
        assert!(
            std::str::from_utf8(&shown)
                .unwrap()
                .contains(&plan.tag(w).unwrap())
        );
    }
    assert_eq!(
        p.text_restore_inline(
            std::str::from_utf8(&shown).unwrap(),
            Selection::default(),
            false
        )
        .unwrap()
        .data,
        text.as_bytes()
    );
}
#[test]
fn invariant_selected_original_absent_or_export_blocked() {
    let original = "合成赤湾科技有限公司";
    let mut doc = Doc::new(&[original]);
    doc.body
        .push_str("<w:p><w:r><w:t>合成赤</w:t><w:tab/><w:t>湾科技有限公司</w:t></w:r></w:p>");
    let bytes = doc.build();
    let mut p = project();
    let input = Input {
        format: Format::Docx,
        data: &bytes,
        policy: &Policy::default(),
    };
    let out = p.doc_export_masked(&[input], &Options::default()).unwrap();
    let body = part(&out.files[0].data, DOC);
    assert_eq!(body.matches("[公司A]").count(), 2);
    let mut zip = ZipArchive::new(Cursor::new(&out.files[0].data)).unwrap();
    for i in 0..zip.len() {
        let mut b = vec![];
        zip.by_index(i).unwrap().read_to_end(&mut b).unwrap();
        assert!(!b.windows(original.len()).any(|s| s == original.as_bytes()));
    }
    let dirty = change(
        &bytes,
        "custom/extra.xml",
        format!("<x secret='{original}'/>").as_bytes(),
    );
    let result = p.doc_export_masked(
        &[Input {
            data: &dirty,
            ..input
        }],
        &Options::default(),
    );
    assert!(
        matches!(result,Err(veildraft_core::Error::Leaks(h)) if h.iter().any(|l|l.entity.is_some()&&l.part=="custom/extra.xml"))
    );
    assert_eq!(p.batches().len(), 1);
}
#[test]
fn invariant_scan_and_recheck_share_soft_break_view() {
    let mut doc = Doc::new(&["合成对照"]);
    doc.body
        .push_str("<w:p><w:r><w:t>苏州云帆</w:t><w:br/><w:t>示例贸易有限公司</w:t></w:r></w:p>");
    let bytes = doc.build();
    let p = project();
    let input = Input {
        format: Format::Docx,
        data: &bytes,
        policy: &Policy::default(),
    };
    let scan = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let hits = p.doc_scan_residue(Format::Docx, &bytes).unwrap();
    let f = scan
        .fragments
        .iter()
        .find(|f| f.text.contains("苏州"))
        .unwrap();
    assert!(hits.iter().any(|l| l.part == f.location
        && l.original == f.text
        && l.candidate == Some(Kind::Company)));
}
#[test]
fn invariant_conflicts_are_actionable_and_atomic() {
    let p = project();
    let bad = "星海合成有限公司（下称“虚构群岛”）、星陆合成有限公司（下称“虚构群岛”）";
    let input = Input {
        format: Format::Txt,
        data: bad.as_bytes(),
        policy: &Policy::default(),
    };
    let scan = p.doc_inspect_files(&[input]).remove(0).unwrap();
    let mut plan = MaskPlan::new(&p).unwrap();
    let err = plan.include(scan.file, &scan.fragments).unwrap_err();
    assert!(
        matches!(err,veildraft_core::Error::Conflict{kind,detail:Some(ref d)} if !kind.action().is_empty() && d.alias=="虚构群岛" && d.existing_full!=d.incoming_full)
    );
    assert!(plan.project().entities().is_empty());
    let ok = Input {
        data: "星海合成有限公司（以下简称“虚构群岛”）".as_bytes(),
        ..input
    };
    let scan = p.doc_inspect_files(&[ok]).remove(0).unwrap();
    plan.include(scan.file, &scan.fragments).unwrap();
    assert!(plan.preview(&p, &[ok], &Options::default()).is_ok());
}
