#[path = "ooxml/iron.rs"]
mod iron;
mod ooxml;

use ooxml::{BOOK, Result, WORD, child, edit_part, part, patch, run, scan};
use roxmltree::Document;
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn raw(input: &[u8], i: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    ZipArchive::new(Cursor::new(input))?
        .by_index_raw(i)?
        .read_to_end(&mut data)?;
    Ok(data)
}

fn verify_parts(before: &[u8], after: &[u8], expected: usize) -> Result<()> {
    let a = ZipArchive::new(Cursor::new(before))?;
    let b = ZipArchive::new(Cursor::new(after))?;
    assert!(
        a.file_names_raw().eq(b.file_names_raw()),
        "应保留部件名称和次序"
    );
    let mut count = 0;
    for (i, path) in a.file_names().enumerate() {
        let path = path?;
        let old = part(before, &path)?;
        let new = part(after, &path)?;
        if old == new {
            assert_eq!(
                raw(before, i)?,
                raw(after, i)?,
                "{path} 必须直接复制压缩载荷"
            );
            count += 1;
        }
        if path.ends_with(".rels") || path == "[Content_Types].xml" {
            assert_eq!(old, new, "禁止重写关系与内容类型");
        }
    }
    assert_eq!(count, expected, "核对实际改动范围，禁止整包重写");
    assert!(scan(before).is_err());
    scan(after)
}

#[test]
fn word_runs_authors_and_revisions() -> Result<()> {
    let out = run(WORD, None)?;
    verify_parts(WORD, &out, 3)?;
    let body = part(&out, "word/document.xml")?;
    assert!(body.contains("<w:b/></w:rPr><w:t>条款&amp;[公司A]</w:t>"));
    assert!(body.contains("<w:i/></w:rPr><w:t>。</w:t>"));
    for want in [
        "表内·[公司A]",
        "<w:delText>旧[公司A]</w:delText>",
        "新[公司A]",
        "隐藏[公司A]",
    ] {
        assert!(body.contains(want), "缺失 {want}");
    }
    assert_eq!(body.matches("w:author=\"[人员A]\"").count(), 2);
    for path in [
        "word/header1.xml",
        "word/footer1.xml",
        "word/comments.xml",
        "docProps/app.xml",
        "docProps/custom.xml",
    ] {
        assert!(part(&out, path)?.contains("[公司A]"), "{path}");
    }
    for path in ["word/comments.xml", "docProps/core.xml"] {
        assert!(part(&out, path)?.contains("[人员A]"), "{path}");
    }
    Ok(())
}

#[test]
fn excel_formulas_and_caches() -> Result<()> {
    let sheet = "xl/worksheets/sheet2.xml";
    let src = part(BOOK, sheet)?;
    let formulas = |xml: &str| -> Result<Vec<String>> {
        Ok(Document::parse(xml)?
            .descendants()
            .filter(|n| n.has_tag_name("f"))
            .map(|n| xml[n.range()].to_owned())
            .collect())
    };
    let expected = formulas(&src)?;
    assert_eq!(expected.len(), 13);
    let s1 = run(BOOK, None)?;
    let s2 = run(BOOK, Some(iron::evaluate))?;
    for (out, recalc, untouched) in [(&s1, true, 9), (&s2, false, 10)] {
        verify_parts(BOOK, out, untouched)?;
        let xml = part(out, sheet)?;
        assert_eq!(formulas(&xml)?, expected, "所有 f 的原始字节必须保留");
        assert!(xml.contains("<mergeCell ref=\"A1:B1\"/>"));
        assert!(xml.contains("试算·[公司A]"));
        let workbook = part(out, "xl/workbook.xml")?;
        assert!(workbook.contains("state=\"hidden\""));
        assert!(workbook.contains(if recalc {
            "fullCalcOnLoad=\"1\""
        } else {
            "fullCalcOnLoad=\"0\""
        }));
        for (name, want) in [
            ("sharedStrings", "[公司A]"),
            ("worksheets/sheet1", "<v>93217</v>"),
            ("charts/chart1", "<c:v>93217</c:v>"),
            ("charts/chart1", "<c:v>[公司A]</c:v>"),
            ("pivotCache/pivotCacheDefinition1", "maxValue=\"93217\""),
            ("pivotCache/pivotCacheDefinition1", "<s v=\"[公司A]\"/>"),
            ("pivotCache/pivotCacheRecords1", "<n v=\"93217\"/>"),
        ] {
            assert!(
                part(out, &format!("xl/{name}.xml"))?.contains(want),
                "{name}"
            );
        }
        let doc = Document::parse(&xml)?;
        for c in doc
            .descendants()
            .filter(|n| n.has_tag_name("c") && child(*n, "f").is_some())
        {
            let v = child(c, "v");
            assert_eq!(v.is_none(), recalc);
            if !recalc {
                let text = v.and_then(|n| n.text()).unwrap();
                assert!(!text.is_empty());
                if c.attribute("r") == Some("B2") {
                    assert_eq!(text, "93220", "用替换后的跨表常量重算");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn untrusted_links_and_invalid_ranges_fail_closed() {
    for rel in [
        "TargetMode=\"External\"",
        "Type=\"example/externalLink\"",
        "Type=\"example/oleObject\"",
    ] {
        let xml = format!("<Relationship {rel}/>");
        assert!(edit_part("a.rels", &xml, None).is_err());
    }
    assert!(run(b"unknown", None).is_err());
    assert!(patch("<p>中</p>", vec![(3..4, String::new())]).is_err());
    assert!(
        patch(
            "<p>abc</p>",
            vec![(3..5, String::new()), (4..6, String::new())]
        )
        .is_err()
    );
}

#[test]
fn residual_scan_covers_zip_comment_markup_attributes_and_split_runs() -> Result<()> {
    for leak in [
        "<!--虚构Q7样本-->",
        "<f>虚构 Ｑ７ 样本</f>",
        "<t>虚构</t><t>Q&#55;样本</t>",
        "<n v=\"７３１２９\"/>",
        "<v>73132</v>",
        "<x author=\"审阅&#x7532;零\"/>",
    ] {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("unknown/hidden.xml", SimpleFileOptions::default())?;
        write!(zip, "<x>{leak}</x>")?;
        let err = scan(&zip.finish()?.into_inner()).unwrap_err();
        assert!(err.to_string().contains("unknown/hidden.xml"), "{err}");
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.set_comment("虚构Q7样本")?;
    assert!(scan(&zip.finish()?.into_inner()).is_err());
    Ok(())
}

#[test]
fn errors_cannot_reuse_previous_excel_values() {
    for (formula, code) in [
        ("1/0", "#DIV/0!"),
        ("IRR(A1:A2)", "#NUM!"),
        ("UNDEFINED_TEST_FUNCTION(1)", "#NAME?"),
    ] {
        let sheet = format!(r#"<c r="B2"><f>{formula}</f><v>73132</v></c>"#);
        let data = r#"<sheetData><c r="A1"><v>1</v></c><c r="A2"><v>2</v></c></sheetData>"#;
        let err = iron::evaluate(data, &sheet).expect_err("非数字或错误值必须阻断回填");
        assert!(err.to_string().contains(code), "{formula} {err}");
    }
}

#[test]
#[ignore = "供 fixtures/ooxml/verify.py 独立检查公式和缓存"]
fn write_office_controls() -> Result<()> {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/office");
    std::fs::create_dir_all(&out)?;
    std::fs::write(out.join("masked.docx"), run(WORD, None)?)?;
    std::fs::write(out.join("cleared.xlsx"), run(BOOK, None)?)?;
    std::fs::write(out.join("computed.xlsx"), run(BOOK, Some(iron::evaluate))?)?;
    Ok(())
}
