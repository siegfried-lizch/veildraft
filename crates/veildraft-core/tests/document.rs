use std::io::{Cursor, Read, Write};
use veildraft_core::{
    Error,
    document::*,
    model::{AmountMode, Form, Kind as EntityKind, Project},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
const WORD: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.docx");
const EXCEL: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.xlsx");
const DOC: &str = "word/document.xml";
const BOOK: &str = "xl/workbook.xml";
const SHEET: &str = "xl/worksheets/sheet1.xml";
const S2: &str = "xl/worksheets/sheet2.xml";
const NAME: &str = "虚构Q7样本";
fn project() -> Project {
    let mut p = Project::new("合成项目".into()).unwrap();
    p.add(
        EntityKind::Company,
        NAME.into(),
        vec![(Form::Short, "合成简称".into())],
    )
    .unwrap();
    p
}
fn input<'a>(format: Format, data: &'a [u8], policy: &'a Policy) -> Input<'a> {
    Input {
        format,
        data,
        policy,
    }
}
fn part(bytes: &[u8], path: &str) -> String {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    zip.by_name(path).unwrap().read_to_string(&mut s).unwrap();
    s
}
fn change(data: &[u8], name: &str, bytes: &[u8]) -> Vec<u8> {
    change_with_options(data, name, bytes, SimpleFileOptions::default())
}
fn change_with_options(
    data: &[u8],
    name: &str,
    bytes: &[u8],
    options: SimpleFileOptions,
) -> Vec<u8> {
    let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..zip.len() {
        let f = zip.by_index(i).unwrap();
        if f.name().unwrap() != name {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.start_file(name, options).unwrap();
    out.write_all(bytes).unwrap();
    out.finish().unwrap().into_inner()
}
fn modify(data: &[u8], name: &str, from: &str, to: &str) -> Vec<u8> {
    let orig = part(data, name);
    assert!(orig.contains(from), "{from}");
    change(data, name, orig.replacen(from, to, 1).as_bytes())
}
fn raw(data: &[u8], part: &str) -> Vec<u8> {
    let mut z = ZipArchive::new(Cursor::new(data)).unwrap();
    let f = z.by_name(part).unwrap();
    let start = f.data_start().unwrap() as usize;
    data[start..start + f.compressed_size() as usize].to_vec()
}
fn track() -> Policy {
    Policy {
        revisions: Some(Revisions::Mask),
        ..Default::default()
    }
}
fn scale() -> Options {
    Options {
        mode: AmountMode::Scale,
        scale_confirmed: true,
        ..Default::default()
    }
}
#[test]
fn word_surgery_with_returned_edits() {
    let mut p = project();
    assert!(
        p.doc_export_masked(
            &[input(Format::Docx, WORD, &Policy::default())],
            &Options::default()
        )
        .is_err()
    );
    let policy = track();
    let result = p
        .doc_export_masked(&[input(Format::Docx, WORD, &policy)], &Options::default())
        .unwrap();
    let data = &result.files[0].data;
    let xml = part(data, DOC);
    assert!(xml.contains("条款&amp;[公司A]</w:t>") && xml.contains("<w:i/></w:rPr><w:t>。"));
    assert!(
        xml.contains("旧[公司A]") && xml.contains("隐藏[公司A]") && xml.contains("author=\"匿名\"")
    );
    for tag in [
        "w:headerReference",
        "w:footerReference",
        "w:pgSz",
        "w:pgMar",
    ] {
        assert!(
            xml.contains(tag),
            "请为合成 Word 补齐纸张与页边距并保留分节引用，避免 WPS 忽略页眉页脚"
        );
    }
    assert_eq!(raw(WORD, "_rels/.rels"), raw(data, "_rels/.rels"));
    for name in ["word/header1.xml", "word/footer1.xml", "word/comments.xml"] {
        assert!(part(data, name).contains("[公司A]"))
    }
    let extra = r#"<w:ins w:id="82" w:author="合成回传人"><w:r><w:t>【公司A】</w:t></w:r></w:ins><w:del w:id="83" w:author="合成回传人"><w:r><w:delText>[公司A]</w:delText></w:r></w:del></w:p>"#;
    let back = modify(data, DOC, "</w:p>", extra);
    let restored = p
        .doc_save_restored(input(Format::Docx, &back, &policy), Selection::default())
        .unwrap();
    assert_eq!(restored.report.total_variant_count, 1);
    assert_eq!(restored.report.word_revisions_preserved, Some(true));
    let xml = part(&restored.data, DOC);
    assert!(xml.contains(&extra.replace("[公司A]", NAME).replace("【公司A】", NAME)));
}
#[test]
fn excel_s1_caches_and_selected_columns() {
    let data = modify(EXCEL, SHEET, "数量", "营业收入（万元）");
    let mut policy = Policy::default();
    policy
        .columns
        .entry("Sheet1".into())
        .or_default()
        .insert("B".into());
    let mut p = project();
    let review = p
        .doc_inspect_files(&[input(Format::Xlsx, &data, &policy)])
        .remove(0)
        .unwrap();
    assert_eq!(review.risks.formulas, 13);
    assert!(review.risks.sheets[0].hidden);
    assert!(review.fragments.iter().any(|f| f.location == "Sheet1!B2"
        && f.amounts[0].unit == veildraft_core::amount::Unit::TenThousand));
    // 透视表结果仍是原文，未勾选时必须阻断。
    assert!(matches!(
        p.doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &scale()),
        Err(Error::Leaks(_))
    ));
    assert!(p.batches().is_empty());
    let data = modify(&data, S2, "求和项:数量", "营业收入（万元）");
    policy
        .columns
        .entry("Sheet2".into())
        .or_default()
        .insert("E".into());
    let res = p
        .doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &scale())
        .unwrap();
    let masked = &res.files[0].data;
    assert_eq!(res.files[0].amounts, 4);
    let mut archive = ZipArchive::new(Cursor::new(masked)).unwrap();
    assert_eq!(
        archive.by_name(BOOK).unwrap().system(),
        zip::System::Unix,
        "请保留原工作簿部件的 ZIP 创建系统，避免平台默认值改变整包摘要"
    );
    assert!(part(masked, BOOK).contains("fullCalcOnLoad=\"1\""));
    assert!(!part(masked, S2).contains("73132"));
    assert!(!part(masked, "xl/charts/chart1.xml").contains("Cache>"));
    assert!(!part(masked, "xl/pivotCache/pivotCacheDefinition1.xml").contains("73129"));
    assert!(!part(masked, "xl/pivotCache/pivotCacheRecords1.xml").contains("73129"));
    let formulas = |s: String| {
        s.split("<f>")
            .skip(1)
            .map(|s| s.split("</f>").next().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(formulas(part(masked, S2)), formulas(part(EXCEL, S2)));
    assert_eq!(
        raw(EXCEL, "xl/drawings/drawing1.xml"),
        raw(masked, "xl/drawings/drawing1.xml")
    );
    let restored = p
        .doc_preview_restore(
            input(Format::Xlsx, masked, &Policy::default()),
            Selection::default(),
        )
        .unwrap();
    assert!(part(&restored.data, SHEET).contains("<v>73129</v>"));
    assert!(restored.report.suspect_items.is_empty());
}
#[test]
fn strict_codecs_and_line_endings() {
    for original in ["合成简称\r\n报酬120元\n\r", "合成简称\r\n报酬120元\n\r𠀀"] {
        let mut cases = vec![
            original.as_bytes().to_vec(),
            [b"\xef\xbb\xbf".as_slice(), original.as_bytes()].concat(),
            encoding_rs::GB18030.encode(original).0.into_owned(),
        ];
        for le in [true, false] {
            cases.push(
                std::iter::once(0xfeffu16)
                    .chain(original.encode_utf16())
                    .flat_map(|n| if le { n.to_le_bytes() } else { n.to_be_bytes() })
                    .collect(),
            )
        }
        for bytes in cases {
            let mut p = project();
            let policy = Policy::default();
            let out = p
                .doc_export_masked(&[input(Format::Txt, &bytes, &policy)], &Options::default())
                .unwrap();
            let restored = p
                .doc_preview_restore(
                    input(Format::Txt, &out.files[0].data, &policy),
                    Selection::default(),
                )
                .unwrap();
            assert_eq!(restored.data, bytes);
        }
    }
    for name in ["broken.doc", "macro.XLSM", "old.xls"] {
        assert!(matches!(Format::parse(name), Err(Error::Legacy)))
    }
}
#[test]
fn variants_suspects_and_inferred_amounts() {
    let mut p = project();
    let text = "虚构Q7样本，货款120元，注册资本500万元。";
    let out = p.text_mask_inline(text, &scale(), true).unwrap();
    let masked = String::from_utf8(out.data).unwrap();
    assert!(masked.contains("[金额1]"));
    let reply = format!(
        "{masked} 【公司A】 ［公司A］ [ 公司A ] [公司A的简称] 公司A、B Company A 公司A [公司Z] [金额99] 新增330元"
    );
    let result = p
        .text_restore_inline(&reply, Selection::default(), false)
        .unwrap();
    assert_eq!(result.report.total_exact_count, 3);
    assert_eq!(result.report.total_variant_count, 4);
    assert_eq!(result.report.total_suspect_count, 6);
    assert_eq!(
        result.report.suspect_items.last().unwrap().kind,
        Kind::ScaledAmountInferred
    );
    assert!(String::from_utf8(result.data).unwrap().starts_with(text));
    p.text_mask_inline("其他金额600元", &scale(), true).unwrap();
    assert!(matches!(
        p.text_restore_inline("货款700元", Selection::default(), true),
        Err(Error::Selection(_))
    ));
}
#[test]
fn red_team_unknown_parts_comments_and_binary() {
    let p = project();
    let out = p
        .doc_preview_mask(&[input(Format::Docx, WORD, &track())], &Options::default())
        .unwrap();
    let clean = &out.files[0].data;
    for leak in [
        "<x><!--虚构Q7样本--></x>",
        "<x a='虚 构Ｑ７样本'/>",
        "<x><a>虚构&#81;</a><b>7样本</b></x>",
        "<x>虚构\u{200b}Q7样本</x>",
    ] {
        let data = change(clean, "custom/foo.xml", leak.as_bytes());
        let hits = p.doc_scan_residue(Format::Docx, &data).unwrap();
        assert!(hits.iter().any(|h| h.part == "custom/foo.xml"));
        assert!(matches!(
            p.doc_preview_mask(&[input(Format::Docx, &data, &track())], &Options::default()),
            Err(Error::Conflict { .. }) | Err(Error::Leaks(_))
        ));
    }
    let data = change(
        clean,
        "custom/unknown.dat",
        &NAME
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    assert!(!p.doc_scan_residue(Format::Docx, &data).unwrap().is_empty());
    for name in ["word/media/image1.png", "word/embeddings/oleObject1.bin"] {
        let data = change(WORD, name, b"synthetic");
        assert!(matches!(
            p.doc_preview_mask(&[input(Format::Docx, &data, &track())], &Options::default()),
            Err(Error::Risk { .. })
        ));
        let policy = Policy {
            strip_ole: true,
            images: Some(Images::Remove),
            revisions: Some(Revisions::Strip),
            ..Default::default()
        };
        let out = p
            .doc_preview_mask(&[input(Format::Docx, &data, &policy)], &Options::default())
            .unwrap();
        assert!(!part(&out.files[0].data, DOC).contains("w:delText"));
        assert!(
            ZipArchive::new(Cursor::new(&out.files[0].data))
                .unwrap()
                .by_name(name)
                .is_err()
        );
    }
}

#[cfg(feature = "pdf")]
fn synthetic_pdf(mapped: bool, text: bool) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let mut font = dictionary! {"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"};
    if mapped {
        let cmap=b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n1 beginbfrange\n<20> <7E> <0020>\nendbfrange\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
        let id = doc.add_object(Stream::new(dictionary! {}, cmap.to_vec()));
        font.set("ToUnicode", id);
    }
    let font_id = doc.add_object(font);
    let commands = if text {
        b"BT /F1 18 Tf 20 70 Td (TESTQ7) Tj ET".to_vec()
    } else {
        b"q 1 0 0 1 0 0 cm Q".to_vec()
    };
    let content = doc.add_object(Stream::new(dictionary! {}, commands));
    let page=doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),200.into(),120.into()],"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font_id}},"Contents"=>content});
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
#[test]
#[cfg(feature = "pdf")]
fn missing_pdfium_never_falls_back() {
    if std::env::var_os("VEILDRAFT_TEST_PDFIUM").is_some() {
        return;
    }
    let data = synthetic_pdf(true, true);
    assert!(matches!(
        project().doc_preview_mask(
            &[input(Format::Pdf, &data, &Policy::default())],
            &Options::default()
        ),
        Err(Error::Pdfium)
    ));
}
#[test]
#[ignore = "需指定经核对的本机 PDFium 运行库"]
#[cfg(feature = "pdf")]
fn pdfium_text_and_pixels() {
    use lopdf::Document;
    init_pdfium();
    let mut p = project();
    p.add(EntityKind::Sensitive, "TESTQ7".into(), vec![])
        .unwrap();
    let mut policy = Policy::default();
    for data in [synthetic_pdf(false, true), synthetic_pdf(true, false)] {
        p.doc_inspect_files(&[input(Format::Pdf, &data, &policy)])
            .remove(0)
            .unwrap();
    }
    // 普通电子公告常以非符号 TrueType + 明确的 WinAnsi 编码表示西文。
    for (flags, encoding, supported) in [
        (32, "WinAnsiEncoding", true),
        (32, "MacRomanEncoding", true),
        (4, "WinAnsiEncoding", false),
        (36, "WinAnsiEncoding", false),
        (0, "WinAnsiEncoding", false),
        (32, "CustomEncoding", false),
    ] {
        let mut doc = Document::load_mem(&synthetic_pdf(false, true)).unwrap();
        let desc = doc.add_object(
            lopdf::dictionary! {"Type"=>"FontDescriptor","Flags"=>flags,"FontName"=>"Arial"},
        );
        for obj in doc.objects.values_mut() {
            if let Ok(font) = obj.as_dict_mut()
                && font.has(b"BaseFont")
            {
                font.set("Subtype", "TrueType");
                font.set("BaseFont", "Arial");
                font.set("Encoding", encoding);
                font.set("FontDescriptor", desc);
            }
        }
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        let result =
            p.doc_preview_mask(&[input(Format::Pdf, &bytes, &policy)], &Options::default());
        if supported {
            let preview = result.expect("请按描述符识别显式 WinAnsi 非符号 TrueType 字体");
            assert_eq!(preview.files[0].data, "[敏感词A]".as_bytes());
        } else {
            assert!(
                matches!(result, Err(Error::Scanned(_))),
                "符号字体、标志不明确或自定义编码不能绕过映射检查"
            );
        }
    }
    let mut invalid = Document::load_mem(&synthetic_pdf(false, true)).unwrap();
    for obj in invalid.objects.values_mut() {
        if let Ok(dict) = obj.as_dict_mut()
            && dict.has(b"BaseFont")
        {
            dict.set("BaseFont", "CustomFont");
        }
    }
    let mut data = vec![];
    invalid.save_to(&mut data).unwrap();
    assert!(
        matches!(p.doc_preview_mask(&[input(Format::Pdf,&data,&policy)],&Options::default()),Err(Error::Scanned(pages)) if pages==[1])
    );
    let original = synthetic_pdf(true, true);
    let out = p
        .doc_export_masked(
            &[input(Format::Pdf, &original, &policy)],
            &Options::default(),
        )
        .unwrap();
    assert_eq!(out.files[0].data, "[敏感词A]".as_bytes());
    assert_eq!(
        p.doc_preview_restore(
            input(Format::Txt, &out.files[0].data, &policy),
            Selection::default()
        )
        .unwrap()
        .data,
        b"TESTQ7"
    );
    for dpi in [200, 250, 300] {
        policy.pdf = PdfMode::Blackout(dpi);
        let out = p
            .doc_preview_mask(
                &[input(Format::Pdf, &original, &policy)],
                &Options::default(),
            )
            .unwrap();
        let data = &out.files[0].data;
        let doc = Document::load_mem(data).unwrap();
        let id = doc.get_pages()[&1];
        let images = doc.get_page_images(id).unwrap();
        let image = &images[0];
        assert!((image.width - 200 * i64::from(dpi) / 72).abs() <= 1);
        let bytes = doc
            .get_object(image.id)
            .unwrap()
            .as_stream()
            .unwrap()
            .get_plain_content()
            .unwrap();
        let pos = |x: usize, y: usize| {
            (y * dpi as usize / 72 * image.width as usize + x * dpi as usize / 72) * 3
        };
        assert_eq!(&bytes[pos(24, 43)..][..3], &[0; 3]);
        assert_eq!(&bytes[pos(142, 43)..][..3], &[255; 3]);
        assert!(doc.get_page_fonts(id).unwrap().is_empty());
        assert!(!doc.trailer.has(b"Info") && !data.windows(6).any(|w| w == b"TESTQ7"));
    }
}

#[test]
fn arrays_missing_calc_and_formula_leaks() {
    let wb = modify(
        EXCEL,
        BOOK,
        r#"<calcPr calcId="191029" calcMode="auto" fullCalcOnLoad="0"/>"#,
        "",
    );
    let wb = modify(&wb, S2, "<f>SUM", r#"<f t="array" ref="B2:C2">SUM"#);
    let wb = modify(
        &wb,
        S2,
        r#"<c r="D2""#,
        r#"<c r="C2"><v>44888</v></c><c r="D2""#,
    );
    let p = project();
    let policy = Policy::default();
    let result = p
        .doc_preview_mask(&[input(Format::Xlsx, &wb, &policy)], &Options::default())
        .unwrap();
    let data = &result.files[0].data;
    assert!(part(data, BOOK).contains(r#"<calcPr fullCalcOnLoad="1"/><pivotCaches>"#));
    assert!(!part(data, S2).contains("44888"));
    for leak in [
        "&quot;虚构Q7样本&quot;",
        "&quot;private@test.invalid&quot;",
        "WEBSERVICE(&quot;https://example.invalid&quot;)",
    ] {
        let corrupted = modify(EXCEL, S2, "SUM(Sheet1!B2:B3)", leak);
        assert!(
            p.doc_preview_mask(
                &[input(Format::Xlsx, &corrupted, &policy)],
                &Options::default()
            )
            .is_err()
        );
    }
}
#[test]
fn restore_excel_mask_after_string_storage_changes() {
    let data = modify(EXCEL, SHEET, "数量", "注册资本（元）");
    let data = modify(&data, S2, "求和项:数量", "注册资本（元）");
    let mut policy = Policy::default();
    for (sheet, col) in [("Sheet1", "B"), ("Sheet2", "E")] {
        policy
            .columns
            .entry(sheet.into())
            .or_default()
            .insert(col.into());
    }
    let mut p = project();
    let out = p
        .doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &scale())
        .unwrap();
    assert_eq!(out.files[0].anchors, 4);
    let back = modify(
        &out.files[0].data,
        SHEET,
        r#"<c t="str" r="B2"><v>[金额1]</v></c>"#,
        r#"<c r="B2" t="s"><v>1</v></c>"#,
    );
    let back = modify(
        &back,
        "xl/sharedStrings.xml",
        "</sst>",
        "<si><t>[金额1]</t></si></sst>",
    );
    let back = modify(
        &back,
        SHEET,
        r#"<c t="str" r="B3"><v>[金额2]</v></c>"#,
        r#"<c r="B3" t="inlineStr"><is><t>【金额2】</t></is></c>"#,
    );
    let result = p
        .doc_preview_restore(
            input(Format::Xlsx, &back, &Policy::default()),
            Selection::default(),
        )
        .unwrap();
    let xml = part(&result.data, SHEET);
    assert!(
        xml.contains(r#"r="B2" t="n"><v>73129</v>"#) && xml.contains(r#"r="B3" t="n"><v>3</v>"#)
    );
}
#[test]
fn external_and_metadata_require_disposition() {
    let p = project();
    let ext = modify(
        WORD,
        "word/_rels/document.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="ext" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" TargetMode="External" Target="file:///synthetic.xlsx"/></Relationships>"#,
    );
    assert!(
        p.doc_preview_mask(&[input(Format::Docx, &ext, &track())], &Options::default())
            .is_err()
    );
    let leaked = change(WORD, "customXml/item1.xml", b"<a>private@test.invalid</a>");
    let clean = p
        .doc_preview_mask(
            &[input(Format::Docx, &leaked, &track())],
            &Options::default(),
        )
        .unwrap();
    assert!(
        ZipArchive::new(Cursor::new(&clean.files[0].data))
            .unwrap()
            .by_name("customXml/item1.xml")
            .is_err()
    );
    let out = p
        .doc_preview_mask(&[input(Format::Docx, WORD, &track())], &Options::default())
        .unwrap();
    for path in [
        "docProps/core.xml",
        "docProps/app.xml",
        "docProps/custom.xml",
    ] {
        let xml = part(&out.files[0].data, path);
        assert_eq!(
            roxmltree::Document::parse(&xml)
                .unwrap()
                .root_element()
                .children()
                .filter(|n| n.is_element())
                .count(),
            0
        );
    }
}
#[test]
fn one_batch_across_files_with_fresh_ner_and_rollback() {
    let mut p = Project::new("合成项目".into()).unwrap();
    let policy = Policy::default();
    let inputs = [
        input(
            Format::Txt,
            "云岚合成有限公司（以下简称“合成云”），货款260元".as_bytes(),
            &policy,
        ),
        input(Format::Md, "合成云，尾款260元".as_bytes(), &policy),
    ];
    assert!(matches!(
        p.doc_export_masked(
            &inputs,
            &Options {
                mode: AmountMode::Scale,
                ..Default::default()
            }
        ),
        Err(Error::ScaleRisk)
    ));
    let out = p.doc_export_masked(&inputs, &scale()).unwrap();
    assert_eq!(p.batches().len(), 1);
    assert_eq!(
        p.batches()[0].amounts[0].exported,
        p.batches()[0].amounts[1].exported
    );
    assert!(String::from_utf8_lossy(&out.files[1].data).starts_with("[公司A简称]"));
    for (f, src) in out.files.iter().zip(inputs) {
        let restored = p
            .doc_preview_restore(input(f.format, &f.data, &policy), Selection::default())
            .unwrap();
        assert_eq!(restored.data, src.data);
    }
    assert!(
        p.text_mask_inline("[ 公司A ]", &Options::default(), true)
            .is_err()
    );
    assert_eq!(p.batches().len(), 1);
}

#[test]
fn preview_commit_reuses_factor_or_rejects_stale_state() {
    let mut p = project();
    let policy = Policy::default();
    let data = input(Format::Txt, "营业收入123456元".as_bytes(), &policy);
    let preview = p.doc_preview_mask(&[data], &scale()).unwrap();
    assert!(p.batches().is_empty());
    let expected = preview.files[0].data.clone();
    assert_eq!(preview.commit(&mut p).unwrap().files[0].data, expected);
    let stale = p.doc_preview_mask(&[data], &scale()).unwrap();
    p.add(EntityKind::Person, "合成人乙".into(), vec![])
        .unwrap();
    assert!(matches!(stale.commit(&mut p), Err(Error::Stale)));
    assert_eq!(p.batches().len(), 1);
}
#[test]
fn zip_raw_comment_and_public_exception_are_scoped() {
    let mut p = project();
    let file = p
        .doc_export_masked(&[input(Format::Docx, WORD, &track())], &Options::default())
        .unwrap()
        .files
        .remove(0);
    let mut bytes = file.data;
    let n = bytes.len();
    assert_eq!(&bytes[n - 2..], &[0, 0]);
    bytes.truncate(n - 2);
    let marker = "虚 构Ｑ７样 本";
    bytes.extend((marker.len() as u16).to_le_bytes());
    bytes.extend(marker.as_bytes());
    assert!(
        p.doc_scan_residue(Format::Docx, &bytes)
            .unwrap()
            .iter()
            .any(|h| h.part == "ZIP")
    );
    let policy = track();
    let unknown = change(
        WORD,
        "customXml/item1.xml",
        format!("<x>{marker}</x>").as_bytes(),
    );
    let opts = Options {
        public: [NAME.into()].into(),
        ..Default::default()
    };
    assert!(
        p.doc_preview_mask(&[input(Format::Docx, &unknown, &policy)], &opts)
            .is_ok()
    );
    let more = change(&unknown, "custom/item2.xml", "<x>合成简称</x>".as_bytes());
    assert!(matches!(
        p.doc_preview_mask(&[input(Format::Docx, &more, &policy)], &opts),
        Err(Error::Leaks(_))
    ));
}

#[test]
fn escaped_xml_byte_boundaries_and_bad_packages() {
    let word = modify(WORD, DOC, "条款&amp;虚构", "条款&#38;&#x865A;构");
    let p = project();
    let out = p
        .doc_preview_mask(&[input(Format::Docx, &word, &track())], &Options::default())
        .unwrap();
    assert!(part(&out.files[0].data, DOC).contains("条款&#38;[公司A]"));
    for bytes in [b"PK".as_slice(), &WORD[..WORD.len() / 2], EXCEL] {
        assert!(
            p.doc_preview_mask(&[input(Format::Docx, bytes, &track())], &Options::default())
                .is_err()
        );
    }
    let macro_book = change(EXCEL, "xl/vbaProject.bin", b"synthetic");
    assert!(matches!(
        p.doc_preview_mask(
            &[input(Format::Xlsx, &macro_book, &Policy::default())],
            &Options::default()
        ),
        Err(Error::Legacy)
    ));
}

#[test]
fn pivot_dictionary_keeps_distinct_indices_without_original_values() {
    let mut p = project();
    let output = p
        .doc_export_masked(
            &[input(Format::Xlsx, EXCEL, &Policy::default())],
            &Options::default(),
        )
        .unwrap();
    let data = &output.files[0].data;
    let xml = part(data, "xl/pivotCache/pivotCacheDefinition1.xml");
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let dictionary = doc
        .descendants()
        .find(|n| n.has_tag_name("sharedItems"))
        .unwrap();
    let items: Vec<_> = dictionary.children().filter(|n| n.is_element()).collect();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|n| n.has_tag_name("s") && n.attribute("v").is_some()),
        "请给透视表共享项生成互异占位符，重复空值会让 Excel 删除整张透视表"
    );
    assert_ne!(items[0].attribute("v"), items[1].attribute("v"));
    assert!(!xml.contains(NAME) && !xml.contains("对照") && !xml.contains("73129"));
    assert_eq!(doc.root_element().attribute("refreshOnLoad"), Some("1"));
    let records = part(data, "xl/pivotCache/pivotCacheRecords1.xml");
    assert!(records.contains(r#"<x v="0"/>"#) && records.contains(r#"<x v="1"/>"#));
    assert!(!records.contains("73129"));
    let table = "xl/pivotTables/pivotTable1.xml";
    assert_eq!(raw(EXCEL, table), raw(data, table));
}

#[test]
fn returned_workbook_drops_regenerated_tag_caches_before_restore() {
    let mut p = project();
    let output = p
        .doc_export_masked(
            &[input(Format::Xlsx, EXCEL, &Policy::default())],
            &Options::default(),
        )
        .unwrap();
    let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
    let chart = "xl/charts/chart1.xml";
    let mut back = output.files[0].data.clone();
    for name in [cache, chart] {
        back = change(
            &back,
            name,
            part(EXCEL, name).replace(NAME, "[公司A]").as_bytes(),
        );
    }
    assert!(matches!(
        p.doc_scan_residue(Format::Xlsx, &back),
        Err(Error::Risk { .. })
    ));
    let restored = p
        .doc_preview_restore(
            input(Format::Xlsx, &back, &Policy::default()),
            Selection::default(),
        )
        .unwrap();
    for name in [cache, chart] {
        assert!(
            !part(&restored.data, name).contains("[公司A]"),
            "请清理客户端重算后留在图表或透视缓存的代号"
        );
    }
    assert!(part(&restored.data, cache).contains("refreshOnLoad=\"1\""));
    assert!(part(&restored.data, "xl/sharedStrings.xml").contains(NAME));
    let linked = modify(
        &back,
        cache,
        "<worksheetSource ",
        r#"<worksheetSource r:id="rId7" "#,
    );
    assert!(
        matches!(
            p.doc_preview_restore(
                input(Format::Xlsx, &linked, &Policy::default()),
                Selection::default()
            ),
            Err(Error::Risk { .. })
        ),
        "外部透视源不得在还原后自动刷新"
    );
}

#[test]
fn retained_regions_are_allowed_but_selected_regions_in_hidden_parts_block() {
    let data = modify(WORD, DOC, "条款", "江苏省");
    let data = change(&data, "custom/region.xml", "<x>江苏省</x>".as_bytes());
    let mut p = project();
    let policy = track();
    let docs = [input(Format::Docx, &data, &policy)];
    let kept = p.doc_export_masked(&docs, &Options::default()).unwrap();
    assert!(part(&kept.files[0].data, DOC).contains("江苏省"));
    let opts = Options {
        included_regions: ["江苏省".into()].into(),
        ..Default::default()
    };
    assert!(
        matches!(p.doc_export_masked(&docs,&opts),Err(Error::Leaks(hits)) if hits.iter().any(|h|h.part=="custom/region.xml"))
    );
    let clean = change(&data, "custom/region.xml", b"<x/>");
    let result = p
        .doc_export_masked(&[input(Format::Docx, &clean, &policy)], &opts)
        .unwrap();
    assert!(part(&result.files[0].data, DOC).contains("[地区A]"));
}

#[path = "securities/cases.rs"]
mod cases;

// 先取已剥离审阅信息和公式缓存的合成载体，确保对照只包含证券替换。
fn clean_carrier(format: Format, src: &[u8]) -> Vec<u8> {
    Project::new("合成载体".into())
        .unwrap()
        .doc_export_masked(&[input(format, src, &track())], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data
}

#[test]
fn rewritten_part_keeps_zip_system_across_platforms() {
    let clean = clean_carrier(Format::Docx, WORD);
    let xml = part(&clean, DOC).replacen(
        "<w:body>",
        "<w:body><w:p><w:r><w:t>合成标记Q7</w:t></w:r></w:p>",
        1,
    );
    for system in [zip::System::Dos, zip::System::Unix] {
        let src = change_with_options(
            &clean,
            DOC,
            xml.as_bytes(),
            SimpleFileOptions::default().system(system),
        );
        let mut p = Project::new("合成跨平台往返".into()).unwrap();
        p.add(EntityKind::Sensitive, "合成标记Q7".into(), vec![])
            .unwrap();
        let masked = p
            .doc_export_masked(&[input(Format::Docx, &src, &track())], &Options::default())
            .unwrap()
            .files
            .remove(0)
            .data;
        assert!(!part(&masked, DOC).contains("合成标记Q7"));
        let mut archive = ZipArchive::new(Cursor::new(&masked)).unwrap();
        assert_eq!(
            archive.by_name(DOC).unwrap().system(),
            system,
            "请继承源部件的 ZIP 创建系统，不要使用宿主平台默认值"
        );
        let restored = p
            .doc_save_restored(input(Format::Docx, &masked, &track()), Selection::default())
            .unwrap();
        assert!(restored.data == src, "请保持 {system:?} 文档的逐字节往返");
    }
}

#[test]
fn securities_in_native_tables_and_returned_files() {
    const SST: &str = "xl/sharedStrings.xml";
    let row = |name: &str, code: &str| {
        format!(
            "<w:tr><w:tc><w:p><w:r><w:t>{name}</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>{code}</w:t></w:r></w:p></w:tc></w:tr>"
        )
    };
    let word = modify(
        &clean_carrier(Format::Docx, WORD),
        DOC,
        "</w:tbl>",
        &format!(
            "</w:tbl><w:tbl><w:tblGrid><w:gridCol/><w:gridCol/></w:tblGrid>{}{}</w:tbl>",
            row("股票简称", "股票代码"),
            row("星桥幻羽", "688991")
        ),
    );
    let excel = modify(
        &clean_carrier(Format::Xlsx, EXCEL),
        SHEET,
        "类别",
        "股票简称",
    );
    let excel = modify(&excel, SHEET, "数量", "股票代码");
    let excel = modify(
        &excel,
        SHEET,
        r#"<c r="B2"><v>73129"#,
        r#"<c r="B2" t="n"><v>688991"#,
    );
    let excel = modify(&excel, SST, NAME, "星桥幻羽");
    let txt = "股票简称\t股票代码\r\n星桥幻羽\t688991\r\n";
    for (format, src, paths) in [
        (Format::Docx, word.as_slice(), vec![DOC]),
        (Format::Xlsx, excel.as_slice(), vec![SHEET, SST]),
        (Format::Txt, txt.as_bytes(), vec![]),
    ] {
        let mut p = Project::new("合成证券表格".into()).unwrap();
        let policy = track();
        let file = input(format, src, &policy);
        let inspected = p.doc_inspect_files(&[file]).pop().unwrap().unwrap();
        let words: std::collections::BTreeSet<_> = inspected
            .fragments
            .iter()
            .flat_map(|b| b.candidates.hits.iter().map(|h| &b.text[h.start..h.end]))
            .collect();
        assert!(
            words.contains("星桥幻羽") && words.contains("688991"),
            "{format:?} {words:?}"
        );
        let mut plan = MaskPlan::new(&p).unwrap();
        plan.include(inspected.file, &inspected.fragments).unwrap();
        for word in ["星桥幻羽", "688991"] {
            assert!(
                plan.tag(word).is_some(),
                "摘要预登记须保留 {format:?} 表头语境，缺少 {word}"
            );
        }
        let exported = p.doc_export_masked(&[file], &Options::default()).unwrap();
        let data = &exported.files[0].data;
        assert!(p.doc_scan_residue(format, data).unwrap().is_empty());
        let restored = p
            .doc_save_restored(input(format, data, &policy), Selection::default())
            .unwrap();
        assert!(restored.report.total_exact_count >= 2);
        assert!(restored.data == src, "请保持 {format:?} 逐字节往返");
        for path in paths {
            let xml = part(data, path);
            assert!(!xml.contains("星桥幻羽") && !xml.contains("688991"));
        }
        if format != Format::Txt {
            let tampered = change(data, "customXml/secret.xml", "<t>星桥幻羽</t>".as_bytes());
            assert!(!p.doc_scan_residue(format, &tampered).unwrap().is_empty());
        }
    }
}

#[test]
fn earlier_stock_field_obeys_later_definition() {
    let data = modify(
        WORD,
        DOC,
        "<w:body>",
        "<w:body><w:p><w:r><w:t>证券简称：云舟科技。</w:t></w:r></w:p><w:p><w:r><w:t>云舟科技股份有限公司（以下简称“云舟科技”）。</w:t></w:r></w:p>",
    );
    let mut p = Project::new("合成跨段".into()).unwrap();
    let inspection = p
        .doc_inspect_files(&[input(Format::Docx, &data, &track())])
        .pop()
        .unwrap()
        .unwrap();
    assert!(
        inspection
            .fragments
            .iter()
            .find(|f| f.text.starts_with("证券简称"))
            .unwrap()
            .candidates
            .hits
            .iter()
            .any(|h| h.kind == "alias")
    );
    let mut plan = MaskPlan::new(&p).unwrap();
    plan.include(inspection.file, &inspection.fragments)
        .expect("须保留跨段释义，不能把股票简称先登记为独立标识");
    let result = plan
        .preview(
            &p,
            &[input(Format::Docx, &data, &track())],
            &Options::default(),
        )
        .unwrap()
        .commit(&mut p)
        .unwrap();
    assert!(part(&result.files[0].data, DOC).contains("证券简称：[公司A简称]。"));
}

#[test]
fn security_corpus_roundtrip() {
    let w = clean_carrier(Format::Docx, WORD);
    let x = clean_carrier(Format::Xlsx, EXCEL);
    for (index, line) in include_str!("securities.txt").lines().enumerate() {
        let (text, gold) = cases::parse(line);
        let doc = modify(
            &w,
            DOC,
            "<w:body>",
            &format!("<w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p>"),
        );
        let book = modify(
            &x,
            SHEET,
            "</sheetData>",
            &format!(
                r#"<row r="7"><c r="E7" t="inlineStr"><is><t>{text}</t></is></c></row></sheetData>"#
            ),
        );
        for (format, data) in [
            (Format::Txt, text.as_bytes()),
            (Format::Docx, doc.as_slice()),
            (Format::Xlsx, book.as_slice()),
        ] {
            let mut p = Project::new("合成验证".into()).unwrap();
            let policy = track();
            let file = input(format, data, &policy);
            let result = p
                .doc_export_masked(&[file], &Options::default())
                .unwrap_or_else(|e| panic!("{} {line} {format:?} {e:?}", index + 1));
            let masked = &result.files[0].data;
            assert!(
                p.doc_scan_residue(format, masked).unwrap().is_empty(),
                "{line} {format:?}"
            );
            for (a, b, _) in &gold {
                assert!(
                    p.entities()
                        .iter()
                        .any(|e| e.aliases.iter().any(|q| q.original == text[*a..*b])),
                    "{line} {format:?}"
                );
            }
            let restored = p
                .doc_save_restored(input(format, masked, &policy), Selection::default())
                .unwrap();
            assert!(restored.data == data, "{} {line} {format:?}", index + 1);
        }
    }
}

#[test]
fn generic_short_name_column_needs_a_security_header_on_the_same_row() {
    let word = modify(
        WORD,
        DOC,
        "</w:tbl>",
        "</w:tbl><w:tbl><w:tr><w:tc><w:p><w:r><w:t>简称</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>数量</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>幻岚次</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>189815</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
    );
    let excel = modify(EXCEL, SHEET, "类别", "简称");
    let excel = modify(&excel, SHEET, "73129", "189815");
    let excel = modify(&excel, "xl/sharedStrings.xml", NAME, "幻岚次");
    for (format, data, path) in [(Format::Docx, word, DOC), (Format::Xlsx, excel, SHEET)] {
        for financial in [false, true] {
            let src = if financial {
                modify(&data, path, "数量", "债项代码")
            } else {
                data.clone()
            };
            let mut p = Project::new("简称表头".into()).unwrap();
            let policy = track();
            let file = input(format, &src, &policy);
            let inspection = p.doc_inspect_files(&[file]).pop().unwrap().unwrap();
            let name = inspection
                .fragments
                .iter()
                .find(|f| f.text == "幻岚次")
                .unwrap();
            assert_eq!(
                name.candidates.hits.len(),
                usize::from(financial),
                "{format:?}"
            );
            let masked = p.doc_export_masked(&[file], &Options::default()).unwrap();
            assert_eq!(
                p.entities()
                    .iter()
                    .any(|e| e.aliases.iter().any(|a| a.original == "幻岚次")),
                financial
            );
            assert!(
                p.doc_scan_residue(format, &masked.files[0].data)
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

const PPT: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.pptx");
const CSV: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.csv");
const SLIDE: &str = "ppt/slides/slide1.xml";
fn keep_images() -> Policy {
    Policy {
        images: Some(Images::KeepConfirmed),
        ..Default::default()
    }
}

#[test]
fn pptx_exact_and_edited_returns() {
    let mut p = project();
    let policy = keep_images();
    let src = input(Format::Pptx, PPT, &policy);
    let info = p.doc_inspect_files(&[src]).remove(0).unwrap();
    assert_eq!(info.risks.images.len(), 1);
    assert_eq!(info.risks.comments, 1);
    assert_eq!(info.risks.chart_caches, 2);
    assert_eq!(info.risks.notes_slides, 1);
    assert_eq!(
        info.fragments
            .iter()
            .filter(|b| b.text.contains(NAME))
            .count(),
        4
    );
    let masked = p.doc_export_masked(&[src], &Options::default()).unwrap();
    let bytes = &masked.files[0].data;
    let xml = part(bytes, SLIDE);
    assert_eq!(xml.matches("[公司A]").count(), 2);
    for fragment in [
        "合成&#38;",
        "b=\"1\"",
        "<p:timing>",
        "x=\"150\"",
        "ppaction://hlinksldjump",
    ] {
        assert!(xml.contains(fragment));
    }
    assert!(!xml.contains("r:id=\"ext\""));
    assert!(!part(bytes, "ppt/slides/_rels/slide1.xml.rels").contains("External"));
    assert!(!part(bytes, "ppt/charts/chart1.xml").contains("Cache"));
    assert!(!part(bytes, "ppt/commentAuthors.xml").contains("审阅甲零"));
    assert!(!part(bytes, "docProps/core.xml").contains("creator"));
    for path in [
        "ppt/notesSlides/notesSlide1.xml",
        "ppt/comments/comment1.xml",
    ] {
        assert!(part(bytes, path).contains("[公司A]"));
    }
    for path in [
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/theme/theme1.xml",
        "ppt/media/image1.svg",
    ] {
        assert_eq!(raw(PPT, path), raw(bytes, path));
    }
    let restore = |data: &[u8]| {
        p.doc_preview_restore(input(Format::Pptx, data, &policy), Selection::default())
            .unwrap()
            .data
    };
    assert_eq!(restore(bytes), PPT);
    let edited = modify(bytes, SLIDE, "后文", "回传改动");
    let xml = part(&restore(&edited), SLIDE);
    assert!(xml.contains(NAME) && xml.contains("回传改动"));
}

#[test]
fn pptx_rejects_leaks_and_requires_risk_choices() {
    let mut p = project();
    let mut policy = Policy::default();
    let export = |p: &mut Project, bytes: &[u8], policy: &Policy| {
        p.doc_export_masked(&[input(Format::Pptx, bytes, policy)], &Options::default())
    };
    assert!(matches!(
        export(&mut p, PPT, &policy),
        Err(Error::Risk { .. })
    ));
    policy.images = Some(Images::Remove);
    policy.strip_ole = true;
    let sheet = change(PPT, "ppt/embeddings/book.xlsx", EXCEL);
    assert!(matches!(
        export(&mut p, &sheet, &policy),
        Err(Error::Risk {
            kind: veildraft_core::RiskKind::Workbook,
            ..
        })
    ));
    let split = modify(
        PPT,
        "ppt/slideMasters/slideMaster1.xml",
        "/>",
        "><a:p><a:r><a:t>虚构</a:t></a:r><a:r><a:t>Q7样本</a:t></a:r></a:p></p:sldMaster>",
    );
    assert!(matches!(
        export(&mut p, &split, &policy),
        Err(Error::Leaks(_))
    ));
    let hidden = change(
        PPT,
        "ppt/media/leak.png",
        &NAME
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    );
    assert!(matches!(
        export(&mut p, &hidden, &keep_images()),
        Err(Error::Leaks(_))
    ));
    assert!(p.batches().is_empty());
    let ole = change(PPT, "ppt/embeddings/object.bin", b"synthetic");
    assert!(matches!(
        export(&mut p, &ole, &keep_images()),
        Err(Error::Risk { .. })
    ));
    let masked = export(&mut p, &ole, &policy).unwrap();
    let data = &masked.files[0].data;
    assert!(!part(data, SLIDE).contains("p:pic"));
    assert!(
        ZipArchive::new(Cursor::new(data))
            .unwrap()
            .by_name("ppt/media/image1.svg")
            .is_err()
    );
    let restored = p
        .doc_preview_restore(input(Format::Pptx, data, &policy), Selection::default())
        .unwrap();
    assert_eq!(restored.data, ole);
}

fn csv_policy() -> Policy {
    let mut policy = Policy::default();
    policy.columns.insert("CSV".into(), ["B".into()].into());
    policy
}
#[test]
fn csv_amounts_and_encodings_round_trip() {
    let text = std::str::from_utf8(&CSV[3..]).unwrap();
    let policy = csv_policy();
    let mut cases = vec![
        CSV.to_vec(),
        text.as_bytes().to_vec(),
        encoding_rs::GB18030.encode(text).0.into_owned(),
    ];
    for lead in ["", "\u{feff}"] {
        let full = format!("{lead}{text}");
        cases.push(full.encode_utf16().flat_map(u16::to_le_bytes).collect());
        cases.push(full.encode_utf16().flat_map(u16::to_be_bytes).collect());
    }
    for data in cases {
        for options in [
            Options::default(),
            scale(),
            Options {
                mode: AmountMode::Pass,
                ..Default::default()
            },
        ] {
            let mut p = project();
            let src = input(Format::Csv, &data, &policy);
            let info = p.doc_inspect_files(&[src]).remove(0).unwrap();
            let csv = info.risks.csv.unwrap();
            assert_eq!((csv.rows, csv.columns, csv.has_header), (2, 5, true));
            assert!(info.risks.sheets[0].columns["B"].suggested);
            let b = info
                .fragments
                .iter()
                .find(|f| f.location == "CSV!B2")
                .unwrap();
            assert_eq!(b.amounts[0].unit, veildraft_core::amount::Unit::TenThousand);
            let masked = p.doc_export_masked(&[src], &options).unwrap();
            let f = &masked.files[0];
            assert_eq!(f.anchors, 1);
            assert_eq!(f.diff[8].after, "77");
            assert_eq!(
                f.diff[6].after == "1,234.50",
                options.mode == AmountMode::Pass
            );
            assert!(f.diff[7].after.starts_with("[金额"));
            assert_eq!(f.diff[9].after, "合成,含\"引号\"\r\n第二行");
            let restore = p
                .doc_preview_restore(
                    input(Format::Csv, &f.data, &Policy::default()),
                    Selection::default(),
                )
                .unwrap();
            assert_eq!(restore.data, data);
        }
    }
}

#[test]
fn csv_refuses_bad_boundaries_and_formulas() {
    let mut p = project();
    let policy = Policy::default();
    let mask = |p: &mut Project, text: &str| {
        p.doc_export_masked(
            &[input(Format::Csv, text.as_bytes(), &policy)],
            &Options::default(),
        )
    };
    for text in [
        "a,\"b",
        "a,\"b\" c",
        "a,b\"",
        "a,b\r\nc,d,e",
        "x,=1+2",
        "x,\"  +SUM(A1)\"",
        "x,-2+3",
        "x,\t@a",
        "x,\u{feff}=cmd",
    ] {
        assert!(mask(&mut p, text).is_err(), "{text}");
    }
    assert!(p.batches().is_empty());
    let good = "a,b,\r\n-1.02,+42,\r\n";
    assert_eq!(mask(&mut p, good).unwrap().files[0].data, good.as_bytes());
    p.add(EntityKind::Company, "=恶意".into(), vec![]).unwrap();
    assert!(matches!(
        p.doc_preview_restore(
            input(Format::Csv, "[公司B]".as_bytes(), &policy),
            Selection::default()
        ),
        Err(Error::Risk { .. })
    ));
}

#[test]
fn pptx_same_masked_output_requires_source_selection() {
    let policy = keep_images();
    // 只改归档注释，避免重新打包改变部件顺序。
    let mut other = PPT.to_vec();
    let end = other.len();
    other[end - 2..].copy_from_slice(&3u16.to_le_bytes());
    other.extend_from_slice(b"xyz");
    let mut p = project();
    let first = p
        .doc_export_masked(&[input(Format::Pptx, PPT, &policy)], &Options::default())
        .unwrap();
    let second = p
        .doc_export_masked(&[input(Format::Pptx, &other, &policy)], &Options::default())
        .unwrap();
    assert_eq!(first.files[0].data, second.files[0].data);
    let src = input(Format::Pptx, &first.files[0].data, &policy);
    assert!(matches!(
        p.doc_preview_restore(src, Selection::default()),
        Err(Error::Selection(_))
    ));
    let selection = Selection {
        batch: Some(second.batch),
        file: None,
    };
    assert_eq!(p.doc_preview_restore(src, selection).unwrap().data, other);
}

#[test]
fn csv_unit_row_and_anchor_in_unselected_column() {
    let policy = csv_policy();
    let raw = "<合成>单位：万元,,\r\n主体,收入,注册资本\r\n虚构Q7样本,-121.52,765.00".as_bytes();
    let mut p = project();
    let src = input(Format::Csv, raw, &policy);
    let info = p.doc_inspect_files(&[src]).remove(0).unwrap();
    assert_eq!(info.risks.sheets[0].columns["B"].label, "收入");
    let out = p.doc_export_masked(&[src], &scale()).unwrap();
    assert_eq!(out.files[0].anchors, 1);
    let bytes = &out.files[0].data;
    assert!(!std::str::from_utf8(bytes).unwrap().contains("765.00"));
    assert_eq!(
        p.doc_preview_restore(
            input(Format::Csv, bytes, &Policy::default()),
            Selection::default()
        )
        .unwrap()
        .data,
        raw
    );
}

#[test]
fn csv_only_selected_column_is_scaled_even_with_currency_suffixes() {
    let mut p = project();
    let policy = csv_policy();
    let raw = "主体,收入,备注,注册资本\r\n虚构Q7样本,125.67,927元,987元".as_bytes();
    let out = p
        .doc_export_masked(&[input(Format::Csv, raw, &policy)], &scale())
        .unwrap();
    let f = &out.files[0];
    assert_eq!(f.diff[6].after, "927元", "未勾选列不应按正文自动缩放");
    assert_eq!(f.anchors, 1);
    assert_eq!(f.amounts, 2);
    assert_eq!(
        p.doc_preview_restore(
            input(Format::Csv, &f.data, &Policy::default()),
            Selection::default()
        )
        .unwrap()
        .data,
        raw
    );
}

#[test]
fn nested_workbook_policy_scans_and_restores() {
    let path = "ppt/embeddings/book.xlsx";
    let sheet = change(PPT, path, EXCEL);
    for choice in [WorkbookPolicy::Mask, WorkbookPolicy::Strip] {
        let mut p = project();
        let policy = Policy {
            workbooks: Some(choice),
            strip_ole: choice == WorkbookPolicy::Strip,
            ..keep_images()
        };
        let export = p
            .doc_export_masked(&[input(Format::Pptx, &sheet, &policy)], &Options::default())
            .unwrap();
        let data = &export.files[0].data;
        assert!(p.doc_scan_residue(Format::Pptx, data).unwrap().is_empty());
        let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
        if choice == WorkbookPolicy::Mask {
            let mut inner = vec![];
            zip.by_name(path).unwrap().read_to_end(&mut inner).unwrap();
            assert!(p.doc_scan_residue(Format::Xlsx, &inner).unwrap().is_empty());
        } else {
            assert!(zip.by_name(path).is_err())
        }
        let result = p
            .doc_preview_restore(input(Format::Pptx, data, &policy), Selection::default())
            .unwrap();
        assert_eq!(result.data, sheet);
    }
}
#[test]
fn csv_delimiters_and_formula_gate() {
    for delimiter in [',', ';', '|', '\t'] {
        let mut p = project();
        let text = format!("名称{delimiter}营业收入（元）\r\n{NAME}{delimiter}123.45\r\n");
        let policy = csv_policy();
        let i = input(Format::Csv, text.as_bytes(), &policy);
        assert_eq!(
            p.doc_inspect_files(&[i])
                .remove(0)
                .unwrap()
                .risks
                .csv
                .unwrap()
                .delimiter,
            delimiter
        );
        let export = p.doc_export_masked(&[i], &Options::default()).unwrap();
        let data = &export.files[0].data;
        assert!(!std::str::from_utf8(data).unwrap().contains(NAME));
        assert_eq!(
            p.doc_preview_restore(input(Format::Csv, data, &policy), Selection::default())
                .unwrap()
                .data,
            text.as_bytes()
        );
        let unsafe_csv = format!("甲{delimiter}乙\r\n值{delimiter}=1+2");
        assert!(
            p.doc_preview_mask(
                &[input(
                    Format::Csv,
                    unsafe_csv.as_bytes(),
                    &Policy::default()
                )],
                &Options::default()
            )
            .is_err()
        );
    }
}

#[path = "office_cases/compat.rs"]
mod compat;

#[test]
#[ignore = "发行构建运行千实体双表往返"]
fn thousand_entity_workbook() {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let mut data = EXCEL.to_vec();
    let mut p = Project::new("千词回归".into()).unwrap();
    for (i, sheet) in [SHEET, S2].iter().enumerate() {
        let mut rows = String::new();
        for row in 1..=500 {
            let name = format!("合成词{:04}", i * 500 + row);
            p.add(EntityKind::Sensitive, name.clone(), vec![]).unwrap();
            write!(
                rows,
                r#"<row r="{row}"><c r="A{row}" t="inlineStr"><is><t>{name}</t></is></c></row>"#
            )
            .unwrap();
        }
        let mut xml = part(&data, sheet);
        let lo = xml.find("<sheetData>").unwrap() + 11;
        let hi = xml.find("</sheetData>").unwrap();
        // 黄金样本固定输入字节，沿用原始合成工作簿的 Unix 标记。
        xml.replace_range(lo..hi, &rows);
        data = change_with_options(
            &data,
            sheet,
            xml.as_bytes(),
            SimpleFileOptions::default().system(zip::System::Unix),
        );
    }
    let policy = Policy::default();
    let start = std::time::Instant::now();
    let masked = p
        .doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    let restored = p
        .doc_save_restored(input(Format::Xlsx, &masked, &policy), Selection::default())
        .unwrap()
        .data;
    for sheet in [SHEET, S2] {
        assert_eq!(part(&masked, sheet).matches("[敏感词").count(), 500);
        assert_eq!(part(&data, sheet), part(&restored, sheet));
    }
    let elapsed = start.elapsed();
    let hash = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    // 以完整 ZIP 字节锁定两份结果。
    assert_eq!(
        hash(&masked),
        "f565d6a8f8f2c5144ce616074683af681c36b2e0eda85c7667d8f5a980eb351b"
    );
    assert_eq!(
        hash(&restored),
        "168d284f58314348e0b630f1faf904402307bab98af8bb37bec9ab1a3b18af37"
    );
    eprintln!("千实体双表导出和还原用时 {elapsed:?}");
    assert!(
        elapsed < std::time::Duration::from_secs(3),
        "请检查是否在每个单元格重建词典，使用 release 构建运行"
    );
}

#[test]
fn fiscal_headers_and_shared_ordinals() {
    let rows = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>金额单位：万元</t></is></c><c r="B1" t="inlineStr"><is><t>2024年度</t></is></c></row>
    <row r="3"><c r="A3" t="s"><v>1</v></c><c r="B3" t="inlineStr"><is><t>支出决算</t></is></c><c r="C3" t="inlineStr"><is><t>预算人数</t></is></c></row>
    <row r="4"><c r="A4" t="s"><v>2</v></c><c r="B4"><v>27</v></c><c r="C4"><v>80</v></c></row>"#;
    let xml = part(EXCEL, SHEET);
    let data = modify(
        EXCEL,
        SHEET,
        &xml[xml.find("<sheetData>").unwrap() + 11..xml.find("</sheetData>").unwrap()],
        rows,
    );
    let data = modify(
        &data,
        "xl/sharedStrings.xml",
        "</sst>",
        "<si><t>行次</t></si><si><t>27</t></si></sst>",
    );
    let mut p = Project::new("表头".into()).unwrap();
    let mut policy = Policy::default();
    let review = p
        .doc_inspect_files(&[input(Format::Xlsx, &data, &policy)])
        .remove(0)
        .unwrap();
    let cols = &review.risks.sheets[0].columns;
    assert!(cols["B"].suggested && cols["C"].suggested && !cols["A"].suggested);
    policy
        .columns
        .entry("Sheet1".into())
        .or_default()
        .insert("B".into());
    let masked = p
        .doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    assert!(part(&masked, SHEET).contains("[金额1]"));
    assert!(part(&masked, "xl/sharedStrings.xml").contains("<t>27</t>"));
    for altered in [
        modify(
            &masked,
            S2,
            "</sheetData>",
            r#"<row r="98"><c r="A98" t="s"><v>2</v></c></row></sheetData>"#,
        ),
        modify(&masked, "xl/sharedStrings.xml", "行次", "合计"),
        modify(&masked, SHEET, r#"<c r="A4" t="s"><v>2</v></c>"#, ""),
        modify(&masked, SHEET, r#"r="A4" t="s""#, r#"t="s""#),
    ] {
        let hits = p.doc_scan_residue(Format::Xlsx, &altered).unwrap();
        assert!(
            hits.iter().any(|h| h.original == "27"),
            "共享字符串存在未知、普通列引用或无引用时必须继续拦截"
        );
    }
}

#[test]
fn amount_digit_is_not_a_workbook_wide_text_rule() {
    let rows = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>表1</t></is></c><c r="B1" t="inlineStr"><is><t>金额</t></is></c><c r="C1" t="inlineStr"><is><t>车辆数（辆）</t></is></c></row>
    <row r="2"><c r="A2" t="inlineStr"><is><t>年度说明（1）</t></is></c><c r="B2"><v>1</v></c><c r="C2"><v>1</v></c></row>"#;
    let xml = part(EXCEL, SHEET);
    let data = modify(
        EXCEL,
        SHEET,
        &xml[xml.find("<sheetData>").unwrap() + 11..xml.find("</sheetData>").unwrap()],
        rows,
    );
    let data = modify(&data, S2, "IPMT(0.05,1,10,100)", "IPMT(0.05,3,10,100)");
    let data = modify(&data, S2, "PPMT(0.05,1,10,100)", "PPMT(0.05,3,10,100)");
    let mut p = Project::new("金额语境".into()).unwrap();
    let mut policy = Policy::default();
    policy
        .columns
        .entry("Sheet1".into())
        .or_default()
        .extend(["B".into(), "C".into()]); // 默认全选，定量 Pass 不应把车辆数当作金额残留。
    let masked = p
        .doc_export_masked(&[input(Format::Xlsx, &data, &policy)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data;
    let xml = part(&masked, SHEET);
    assert!(xml.contains("[金额1]") && xml.contains(r#"<c r="C2"><v>1</v>"#));
    assert!(xml.contains("表1") && xml.contains("年度说明（1）"));
    assert!(
        p.doc_scan_residue(Format::Xlsx, &masked)
            .unwrap()
            .is_empty()
    );
    for altered in [
        change(&masked,"xl/pivotCache/pivotCacheRecords1.xml",br#"<pivotCacheRecords xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1"><r><n v="1"/></r></pivotCacheRecords>"#),
        modify(&masked, SHEET, "[金额1]", "1"),
        modify(&masked, SHEET, "表1", "1万元"),
        modify(&masked, SHEET, "表1", "¥1"),
        modify(
            &masked,
            SHEET,
            "</sheetData>",
            r#"<row r="99"><c r="B99"><f>SUM(A1,1)</f></c></row></sheetData>"#,
        ),
        modify(
            &masked,
            SHEET,
            "</sheetData>",
            r#"<row r="99"><c r="C99"><f>SUM(B2)</f><v>1</v></c></row></sheetData>"#,
        ),
    ] {
        assert!(
            p.doc_scan_residue(Format::Xlsx, &altered)
                .unwrap()
                .iter()
                .any(|h| h.original == "1"),
            "所选列、带单位金额、公式常量和缓存中的漏替必须阻断"
        );
    }
}

#[path = "document/adversarial.rs"]
mod adversarial;

#[cfg(feature = "pdf")]
fn init_pdfium() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        bind_pdfium(std::path::Path::new(
            &std::env::var_os("VEILDRAFT_TEST_PDFIUM").unwrap(),
        ))
        .unwrap();
    });
}
