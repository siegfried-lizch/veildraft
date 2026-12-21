//! 本地合成结构守卫。全部走公开的检查、导出与还原接口。
use super::*;
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W14: &[u8] = include_bytes!("../../../../fixtures/office-corpus/W14.docx");
const W15: &[u8] = include_bytes!("../../../../fixtures/office-corpus/W15.docx");
const REL: &str = "word/_rels/document.xml.rels";
fn mask(format: Format, data: &[u8], p: &Policy) -> Vec<u8> {
    project()
        .doc_export_masked(&[input(format, data, p)], &Options::default())
        .unwrap()
        .files
        .remove(0)
        .data
}
fn book(data: &[u8]) -> Option<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
    let key = archive
        .file_names()
        .flatten()
        .find(|s| s.ends_with(".xlsx"))?
        .into_owned();
    let mut bytes = Vec::new();
    archive
        .by_name(&key)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    Some(bytes)
}
#[test]
fn word_tables_and_charts_keep_or_strip_independently() {
    for data in [W14, W15] {
        let out = mask(Format::Docx, data, &track());
        let inner = book(&out).expect("默认保留已联动脱敏的工作簿");
        assert!(!part(&inner, SHEET).contains("71138"));
        let chart = "word/charts/chart1.xml";
        if data == W14 {
            assert!(part(&out, DOC).contains("OLEObject"))
        } else {
            let xml = part(&out, chart);
            assert!(
                xml.contains("lineChart") && xml.contains("externalData") && !xml.contains("Cache")
            );
        }
        let strip = mask(
            Format::Docx,
            data,
            &Policy {
                workbooks: Some(WorkbookPolicy::Strip),
                ..track()
            },
        );
        assert!(book(&strip).is_none());
        assert!(!part(&strip, DOC).contains("OLEObject"));
        if data == W15 {
            assert!(!part(&strip, chart).contains("externalData"));
        }
        let mut p = project();
        let out = p
            .doc_export_masked(&[input(Format::Docx, data, &track())], &scale())
            .unwrap();
        let back = p
            .doc_preview_restore(
                input(Format::Docx, &out.files[0].data, &track()),
                Selection::default(),
            )
            .unwrap();
        let xml = part(&book(&back.data).unwrap(), SHEET);
        assert!(
            xml.contains("71138") && xml.contains("42198"),
            "内嵌表缩放还原必须沿用列语境"
        );
    }
}
#[test]
fn graph_trims_by_owner_and_preserves_siblings() {
    let mut data = change(WORD, "word/media/image.png", b"synthetic");
    data = change(&data, "docProps/thumbnail.jpeg", b"thumbnail");
    data = modify(
        &data,
        "_rels/.rels",
        "</Relationships>",
        &format!(
            r#"<Relationship Id="thumb" Type="{R}/thumbnail" Target="docProps/thumbnail.jpeg"/></Relationships>"#
        ),
    );
    for (dir, name, body) in [
        (
            "diagrams",
            "data1.xml",
            r#"<a:blipFill><a:blip r:embed="cut"/></a:blipFill><a:p><a:r><a:t>保留节点</a:t></a:r></a:p>"#,
        ),
        (
            "charts",
            "chart1.xml",
            r#"<a:blipFill><a:blip r:link="cut"/></a:blipFill><a:videoFile r:link="movie"/>"#,
        ),
        (
            "drawings",
            "vmlDrawing1.vml",
            r#"<v:shape id=s1><v:fill r:id="cut"/><v:textbox>注释 & 图例<br>保留</v:textbox></v:shape>"#,
        ),
    ] {
        let path = format!("word/{dir}/{name}");
        data = change(
            &data,
            &path,
            format!(r#"<xml xmlns:r="{R}" xmlns:a="urn:a">{body}<a:style r:id=""/></xml>"#)
                .as_bytes(),
        );
        data=change(&data,&format!("word/{dir}/_rels/{name}.rels"),format!(r#"<Relationships><Relationship Id="cut" Type="{R}/image" Target="..\media\IMAGE.png"/><Relationship Id="movie" Type="{R}/video" Target="../media/clip.mp4"/></Relationships>"#).as_bytes());
    }
    data = change(&data, "word/media/clip.mp4", b"clip");
    data = modify(
        &data,
        REL,
        "</Relationships>",
        &format!(
            r#"<Relationship Id="cut" Type="{R}/header" Target="header1.xml"/></Relationships>"#
        ),
    );
    data = modify(&data, DOC, "<w:body>", r#"<w:body><w:keep r:id="cut"/>"#);
    data=change(&data,"word/numbering.xml",format!(r#"<w:numbering xmlns:w="urn:w" xmlns:v="urn:v" xmlns:r="{R}"><w:numPicBullet w:numPicBulletId="5"><w:pict><v:imagedata r:id="i"/></w:pict></w:numPicBullet><w:lvl><w:lvlPicBulletId w:val="5"/></w:lvl></w:numbering>"#).as_bytes());
    data=change(&data,"word/_rels/numbering.xml.rels", format!(r#"<Relationships><Relationship Id="i" Type="{R}/image" Target="media/image.png"/></Relationships>"#).as_bytes());
    let output = mask(
        Format::Docx,
        &data,
        &Policy {
            images: Some(Images::Remove),
            ..track()
        },
    );
    assert!(part(&output, DOC).contains("r:id=\"cut\""));
    assert!(part(&output, "word/diagrams/data1.xml").contains("保留节点"));
    assert!(!part(&output, "word/charts/chart1.xml").contains("videoFile"));
    assert!(!part(&output, "word/numbering.xml").contains("PicBullet"));
    let vml = part(&output, "word/drawings/vmlDrawing1.vml");
    assert!(!vml.contains("v:fill") && vml.contains("保留"));
    assert!(
        !ZipArchive::new(Cursor::new(output))
            .unwrap()
            .file_names()
            .flatten()
            .any(|p| p.contains("media/") || p.contains("thumbnail"))
    );
}
#[test]
fn implicit_addresses_phonetics_empty_sst_and_formula_boundaries() {
    let mut data = modify(
        EXCEL,
        "xl/_rels/workbook.xml.rels",
        "worksheets/sheet1.xml",
        r"WORKSHEETS\%73heet1.XML",
    );
    data = modify(&data, SHEET, r#"<c r="B2">"#, "<c>");
    data = modify(&data, SHEET, "数量", "金额（元）");
    data = modify(&data, S2, "求和项:数量", "金额（元）");
    data = modify(
        &data,
        SHEET,
        "</sheetData>",
        r#"<row><c t="s"><v/></c><c><f t="array">IF(1,"ADDED","HIDDEN")</f><v>987654</v></c></row></sheetData>"#,
    );
    data = modify(
        &data,
        "xl/sharedStrings.xml",
        "</si>",
        r#"<rPh sb="0" eb="1"><t>注音</t></rPh></si>"#,
    );
    let mut policy = Policy::default();
    policy
        .columns
        .entry("Sheet2".into())
        .or_default()
        .insert("E".into());
    policy
        .columns
        .entry("Sheet1".into())
        .or_default()
        .insert("B".into());
    let result = project()
        .doc_inspect_files(&[input(Format::Xlsx, &data, &policy)])
        .remove(0)
        .unwrap();
    assert!(!result.fragments.iter().any(|b| b.text.contains("注音")));
    let out = mask(Format::Xlsx, &data, &policy);
    let xml = part(&out, SHEET);
    assert!(
        xml.contains("ADDED")
            && xml.contains("HIDDEN")
            && !xml.contains("987654")
            && !xml.contains("73129")
    );
    for bad in [
        "DDE (1)",
        "_xlfn.WEBSERVICE (A1)",
        "app|topic!A1",
        "[2]Sheet!A1",
    ] {
        let b = modify(&data, SHEET, "IF(1,\"ADDED\",\"HIDDEN\")", bad);
        assert!(
            project()
                .doc_preview_mask(&[input(Format::Xlsx, &b, &policy)], &Options::default())
                .is_err(),
            "{bad} 不可放行"
        );
    }
}
#[test]
fn fonts_word_spaces_and_nonbreaking_hyphens() {
    let mut data = modify(WORD, DOC, "样本。", "样本 后文");
    data = modify(
        &data,
        DOC,
        "<w:body>",
        "<w:body><w:p><w:r><w:t>甲</w:t><w:noBreakHyphen/><w:t>乙</w:t></w:r></w:p>",
    );
    data = change(&data, "word/fonts/font1.odttf", &[254, 255, 1, 3]);
    let out = mask(Format::Docx, &data, &track());
    assert_eq!(
        raw(&data, "word/fonts/font1.odttf"),
        raw(&out, "word/fonts/font1.odttf")
    );
    assert!(part(&out, DOC).contains(r#"<w:t xml:space="preserve"> 后文"#));
    let scan = project()
        .doc_inspect_files(&[input(Format::Docx, &data, &track())])
        .remove(0)
        .unwrap();
    assert!(scan.fragments.iter().any(|f| f.text == "甲\u{2011}乙"));
    let ppt = change(PPT, "ppt/fonts/font1.fntdata", &[255, 250, 0]);
    assert_eq!(
        raw(&ppt, "ppt/fonts/font1.fntdata"),
        raw(
            &mask(Format::Pptx, &ppt, &keep_images()),
            "ppt/fonts/font1.fntdata"
        )
    );
}
#[test]
fn zip_name_normalization_and_traversal() {
    let mut archive = ZipArchive::new(Cursor::new(EXCEL)).unwrap();
    let mut renamed = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..archive.len() {
        let f = archive.by_index(i).unwrap();
        if f.name().unwrap() == SHEET {
            renamed
                .raw_copy_file_rename(f, r"XL\workSheets\%73heet1.xml")
                .unwrap();
        } else {
            renamed.raw_copy_file(f).unwrap();
        }
    }
    let data = renamed.finish().unwrap().into_inner();
    let out = mask(Format::Xlsx, &data, &Policy::default());
    assert!(
        ZipArchive::new(Cursor::new(out))
            .unwrap()
            .by_name(r"XL\workSheets\%73heet1.xml")
            .is_ok()
    );
    for name in [
        "xl/worksheets/%73heet1.xml",
        "xl/%2e%2e/traversal.xml",
        "%2Fabsolute.xml",
    ] {
        let invalid = change(EXCEL, name, b"<x/>");
        assert!(
            project()
                .doc_inspect_files(&[input(Format::Xlsx, &invalid, &Policy::default())])
                .remove(0)
                .is_err()
        );
    }
}

#[test]
fn hidden_blocks_and_unreadable_embeddings_never_shift_the_next_table() {
    let data = change(W14, "custom/harmless.xml", b"<root><t>OK</t></root>");
    let output = mask(Format::Docx, &data, &track());
    assert!(!part(&book(&output).unwrap(), SHEET).contains("71138"));
    let broken = change(
        W14,
        "word/embeddings/Microsoft_Excel____.xlsx",
        b"not a workbook",
    );
    let mut p = project();
    let policy = track();
    let file = input(Format::Docx, &broken, &policy);
    let ins = p.doc_inspect_files(&[file]).remove(0).unwrap();
    assert!(ins.risks.workbooks.is_empty() && !ins.risks.embedded.is_empty());
    assert!(p.doc_export_masked(&[file], &Options::default()).is_err());
    assert!(p.batches().is_empty());
    let stripped = mask(
        Format::Docx,
        &broken,
        &Policy {
            strip_ole: true,
            ..track()
        },
    );
    assert!(book(&stripped).is_none() && !part(&stripped, DOC).contains("OLEObject"));
}

#[test]
fn printer_settings_removed_without_losing_layout() {
    let data = include_bytes!("../../../../fixtures/office-corpus/X13.xlsx");
    let source = part(data, SHEET);
    let attr = |s: &str| {
        let doc = roxmltree::Document::parse(s).unwrap();
        let node = doc
            .descendants()
            .find(|n| n.tag_name().name() == "pageSetup")
            .unwrap();
        node.attributes()
            .map(|a| (a.name().to_owned(), a.value().to_owned()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let mut before = attr(&source);
    assert!(before.remove("id").is_some());
    let output = mask(Format::Xlsx, data, &Policy::default());
    assert_eq!(before, attr(&part(&output, SHEET)));
    assert!(
        !ZipArchive::new(Cursor::new(output))
            .unwrap()
            .file_names()
            .flatten()
            .any(|n| n.ends_with(".bin"))
    );
}

#[test]
fn encoded_part_name_and_unrelated_dangling_link_still_block() {
    let data = change(
        WORD,
        "word/%E8%99%9A%E6%9E%84Q7%E6%A0%B7%E6%9C%AC.xml",
        b"<x/>",
    );
    assert!(matches!(
        project().doc_preview_mask(&[input(Format::Docx, &data, &track())], &Options::default()),
        Err(Error::Leaks(_))
    ));
    let broken = modify(WORD, DOC, "<w:body>", r#"<w:body><w:p r:id="unknown"/>"#);
    assert!(matches!(
        project().doc_preview_mask(
            &[input(Format::Docx, &broken, &track())],
            &Options::default()
        ),
        Err(Error::Risk {
            kind: veildraft_core::RiskKind::DanglingRelation,
            ..
        })
    ));
}
