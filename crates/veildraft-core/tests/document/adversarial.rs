//! 在合成容器上同时施加版式扰动。新增词不预登记，直接走识别、导出和回传。
use super::*;
use unicode_normalization::UnicodeNormalization;

fn check_package(data: &[u8], terms: &[&str], masked: bool) {
    let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut corpus = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = vec![];
        entry.read_to_end(&mut bytes).unwrap();
        corpus.push('|');
        corpus.push_str(&String::from_utf8_lossy(&bytes));
        if entry.name().unwrap().ends_with(".xml") || entry.name().unwrap().ends_with(".rels") {
            let xml = roxmltree::Document::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
            for node in xml.descendants().filter(|n| n.is_text()) {
                corpus.push_str(node.text().unwrap());
            }
            for attr in xml.descendants().flat_map(|n| n.attributes()) {
                corpus.push('|');
                corpus.push_str(attr.value());
            }
        }
    }
    let folded: String = corpus.nfkc().filter(|c| !c.is_whitespace()).collect();
    for term in terms {
        assert_eq!(folded.contains(term), !masked, "预埋或残留异常 {term}");
    }
}

fn roundtrip(format: Format, data: &[u8], policy: Policy, terms: &[&str]) -> Vec<u8> {
    check_package(data, terms, false);
    let mut p = project();
    let masked = p
        .doc_export_masked(&[input(format, data, &policy)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    check_package(&masked, terms, true);
    let back = p
        .doc_save_restored(input(format, &masked, &policy), Selection::default())
        .unwrap();
    check_package(&back.data, terms, false);
    let content = |bytes: &[u8]| {
        p.doc_inspect_files(&[input(format, bytes, &policy)])
            .remove(0)
            .unwrap()
            .fragments
            .into_iter()
            .map(|f| (f.location, f.text))
            .collect::<Vec<_>>()
    };
    assert_eq!(content(&back.data), content(data));
    if format == Format::Pptx {
        assert!(back.data == data, "演示文稿应逐字节还原");
    }
    assert!(p.doc_scan_residue(format, &masked).unwrap().is_empty());
    masked
}

#[test]
fn merged_nested_word_with_split_definition() {
    for lead in ["以下称", "下文简称", "以下简称"] {
        let body = format!(
            r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
        <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr>
        <w:p><w:r><w:t>栖桥城市建设</w:t></w:r><w:r><w:t>投资有限公司</w:t></w:r></w:p>
        <w:p><w:r><w:t>（{lead}“栖桥城投”（简称“栖桥投”））</w:t></w:r></w:p>
        <w:tbl><w:tblGrid><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc>
        <w:p><w:r><w:t>保荐代表人：林若弦。</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>
        </w:tc></w:tr><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>
        <w:p><w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textbox><w:txbxContent>
        <w:p><w:r><w:t>栖桥城投与栖桥投。</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>
        <w:p><w:r><w:t>中国证券监督管理委员会。国家金融监督管理总局。《关于中国证监会的通知》</w:t></w:r></w:p><w:sectPr>"#
        );
        let data = modify(WORD, DOC, "<w:sectPr>", &body);
        let out = roundtrip(
            Format::Docx,
            &data,
            track(),
            &[
                NAME,
                "栖桥城市建设投资有限公司",
                "栖桥城投",
                "栖桥投",
                "林若弦",
            ],
        );
        let xml = part(&out, DOC);
        for keep in [
            "w:gridSpan",
            "w:vMerge",
            "w:txbxContent",
            "中国证券监督管理委员会",
            "国家金融监督管理总局",
            "《关于中国证监会的通知》",
        ] {
            assert!(xml.contains(keep), "{keep}");
        }
        for path in ["word/header1.xml", "word/footer1.xml", "word/comments.xml"] {
            assert!(part(&out, path).contains("[公司"));
        }
    }
}

#[test]
fn sparse_multi_sheet_with_formulas() {
    for col in ["F", "AA", "BC"] {
        let cell = format!(
            r#"<c r="{col}3" t="inlineStr"><is><r><t>自然人股东：顾</t></r><r><t>云澈。</t></r></is></c>"#
        );
        let data = modify(
            EXCEL,
            SHEET,
            "<v>45292</v></c>",
            &format!("<v>45292</v></c>{cell}"),
        );
        let data = modify(
            &data,
            S2,
            "试算·",
            "发行人：星涧城市建设投资集团（以下简称“星涧城投”）。星涧城投。",
        );
        let out = roundtrip(
            Format::Xlsx,
            &data,
            Policy::default(),
            &[NAME, "顾云澈", "星涧城市建设投资集团", "星涧城投"],
        );
        assert!(part(&out, SHEET).contains(&format!(r#"r="{col}3""#)));
        let formulas = |s: String| {
            s.split("<f>")
                .skip(1)
                .map(|v| v.split("</f>").next().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let want = formulas(part(&data, S2));
        assert!(want.iter().any(|v| v.contains("Sheet1!")));
        assert_eq!(formulas(part(&out, S2)), want);
    }
}

#[test]
fn grouped_slides_and_notes() {
    for depth in 1..=3 {
        let mut group="<p:sp><p:txBody><a:bodyPr/><a:p><a:r><a:t>签字会计师：欧阳</a:t></a:r><a:r><a:t>云澈。</a:t></a:r></a:p></p:txBody></p:sp>".to_owned();
        for i in 0..depth {
            group = format!(
                r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{}" name="组合"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{group}</p:grpSp>"#,
                i + 20
            );
        }
        let data = modify(PPT, SLIDE, "</p:spTree>", &format!("{group}</p:spTree>"));
        let notes = "ppt/notesSlides/notesSlide1.xml";
        let data = modify(
            &data,
            notes,
            "</a:p>",
            "<a:r><a:t>。保荐代表人：林若弦。</a:t></a:r></a:p>",
        );
        let out = roundtrip(
            Format::Pptx,
            &data,
            keep_images(),
            &[NAME, "欧阳云澈", "林若弦"],
        );
        assert_eq!(part(&out, SLIDE).matches("<p:grpSp>").count(), depth);
        assert!(part(&out, notes).contains("[人员"));
    }
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "需已核验的本地 PDFium"]
fn pdf_line_breaks_restore_extracted_text() {
    init_pdfium();
    for cut in [2, 3, 4] {
        let mut pdf = lopdf::Document::load_mem(&synthetic_pdf(true, true)).unwrap();
        let (a, b) = "QUARTZQ7".split_at(cut);
        let ops = format!("BT /F1 16 Tf 20 90 Td ({a}) Tj 0 -26 Td ({b}) Tj ET");
        pdf.change_page_content(pdf.get_pages()[&1], ops.into_bytes())
            .unwrap();
        let mut bytes = vec![];
        pdf.save_to(&mut bytes).unwrap();
        let mut p = project();
        p.add(EntityKind::Sensitive, "QUARTZQ7".into(), vec![])
            .unwrap();
        let policy = Policy::default();
        let src = input(Format::Pdf, &bytes, &policy);
        let scan = p.doc_inspect_files(&[src]).remove(0).unwrap();
        let text = &scan.fragments[0].text;
        assert!(text.contains('\n') && text.split_whitespace().collect::<String>() == "QUARTZQ7");
        let out = p
            .doc_export_masked(&[src], &Options::default())
            .unwrap()
            .files
            .remove(0);
        assert_eq!(out.format, Format::Txt);
        assert_eq!(out.data, "[敏感词A异体1]".as_bytes());
        let back = p
            .doc_preview_restore(input(out.format, &out.data, &policy), Selection::default())
            .unwrap();
        assert_eq!(back.data, text.as_bytes());
    }
}

fn with_short(alias: &str) -> Project {
    let mut p = project();
    p.add(
        EntityKind::Company,
        "星涧投资股份有限公司".into(),
        vec![(Form::Short, alias.into())],
    )
    .unwrap();
    p
}

fn word_with(body: &str) -> Vec<u8> {
    modify(
        WORD,
        DOC,
        "<w:sectPr>",
        &format!("<w:p><w:r><w:t>{body}</w:t></w:r></w:p><w:sectPr>"),
    )
}

fn word_mask(p: &mut Project, data: &[u8]) -> Vec<u8> {
    mask_aliases(p, Format::Docx, data, track())
}

fn mask_aliases(p: &mut Project, format: Format, data: &[u8], policy: Policy) -> Vec<u8> {
    let out = p
        .doc_export_masked(&[input(format, data, &policy)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    assert!(p.doc_scan_residue(format, &out).unwrap().is_empty());
    let back = p
        .doc_save_restored(input(format, &out, &policy), Selection::default())
        .unwrap();
    let read = |d: &[u8]| {
        p.doc_inspect_files(&[input(format, d, &policy)])
            .remove(0)
            .unwrap()
            .fragments
            .into_iter()
            .map(|b| (b.location, b.text))
            .collect::<Vec<_>>()
    };
    if format == Format::Pptx {
        assert!(back.data == data);
    }
    assert_eq!(read(data), read(&back.data));
    out
}

#[test]
fn private_trades_are_never_public_names() {
    for manual in [false, true] {
        let lead = if manual {
            ""
        } else {
            "星涧证券股份有限公司（以下简称“星涧证券”）。"
        };
        let text = format!(
            "{lead}客户通过星涧证券交易所产生的佣金。星涧证券交易所需资金。星涧证券交易所得。承销商 星涧证券 交易所 上交所。"
        );
        let make = || {
            if manual {
                with_short("星涧证券")
            } else {
                project()
            }
        };
        let mut p = make();
        let out = p
            .text_mask_inline(&text, &Options::default(), true)
            .unwrap();
        let s = std::str::from_utf8(&out.data).unwrap();
        assert!(!s.contains("星涧证券"), "{s}");
        assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
        let data = word_with(&text);
        check_package(&word_mask(&mut make(), &data), &["星涧证券"], true);
    }
}

#[test]
fn alias_boundaries_are_checked_in_original_text() {
    for (alias, tail) in [("上海证券", "交易所"), ("中国银行", "保险监督管理委员会")]
    {
        for sep in ["\n", "\t", " ", "　", "\u{200b}"] {
            let mut p = with_short(alias);
            let text = format!("主承销商：{alias}{sep}{tail}：{alias}{tail}");
            let out = p
                .text_mask_inline(&text, &Options::default(), true)
                .unwrap();
            let visible = std::str::from_utf8(&out.data).unwrap();
            assert_eq!(visible.matches(alias).count(), 1, "{visible}");
            assert!(visible.ends_with(&format!("{alias}{tail}")));
            assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
            assert!(
                !p.doc_scan_residue(Format::Txt, text.as_bytes())
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

#[test]
fn verbs_and_columns_do_not_waive_residue() {
    for alias in ["上海证券", "星涧证券"] {
        for tail in [
            "交易所需资金",
            "交易所得",
            "交易所产生的费用",
            "交易所涉及的客户",
            "交易所形成的记录",
            "交易所支付的佣金",
            " 交易所 上交所",
        ] {
            let text = format!("{alias}{tail}");
            let mut p = with_short(alias);
            assert!(
                !p.doc_scan_residue(Format::Txt, text.as_bytes())
                    .unwrap()
                    .is_empty(),
                "{text}"
            );
            let out = p
                .text_mask_inline(&text, &Options::default(), true)
                .unwrap();
            let s = std::str::from_utf8(&out.data).unwrap();
            assert!(!s.contains(alias) && s.ends_with(tail), "{s}");
            assert_eq!(p.restore(&out.data).unwrap(), text.as_bytes());
        }
    }
}

#[test]
fn word_exchange_split_across_runs() {
    let split = "</w:t></w:r><w:r><w:t>";
    let data = word_with(&format!(
        "主承销商：上海证券。《上海证券{split}交易所公告》"
    ));
    let out = word_mask(&mut with_short("上海证券"), &data);
    let xml = part(&out, DOC);
    assert!(
        xml.contains(&format!("《上海证券{split}交易所公告》")),
        "{xml}"
    );
    assert_eq!(xml.matches("上海证券").count(), 1);
}

#[test]
fn word_exchange_separators_remain_boundaries() {
    for sep in [
        "\n",
        "\t",
        "　",
        "\u{200b}",
        "</w:t><w:tab/><w:t>",
        "</w:t><w:br/><w:t>",
        "</w:t></w:r></w:p><w:p><w:r><w:t>",
    ] {
        let data = word_with(&format!("上海证券{sep}交易所公告"));
        let mut p = with_short("上海证券");
        assert!(
            p.doc_scan_residue(Format::Docx, &data)
                .unwrap()
                .iter()
                .any(|h| h.original == "上海证券")
        );
        let out = word_mask(&mut p, &data);
        check_package(&out, &["上海证券"], true);
    }
}

#[test]
fn word_indentation_is_not_a_visible_separator() {
    let split = "</w:t></w:r>\n    <w:r><w:t>";
    for title in [
        format!("上海证券{split}交易所公告"),
        format!("上海{split}证券{split}交易所公告"),
    ] {
        let data = word_with(&format!("上海证券。{title}"));
        let out = word_mask(&mut with_short("上海证券"), &data);
        assert!(part(&out, DOC).contains(&title));
    }
}

#[test]
fn word_position_tab_is_a_visible_separator() {
    let data = word_with(
        r#"上海证券</w:t><w:ptab w:alignment="left" w:relativeTo="margin" w:leader="none"/><w:t>交易所公告"#,
    );
    let mut p = with_short("上海证券");
    assert!(
        p.doc_scan_residue(Format::Docx, &data)
            .unwrap()
            .iter()
            .any(|h| h.original == "上海证券")
    );
    check_package(&word_mask(&mut p, &data), &["上海证券"], true);
}

#[test]
fn protected_word_runs_do_not_cover_other_occurrences() {
    for extra in [
        "<!--上海证券-->",
        r#"<w:p><w:r w:rsidR="上海证券"><w:t>同名</w:t></w:r></w:p>"#,
        "<w:p><w:r><w:t>上海</w:t></w:r></w:p><w:p><w:r><w:t>证券交易所公告</w:t></w:r></w:p>",
    ] {
        let original = word_with("上海证券</w:t></w:r><w:r><w:t>交易所公告");
        let data = modify(&original, DOC, "<w:sectPr>", &format!("{extra}<w:sectPr>"));
        let p = with_short("上海证券");
        assert!(
            p.doc_scan_residue(Format::Docx, &data)
                .unwrap()
                .iter()
                .any(|h| h.original == "上海证券"),
            "{extra}"
        );
    }
}

const NOTES: &str = "ppt/notesSlides/notesSlide1.xml";
const SHARED: &str = "xl/sharedStrings.xml";

fn slide_runs(path: &str, first: &str, sep: &str, second: &str) -> Vec<u8> {
    modify(
        PPT,
        path,
        "</a:p>",
        &format!(
            "</a:p><a:p><a:r><a:t>{first}</a:t></a:r>{sep}<a:r><a:t>{second}</a:t></a:r></a:p>"
        ),
    )
}

fn slide_exchange(path: &str) {
    let data = slide_runs(path, "拟在上海证券", "\n  ", "交易所上市。");
    let out = mask_aliases(
        &mut with_short("上海证券"),
        Format::Pptx,
        &data,
        keep_images(),
    );
    let xml = part(&out, path);
    assert!(xml.contains("拟在上海证券") && xml.contains("交易所上市。"));
}

#[test]
fn slide_exchange_split_across_runs() {
    slide_exchange(SLIDE);
}

#[test]
fn notes_exchange_split_across_runs() {
    slide_exchange(NOTES);
}

#[test]
fn slide_breaks_and_tabs_are_boundaries() {
    for path in [SLIDE, NOTES] {
        for sep in ["<a:br/>", "<a:tab/>", "<a:cr/>", "<a:ptab/>"] {
            let data = slide_runs(path, "主承销商：上海证券", sep, "交易所：上交所");
            let mut p = with_short("上海证券");
            let out = mask_aliases(&mut p, Format::Pptx, &data, keep_images());
            check_package(&out, &["上海证券"], true);
            let xml = part(&out, path);
            assert!(xml.contains(sep) && xml.contains("交易所：上交所"));
            let tag = xml
                .split_once("主承销商：")
                .unwrap()
                .1
                .split('<')
                .next()
                .unwrap();
            assert!(tag.starts_with("[公司"));
            let dirty = modify(&out, path, tag, "上海证券");
            assert!(
                p.doc_scan_residue(Format::Pptx, &dirty)
                    .unwrap()
                    .iter()
                    .any(|h| h.original == "上海证券"),
                "{path} {sep}"
            );
        }
    }
}

fn sheet_exchange(path: &str, old: &str) {
    let runs = "<r><t>拟在上海证券</t></r>\n  <r><t>交易所上市。</t></r>";
    let data = modify(EXCEL, path, old, runs);
    let out = mask_aliases(
        &mut with_short("上海证券"),
        Format::Xlsx,
        &data,
        Policy::default(),
    );
    assert!(part(&out, path).contains(runs));
}

#[test]
fn inline_exchange_split_across_runs() {
    sheet_exchange(SHEET, "<t>对照</t>");
}
#[test]
fn shared_exchange_split_across_runs() {
    sheet_exchange(SHARED, &format!("<t>{NAME}</t>"));
}

#[test]
fn protected_runs_never_hide_separate_xml_residue() {
    for (format, path, data, anchor, extra) in [
        (
            Format::Pptx,
            SLIDE,
            slide_runs(SLIDE, "上海证券", "", "交易所公告"),
            "</p:txBody>",
            "<a:p><a:r><a:t>上海</a:t></a:r></a:p><a:p><a:r><a:t>证券交易所公告</a:t></a:r></a:p>",
        ),
        (
            Format::Xlsx,
            SHARED,
            modify(EXCEL, SHARED, NAME, "上海证券交易所公告"),
            "</sst>",
            "<si><t>上海</t></si><si><t>证券交易所公告</t></si>",
        ),
    ] {
        let policy = if format == Format::Pptx {
            keep_images()
        } else {
            Policy::default()
        };
        let data = mask_aliases(&mut with_short("上海证券"), format, &data, policy);
        for hidden in [extra, "<!--上海证券-->", "<x title=\"上海证券\"/>"] {
            let dirty = modify(&data, path, anchor, &format!("{hidden}{anchor}"));
            let leaks = with_short("上海证券")
                .doc_scan_residue(format, &dirty)
                .unwrap();
            assert!(
                leaks.iter().any(|h| h.original == "上海证券"),
                "{path} {hidden}"
            );
        }
    }
}

#[test]
fn inline_cell_extensions_cannot_supply_an_exchange_suffix() {
    let data = modify(
        EXCEL,
        SHEET,
        "<is><t>对照</t></is>",
        r#"<is><t>上海证券</t></is><extLst><ext uri="urn:synthetic"><x:t xmlns:x="urn:synthetic">交易所公告</x:t></ext></extLst>"#,
    );
    let out = mask_aliases(
        &mut with_short("上海证券"),
        Format::Xlsx,
        &data,
        Policy::default(),
    );
    check_package(&out, &["上海证券"], true);
}

#[test]
fn slide_extensions_cannot_supply_an_exchange_suffix() {
    let data = slide_runs(
        SLIDE,
        "上海证券",
        r#"<a:extLst><a:ext uri="urn:synthetic"><x:t xmlns:x="urn:synthetic">交易所公告</x:t></a:ext></a:extLst>"#,
        "。",
    );
    let out = mask_aliases(
        &mut with_short("上海证券"),
        Format::Pptx,
        &data,
        keep_images(),
    );
    check_package(&out, &["上海证券"], true);
}

#[test]
fn shared_string_extensions_cannot_supply_an_exchange_suffix() {
    let data = modify(
        EXCEL,
        SHARED,
        &format!("<t>{NAME}</t>"),
        r#"<t>上海证券</t><extLst><ext uri="urn:synthetic"><x:t xmlns:x="urn:synthetic">交易所公告</x:t></ext></extLst>"#,
    );
    let out = mask_aliases(
        &mut with_short("上海证券"),
        Format::Xlsx,
        &data,
        Policy::default(),
    );
    check_package(&out, &["上海证券"], true);
}
