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
    roundtrip_in(project(), format, data, policy, terms)
}

fn roundtrip_in(
    mut p: Project,
    format: Format,
    data: &[u8],
    policy: Policy,
    terms: &[&str],
) -> Vec<u8> {
    check_package(data, terms, false);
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

// 这些文字没有进入项目词典，只能由正文识别发现。逐个载体测试以免相互补全。
fn unregistered_slide(body: &str, terms: &[&str]) {
    let data = modify(PPT, SLIDE, "</a:p>", &format!("</a:p><a:p>{body}</a:p>"));
    let p = Project::new("合成演示".into()).unwrap();
    assert!(p.entities().is_empty());
    let out = roundtrip_in(p, Format::Pptx, &data, keep_images(), terms);
    let xml = part(&out, SLIDE);
    let paragraph = xml.split("</a:p>").nth(1).unwrap();
    assert_eq!(paragraph.matches("[公司").count(), terms.len());
}

#[test]
fn unregistered_presentation_math() {
    unregistered_slide(
        r#"<a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">
       <m:oMathPara><m:oMath><m:r><m:t>星涧智能科技有限公司</m:t></m:r></m:oMath></m:oMathPara>
    </a14:m>"#,
        &["星涧智能科技有限公司"],
    );
}

#[test]
fn unregistered_presentation_alternate_content() {
    unregistered_slide(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main">
      <mc:Choice Requires="a14"><a:r><a:t>云涧投资有限公司。</a:t></a:r></mc:Choice>
      <mc:Fallback><a:r><a:t>栖桥发展有限公司。</a:t></a:r></mc:Fallback>
    </mc:AlternateContent>"#,
        &["云涧投资有限公司", "栖桥发展有限公司"],
    );
}

#[test]
fn unregistered_presentation_extension() {
    unregistered_slide(
        r#"<a:extLst><a:ext uri="urn:synthetic"><x:t xmlns:x="urn:synthetic">雾涧建设有限公司</x:t></a:ext></a:extLst>"#,
        &["雾涧建设有限公司"],
    );
}

fn registered_broker() -> Project {
    let mut p = project();
    p.add(
        EntityKind::Company,
        "星涧投资股份有限公司".into(),
        vec![(Form::Short, "上海证券".into())],
    )
    .unwrap();
    p
}

#[test]
fn registered_short_name_across_slide_runs_and_breaks() {
    for path in [SLIDE, "ppt/notesSlides/notesSlide1.xml"] {
        for (first, sep, second) in [
            ("上海证券拟在上海证券", "\n  ", "交易所上市。"),
            ("主承销商：上海证券", "<a:br/>", "交易所：上交所"),
            ("主承销商：上海证券", "<a:tab/>", "交易所：上交所"),
        ] {
            let data = modify(
                PPT,
                path,
                "</a:p>",
                &format!(
                    "</a:p><a:p><a:r><a:t>{first}</a:t></a:r>{sep}<a:r><a:t>{second}</a:t></a:r></a:p>"
                ),
            );
            let out = roundtrip_in(
                registered_broker(),
                Format::Pptx,
                &data,
                keep_images(),
                if sep.trim().is_empty() {
                    &[]
                } else {
                    &["上海证券"]
                },
            );
            let xml = part(&out, path);
            assert!(xml.contains(sep) && xml.contains(second));
            assert_eq!(xml.matches("简称]").count(), 1);
            assert_eq!(
                xml.matches("上海证券").count(),
                usize::from(sep.trim().is_empty())
            );
        }
    }
}

#[test]
fn registered_short_name_in_rich_cells() {
    let runs = "<r><t>上海证券拟在上海证券</t></r>\n  <r><t>交易所上市。</t></r>";
    for (path, old) in [
        (SHEET, "<t>对照</t>".to_owned()),
        ("xl/sharedStrings.xml", format!("<t>{NAME}</t>")),
    ] {
        let data = modify(EXCEL, path, &old, runs);
        let out = roundtrip_in(
            registered_broker(),
            Format::Xlsx,
            &data,
            Policy::default(),
            &[],
        );
        let xml = part(&out, path);
        assert_eq!(xml.matches("简称]").count(), 1);
        assert!(xml.contains("拟在上海证券") && xml.contains("交易所上市。"));
    }
}

#[test]
fn workbook_chart_text_box_and_comment_roundtrip() {
    let chart = "xl/charts/chart1.xml";
    let drawing = "xl/drawings/drawing1.xml";
    let comments = "xl/comments1.xml";
    let data = modify(
        EXCEL,
        chart,
        "<c:chart>",
        r#"<c:chart><c:title><c:tx><c:rich xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:bodyPr/><a:p><a:r><a:t>岚溪投资有限公司</a:t></a:r></a:p></c:rich></c:tx></c:title>"#,
    );
    let data = modify(
        &data,
        drawing,
        "</xdr:wsDr>",
        r#"<xdr:absoluteAnchor>
      <xdr:pos x="0" y="0"/><xdr:ext cx="500000" cy="200000"/>
      <xdr:sp><xdr:nvSpPr><xdr:cNvPr id="3" name="说明"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr>
      <xdr:spPr/><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>云溪建设有限公司</a:t></a:r></a:p></xdr:txBody></xdr:sp>
      <xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#,
    );
    let data = modify(
        &data,
        "[Content_Types].xml",
        "</Types>",
        r#"<Override PartName="/xl/comments1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/></Types>"#,
    );
    let data = modify(
        &data,
        "xl/worksheets/_rels/sheet2.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="../comments1.xml"/></Relationships>"#,
    );
    let data=change(&data,comments,r#"<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author/></authors><commentList><comment ref="A1" authorId="0"><text><r><t>霁溪发展有限公司</t></r></text></comment></commentList></comments>"#.as_bytes());
    let out = roundtrip(
        Format::Xlsx,
        &data,
        Policy::default(),
        &["岚溪投资有限公司", "云溪建设有限公司", "霁溪发展有限公司"],
    );
    for path in [chart, drawing, comments] {
        assert!(part(&out, path).contains("[公司"), "{path}");
    }
}

#[test]
fn readable_residue_distinguishes_broker_from_exchange_across_runs() {
    let body = "<w:p><w:r><w:t>上海证券</w:t></w:r><w:r><w:t>交易所收到</w:t></w:r>
                <w:r><w:t>上海证券</w:t></w:r><w:r><w:t>的材料。</w:t></w:r></w:p><w:sectPr>";
    let data = modify(WORD, DOC, "<w:sectPr>", body);
    let hits = registered_broker()
        .doc_scan_residue(Format::Docx, &data)
        .unwrap();
    let hit = hits
        .iter()
        .find(|h| h.part == DOC && h.original == "上海证券")
        .unwrap();
    assert_eq!(hit.count, 1);
    assert!(hit.snippet.contains("上海证券交易所收到上海证券的材料。"));
    assert!(!hit.snippet.contains("<w:") && !hit.snippet.contains("</w:"));
}

#[test]
fn public_exchange_proof_is_scoped_to_each_run_and_part() {
    let body = "<w:p><w:r><w:t>主承销商：上海证券。拟在上</w:t></w:r>
    <w:r><w:rPr><w:b/></w:rPr><w:t>海证券</w:t></w:r>
    <w:r><w:t>交易所上市。向上海证券交易所递交材料。</w:t></w:r></w:p><w:sectPr>";
    let data = modify(WORD, DOC, "<w:sectPr>", body);
    let out = roundtrip_in(registered_broker(), Format::Docx, &data, track(), &[NAME]);
    let xml = part(&out, DOC);
    assert_eq!(xml.matches("简称]").count(), 1);
    assert!(xml.contains("海证券") && xml.contains("向上海证券交易所"));
    let p = registered_broker();
    for bad in [
        modify(&out, DOC, "向上海证券交易所", "上海证券。向上海证券交易所"),
        modify(
            &out,
            DOC,
            "<w:sectPr>",
            r#"<w:p><w:r><w:t>上海证券</w:t></w:r></w:p><w:p><w:r><w:t>交易所</w:t></w:r></w:p><w:sectPr>"#,
        ),
        modify(&out, DOC, "<w:sectPr>", "<!-- 上海证券 --><w:sectPr>"),
        change(&out, "custom/extra.xml", "<x v=\"上海证券\"/>".as_bytes()),
        change(&out, "custom/extra.xml", "<x>上海证券交易所</x>".as_bytes()),
        change(&out, "word/media/image9.png", "二进制上海证券".as_bytes()),
        change(
            &out,
            "word/media/image9.png",
            &"上海证券"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        ),
    ] {
        let leaks = p.doc_scan_residue(Format::Docx, &bad).unwrap();
        assert!(
            leaks.iter().any(|h| h.original == "上海证券"),
            "必须拦截同文未获保护位置 {leaks:?}"
        );
    }
}

#[test]
fn no_exchange_exemption_across_alternate_branches_or_fields() {
    for extra in [
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="a"><a:r><a:t>上海证券</a:t></a:r></mc:Choice><mc:Fallback><a:r><a:t>交易所</a:t></a:r></mc:Fallback></mc:AlternateContent>"#,
        r#"<a:r><a:t>上海证券</a:t></a:r><a:extLst><a:ext uri="urn:synthetic"><x:t xmlns:x="urn:synthetic">交易所</x:t></a:ext></a:extLst>"#,
    ] {
        let data = modify(PPT, SLIDE, "</a:p>", &format!("</a:p><a:p>{extra}</a:p>"));
        let out = roundtrip_in(
            registered_broker(),
            Format::Pptx,
            &data,
            keep_images(),
            &["上海证券"],
        );
        assert!(part(&out, SLIDE).contains("简称]"));
    }
}

#[test]
fn institution_region_proof_never_crosses_blocks_or_exempts_hidden_text() {
    let mut p = project();
    p.add(EntityKind::Region, "南京".into(), vec![]).unwrap();
    let body = "<w:p><w:r><w:t>南京。南</w:t></w:r><w:r><w:t>京大</w:t></w:r><w:r><w:t>学。南京</w:t><w:br/><w:t>大学。</w:t></w:r></w:p><w:sectPr>";
    let data = modify(WORD, DOC, "<w:sectPr>", body);
    let policy = track();
    let opts = Options {
        included_regions: ["南京".into()].into(),
        ..Default::default()
    };
    let out = p
        .doc_export_masked(&[input(Format::Docx, &data, &policy)], &opts)
        .unwrap()
        .files
        .remove(0)
        .data;
    let xml = part(&out, DOC);
    assert_eq!(xml.matches("[地区A]").count(), 2);
    assert!(xml.contains("京大"));
    assert!(p.doc_scan_residue(Format::Docx, &out).unwrap().is_empty());
    for bad in [
        change(&out, "custom/extra.xml", "<x>南京大学</x>".as_bytes()),
        modify(
            &out,
            DOC,
            "<w:sectPr>",
            "<w:p><w:r><w:t>南京</w:t></w:r></w:p><w:p><w:r><w:t>大学</w:t></w:r></w:p><w:sectPr>",
        ),
    ] {
        assert!(
            p.doc_scan_residue(Format::Docx, &bad)
                .unwrap()
                .iter()
                .any(|h| h.original == "南京")
        );
    }
}
