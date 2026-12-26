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
