//! 全部输入来自仓内合成件或内存生成。长跑入口见 scripts/core-stress.py。
use std::{
    io::{Cursor, Read, Write},
    time::Instant,
};
use veildraft_core::{
    document::{Format, Input, Options, Policy, Revisions, Selection},
    model::{Kind, Project},
    ner::recognize,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

// 保留区号 000000，按身份证、统一信用代码与 Luhn 算法分别补末位。
const CODES: [(&str, &str); 3] = [
    ("id", "000000200002290010"),
    ("uscc", "91000000TEQT00001J"),
    ("card", "0000000000123455"),
];
const FULL: &str = "虚构Q7样本";
const WORD: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.docx");
const DOC: &str = "word/document.xml";

fn project() -> Project {
    let mut p = Project::new("离线合成压测".into()).unwrap();
    p.add(Kind::Company, FULL.into(), vec![]).unwrap();
    p.add(Kind::Person, "沈虚甲".into(), vec![]).unwrap();
    p
}
fn policy() -> Policy {
    Policy {
        revisions: Some(Revisions::Mask),
        images: Some(veildraft_core::document::Images::KeepConfirmed),
        ..Default::default()
    }
}
fn input<'a>(format: Format, data: &'a [u8], policy: &'a Policy) -> Input<'a> {
    Input {
        format,
        data,
        policy,
    }
}
fn roundtrip(format: Format, data: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut p = project();
    let opts = policy();
    let masked = p
        .doc_export_masked(&[input(format, data, &opts)], &Options::default())
        .unwrap()
        .files
        .remove(0);
    let restored = p
        .doc_save_restored(
            input(masked.format, &masked.data, &opts),
            Selection::default(),
        )
        .unwrap();
    (masked.data, restored.data)
}
#[test]
fn invisible_inside_identifiers() {
    for (kind, code) in CODES {
        for mark in [
            "\u{200c}", "\u{200d}", "\u{200e}", "\u{200f}", "\u{200b}", "\u{2060}", "\u{feff}",
            "\u{ad}",
        ] {
            let word = format!("{}{mark}{}", &code[..7], &code[7..]);
            let text = format!("📎：{word}。");
            let hits = recognize(&text);
            assert!(
                hits.iter()
                    .any(|h| h.kind == kind && text[h.start..h.end] == word),
                "{kind} {mark:?} {hits:?}"
            );
            let (masked, back) = roundtrip(Format::Txt, text.as_bytes());
            assert_eq!(String::from_utf8(masked).unwrap(), "📎：[标识A]。");
            assert_eq!(back, text.as_bytes());
        }
    }
}
fn part(bytes: &[u8], name: &str) -> String {
    let mut s = String::new();
    ZipArchive::new(Cursor::new(bytes))
        .unwrap()
        .by_name(name)
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}
fn docx(body: &str) -> Vec<u8> {
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    let mut src = ZipArchive::new(Cursor::new(WORD)).unwrap();
    for i in 0..src.len() {
        let f = src.by_index(i).unwrap();
        if f.name().unwrap() == DOC {
            out.start_file(DOC, SimpleFileOptions::default()).unwrap();
            out.write_all(
                part(WORD, DOC)
                    .replacen("<w:body>", &format!("<w:body>{body}"), 1)
                    .as_bytes(),
            )
            .unwrap();
        } else {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

#[test]
#[ignore = "按尺寸单独启动，采集进程峰值"]
fn profile() {
    let kib: usize = std::env::var("QA_KIB").unwrap().parse().unwrap();
    let kind = std::env::var("QA_PROFILE").unwrap();
    assert!((1..=32768).contains(&kib));
    let content = match kind.as_str() {
        "dense" => "沈虚甲。",
        "mixed" => "合成 ＡＢ ㍿。",
        _ => "合成材料。",
    };
    let text = format!(
        "{FULL}。{}。沈虚甲",
        content.repeat(kib * 1024 / content.len())
    );
    let (format, data) = match kind.as_str() {
        "docx" => (
            Format::Docx,
            docx(&format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")),
        ),
        "txt" | "dense" | "mixed" => (Format::Txt, text.as_bytes().to_vec()),
        _ => panic!("未知场景"),
    };
    let mut p = project();
    let opts = policy();
    let doc = input(format, &data, &opts);
    let start = Instant::now();
    drop(p.doc_inspect_files(&[doc]).remove(0).unwrap());
    let a = start.elapsed();
    let masked = p
        .doc_export_masked(&[doc], &Options::default())
        .unwrap()
        .files
        .remove(0);
    let b = start.elapsed();
    let back = p
        .doc_save_restored(input(format, &masked.data, &opts), Selection::default())
        .unwrap();
    let c = start.elapsed();
    if format == Format::Txt {
        assert!(back.data == data);
    } else {
        assert!(part(&back.data, DOC).contains(&text));
    }
    println!(
        "PROFILE {kind} {kib} {} {} {} {}",
        data.len(),
        a.as_millis(),
        (b - a).as_millis(),
        (c - b).as_millis()
    );
}

#[test]
fn collision_and_overlap() {
    let mut p = project();
    p.add(Kind::Sensitive, "虚构Q7".into(), vec![]).unwrap();
    let source = "虚构Q7样本、虚构Q7、虚构Q7样本。";
    let opts = policy();
    let masked = p
        .doc_export_masked(
            &[input(Format::Txt, source.as_bytes(), &opts)],
            &Options::default(),
        )
        .unwrap()
        .files
        .remove(0);
    assert_eq!(
        std::str::from_utf8(&masked.data).unwrap(),
        "[公司A]、[敏感词A]、[公司A]。"
    );
    assert_eq!(
        p.doc_save_restored(
            input(Format::Txt, &masked.data, &opts),
            Selection::default()
        )
        .unwrap()
        .data,
        source.as_bytes()
    );
    for literal in [
        "[公司A]",
        "[原文1]",
        "［人员Ａ］",
        "【金额1】",
        "[ 公\u{200b}司A ]",
    ] {
        let text = format!("{literal}。{source}");
        let doc = input(Format::Txt, text.as_bytes(), &opts);
        let before = (p.entities().len(), p.events().len(), p.batches().len());
        assert!(
            !p.doc_inspect_files(&[doc])
                .remove(0)
                .unwrap()
                .risks
                .collisions
                .is_empty()
        );
        assert!(p.doc_export_masked(&[doc], &Options::default()).is_err());
        assert_eq!(
            before,
            (p.entities().len(), p.events().len(), p.batches().len())
        );
    }
}

fn visible(xml: &str) -> String {
    roxmltree::Document::parse(xml)
        .unwrap()
        .descendants()
        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "t" | "delText"))
        .filter_map(|n| n.text())
        .collect::<String>()
}

fn word_case(depth: usize, cut: usize) {
    let runs = |s: &str| {
        let n = s
            .char_indices()
            .nth(1 + cut % (s.chars().count() - 1))
            .unwrap()
            .0;
        format!(
            "<w:r><w:t>{}</w:t></w:r><w:r><w:t>{}</w:t></w:r>",
            &s[..n],
            &s[n..]
        )
    };
    let mut paragraph = String::from("<w:p>");
    for s in ["沈虚甲", CODES[0].1, CODES[1].1, CODES[2].1] {
        paragraph += &runs(s);
        paragraph += "<w:r><w:t>；</w:t></w:r>";
    }
    paragraph += "</w:p>";
    let open = r#"<w:tbl><w:tblGrid><w:gridCol/><w:gridCol/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr>"#;
    let close = r#"<w:p/></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#;
    let body = format!(
        "{}{paragraph}{}<w:p><w:r><w:pict><v:shape xmlns:v=\"urn:schemas-microsoft-com:vml\"><v:textbox><w:txbxContent>{paragraph}</w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>",
        open.repeat(depth),
        close.repeat(depth)
    );
    let data = docx(&body);
    let (masked, back) = roundtrip(Format::Docx, &data);
    for path in [
        DOC,
        "word/header1.xml",
        "word/footer1.xml",
        "word/comments.xml",
    ] {
        let source = part(&data, path);
        let hidden = part(&masked, path);
        let restored = part(&back, path);
        assert_eq!(visible(&source), visible(&restored), "{path}");
        assert!(!visible(&hidden).contains(FULL));
        if path == DOC {
            for tag in ["[人员A]", "[标识A]", "[标识B]", "[标识C]"] {
                assert_eq!(visible(&hidden).matches(tag).count(), 2, "{tag}");
            }
            for tag in [
                "<w:tbl>",
                "<w:tc>",
                "<w:gridSpan ",
                "<w:vMerge",
                "<w:r>",
                "<w:del ",
                "<w:ins ",
                "<w:txbxContent>",
            ] {
                let count = source.matches(tag).count();
                assert!(count > 0);
                for xml in [&hidden, &restored] {
                    assert_eq!(xml.matches(tag).count(), count, "{tag}");
                }
            }
        }
    }
}

#[test]
fn nested_runs_and_textbox() {
    for (depth, cut) in [(1, 0), (8, 5), (48, 16)] {
        word_case(depth, cut)
    }
}

#[test]
fn invalid_packages() {
    let p = project();
    let policy = policy();
    for data in [
        b"PK\x03\x04".as_slice(),
        &WORD[..WORD.len() / 2],
        &WORD[..WORD.len() - 20],
        &docx("<w:p>"),
        &docx(
            "<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"99999\"/></w:tcPr></w:tc></w:tr></w:tbl>",
        ),
    ] {
        let doc = input(Format::Docx, data, &policy);
        assert!(p.doc_inspect_files(&[doc]).remove(0).is_err());
        assert!(p.doc_preview_mask(&[doc], &Options::default()).is_err());
        assert!(p.doc_preview_restore(doc, Selection::default()).is_err());
    }
}

#[test]
#[cfg(feature = "pdf")]
fn locked_pdf() {
    use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, dictionary};
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let leaf = pdf.add_object(dictionary! {
        "Type"=>"Page", "Parent"=>pages,
        "MediaBox"=>vec![0.into(),0.into(),10.into(),10.into()]
    });
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages","Kids"=>vec![Object::Reference(leaf)],"Count"=>1}.into(),
    );
    let root = pdf.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
    pdf.trailer.set("Root", root);
    pdf.trailer
        .set("ID", vec![Object::string_literal("synthetic"); 2]);

    let state = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &pdf,
        owner_password: "qa-owner",
        user_password: "qa-reader",
        key_length: 128,
        permissions: Permissions::empty(),
    })
    .unwrap();
    pdf.encrypt(&state).unwrap();
    let mut data = vec![];
    pdf.save_to(&mut data).unwrap();
    assert!(Document::load_mem(&data).unwrap().is_encrypted());
    let p = project();
    for bytes in [&data[..], &data[..20], b"%PDF-1.7\n%%EOF"] {
        let opts = policy();
        let doc = input(Format::Pdf, bytes, &opts);
        assert!(matches!(
            p.doc_inspect_files(&[doc]).remove(0),
            Err(veildraft_core::Error::Document)
        ));
        assert!(p.doc_preview_mask(&[doc], &Options::default()).is_err());
    }
}

// 每个用例只依赖自身序号，便于单独复放发生异常的样本。
struct Generator(u64);
impl Generator {
    fn pick(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) as usize) % n
    }
    fn mutate(&mut self, data: &[u8]) -> Vec<u8> {
        let mut data = data.to_vec();
        for _ in 0..=self.pick(5) {
            if data.is_empty() {
                break;
            }
            let pos = self.pick(data.len());
            match self.pick(5) {
                0 => data.truncate(pos),
                1 => data.insert(pos, self.pick(256) as u8),
                2 => {
                    data.remove(pos);
                }
                _ => data[pos] ^= 1 << self.pick(8),
            }
        }
        data
    }
}
fn valid_case(i: usize, g: &mut Generator) {
    let mut text = String::from("虚构Q7样本。沈虚甲；");
    let pieces = [
        "公文附件",
        "\r\n",
        "合成材料",
        "🧑‍💻",
        "◌\u{301}",
        "虚构Ｑ７样本",
        "虚构Q7样本",
        "沈虚甲",
        "沈\u{200b}虚甲",
        "\t",
        "𠀀",
        "货款１２３．４５元",
        "（2099）合民初123号",
        "合同编号：QA-2345",
        "净利润200万元",
        "A\u{300}",
        "\u{2060}",
        "[普通括注]",
        "承销材料",
        CODES[0].1,
        CODES[1].1,
        CODES[2].1,
    ];
    for _ in 0..=g.pick(18) {
        text += pieces[g.pick(pieces.len())];
        text += "；";
    }
    let bytes = match i % 5 {
        0 => text.as_bytes().to_vec(),
        1 => [b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat(),
        2 => encoding_rs::GB18030.encode(&text).0.into_owned(),
        _ => std::iter::once(0xfeffu16)
            .chain(text.encode_utf16())
            .flat_map(|w| {
                if i % 5 == 3 {
                    w.to_le_bytes()
                } else {
                    w.to_be_bytes()
                }
            })
            .collect(),
    };
    let (hidden, back) = roundtrip(
        if i.is_multiple_of(2) {
            Format::Txt
        } else {
            Format::Md
        },
        &bytes,
    );
    assert_eq!(back, bytes, "case {i} {text}");
    let masked = veildraft_core::document::decode_text(&hidden).unwrap();
    assert!(
        masked.starts_with("[公司A]。[人员A]；"),
        "case {i} {masked}"
    );
    assert!(!masked.contains(FULL) && !masked.contains("沈虚甲"));
}

fn mutation(i: usize, g: &mut Generator) -> (Format, Vec<u8>) {
    const PDF: &[u8] = b"%PDF-1.6\n1 0 obj\n<</Type/Catalog/Pages 9 0 R>>\nendobj\ntrailer\n<</Root 1 0 R>>\nstartxref\n10\n%%EOF";
    const SHEET: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.xlsx");
    const SLIDES: &[u8] = include_bytes!("../../../fixtures/ooxml/synthetic.pptx");
    match i % 8 {
        0 => (Format::Docx, g.mutate(WORD)),
        1 => (Format::Xlsx, g.mutate(SHEET)),
        2 => (Format::Pptx, g.mutate(SLIDES)),
        3 => (Format::Pdf, g.mutate(PDF)),
        4 => (
            Format::Csv,
            g.mutate("摘要,借方,贷方\r\n\"虚构Q7样本\",100.50,0\r\n".as_bytes()),
        ),
        5 => (
            Format::Txt,
            g.mutate(b"\xff\xfeA\x00\x00\xd8\x00\xdc\x10\x00"),
        ),
        _ => {
            let pool = [
                "姓名：",
                "沈虚甲",
                "虚构Q7样本",
                "\u{200b}",
                "\u{300}",
                "\u{feff}",
                "\u{200d}",
                "\u{ad}",
                "|",
                "\r\n",
                "\t",
                "[公司A]",
                "[原文1]",
                "［",
                "】",
                "ｱ",
                "𠮷",
                "公司A、B",
                "123,",
                "壹佰元",
                "0.00",
                "万亿",
                "9999999999999999999999999999999999999999999999999999999999999999",
                "１２３",
                "人民币",
                "合同编号",
                "（以下简称",
                "有限公司",
                "律师",
                "¥",
                "%",
                "㍿",
                "～",
                "，",
                "\0",
                "📎",
                "👩‍👧",
                "\n",
                "\u{202e}",
                "\u{fe0f}",
                "<w:t/>",
            ];
            let text = (0..=g.pick(60))
                .map(|_| pool[g.pick(pool.len())])
                .collect::<String>();
            (Format::Txt, text.into_bytes())
        }
    }
}
#[test]
#[ignore = "定种子变异与往返，按批次限时运行"]
fn campaign() {
    let first: usize = std::env::var("QA_FIRST").unwrap().parse().unwrap();
    let count: usize = std::env::var("QA_COUNT").unwrap().parse().unwrap();
    let mut ok = [0usize; 8];
    for i in first..first + count {
        if i % 100 == 0 || count <= 100 {
            eprintln!("seed {i}");
        }
        let mut g = Generator(i as u64);
        valid_case(i, &mut g);
        let (format, bytes) = mutation(i, &mut g);
        let mut p = project();
        let opts = policy();
        let doc = input(format, &bytes, &opts);
        let _ = p.doc_inspect_files(&[doc]);
        let _ = p.doc_preview_restore(doc, Selection::default());
        let state = (p.events().len(), p.batches().len(), p.entities().len());
        match p.doc_export_masked(&[doc], &Options::default()) {
            Ok(export) => {
                let file = &export.files[0];
                let back = p
                    .doc_save_restored(input(file.format, &file.data, &opts), Selection::default())
                    .unwrap_or_else(|e| panic!("case {i} {e:?}"));
                if matches!(format, Format::Txt | Format::Csv | Format::Pptx) {
                    assert!(
                        bytes == back.data,
                        "case {i} {format:?} {:?} {:?}",
                        String::from_utf8_lossy(&bytes),
                        String::from_utf8_lossy(&back.data)
                    );
                }
                ok[i % 8] += 1;
            }
            Err(_) => assert_eq!(
                state,
                (p.events().len(), p.batches().len(), p.entities().len())
            ),
        }
        if i % 100 == 0 {
            word_case(1 + g.pick(48), i / 100);
        }
    }
    println!("CASES {first} {count} {ok:?}");
}

#[test]
fn trailing_empty_csv_field_without_newline() {
    for end in [",", ",\"\"", ",\r\n"] {
        let raw = format!("摘要,备注\r\n虚构Q7样本{end}");
        let (masked, back) = roundtrip(Format::Csv, raw.as_bytes());
        assert_eq!(masked, format!("摘要,备注\r\n[公司A]{end}").as_bytes());
        assert_eq!(back, raw.as_bytes());
    }
}

#[test]
fn split_identifiers_respect_boundaries_and_checksums() {
    for (kind, code) in CODES {
        for sep in [" ", "\t", "\n", "。"] {
            let text = format!("{}{sep}{}", &code[..7], &code[7..]);
            assert!(!recognize(&text).iter().any(|h| h.kind == kind));
        }
        let text = format!("{}\u{200b}{}Z", &code[..7], &code[7..code.len() - 1]);
        assert!(!recognize(&text).iter().any(|h| h.kind == kind));
    }
}

#[test]
fn excessive_xml_depth_is_rejected() {
    let body = format!(
        "{}<w:r><w:t>虚构Q7样本</w:t></w:r>{}",
        "<w:p>".repeat(1024),
        "</w:p>".repeat(1024)
    );
    let data = docx(&body);
    let p = project();
    let opts = policy();
    let doc = input(Format::Docx, &data, &opts);
    assert!(p.doc_inspect_files(&[doc]).remove(0).is_err());
    assert!(p.doc_preview_mask(&[doc], &Options::default()).is_err());
    assert!(p.doc_preview_restore(doc, Selection::default()).is_err());
}

#[test]
fn xml_depth_counts_ancestors_not_siblings() {
    let p = project();
    let opts = policy();
    // document + body + 252 层结构标签 + p + r = 256。
    for (levels, accepted) in [(252, true), (253, false)] {
        let body = format!(
            "{}{}{}",
            "<w:sdt>".repeat(levels),
            "<w:p><w:r/></w:p>".repeat(320),
            "</w:sdt>".repeat(levels)
        );
        let data = docx(&body);
        let doc = input(Format::Docx, &data, &opts);
        assert_eq!(p.doc_inspect_files(&[doc]).remove(0).is_ok(), accepted);
    }
}

#[test]
fn mixed_encoding_is_not_lossily_repaired() {
    let opts = policy();
    let mut p = project();
    for data in [
        b"\xef\xbb\xbf\xff".as_slice(),
        b"\xff\xfe\x00\xd8",
        b"\xfe\xff\x00",
        b"\xef\xbb\xbf\x41\x00\x42\x00",
    ] {
        let doc = input(Format::Txt, data, &opts);
        assert!(p.doc_inspect_files(&[doc]).remove(0).is_err());
        assert!(p.doc_export_masked(&[doc], &Options::default()).is_err());
        assert!(p.doc_preview_restore(doc, Selection::default()).is_err());
    }
    assert!(p.batches().is_empty());
}

#[test]
fn escaped_edit_boundaries_keep_untouched_xml() {
    let data = docx("<w:p><w:r><w:t>甲&#38;虚构&#81;7样本&#x26;沈虚甲&#13;乙</w:t></w:r></w:p>");
    let (hidden, back) = roundtrip(Format::Docx, &data);
    assert!(part(&hidden, DOC).contains("甲&#38;[公司A]&#x26;[人员A]&#13;乙"));
    assert!(part(&back, DOC).contains("甲&#38;虚构Q7样本&#x26;沈虚甲&#13;乙"));
}

#[test]
fn model_hint_masks_unpredicted_occurrences_and_restores_text() {
    use veildraft_core::{
        document::{LowConfidenceMeta, MaskPlan, ModelLocation, Occurrence, PlanEdit},
        model::Form,
    };
    let first = "24星屿01、星屿集团。";
    let later = "（2）24星屿01，由星屿集团提供担保。";
    let word = docx(&format!(
        "<w:p><w:r><w:t>{first}</w:t></w:r></w:p><w:p><w:r><w:t>{later}</w:t></w:r></w:p>"
    ));
    for (format, data) in [
        (Format::Docx, word),
        (Format::Txt, format!("{first}\n{later}").into_bytes()),
    ] {
        let mut p = Project::new("合成".into()).unwrap();
        let policy = policy();
        let src = input(format, &data, &policy);
        let ins = p.doc_inspect_files(&[src]).pop().unwrap().unwrap();
        let mut plan = MaskPlan::new(&p).unwrap();
        plan.include(ins.file, &ins.fragments).unwrap();
        let f = ins
            .fragments
            .iter()
            .find(|f| f.text.contains(first))
            .unwrap();
        for (word, kind) in [
            ("24星屿01", Kind::Identifier),
            ("星屿集团", Kind::Organization),
        ] {
            let start = f.text.find(word).unwrap();
            plan.record_model_hints(
                &f.text,
                vec![ModelLocation {
                    occurrence: Occurrence {
                        file: ins.file,
                        location: f.location.clone(),
                        word: word.into(),
                        source: "ModelFusion",
                        snippet: first.into(),
                    },
                    range: start..start + word.len(),
                    anchor: None,
                }],
            )
            .unwrap();
            plan.edit(
                plan.version(),
                PlanEdit::ConfirmHint(
                    word.into(),
                    LowConfidenceMeta {
                        source: "ModelFusion",
                        suggested_kind: kind,
                        suggested_form: Form::Full,
                        linked_entity_original: None,
                    },
                ),
            )
            .unwrap();
        }
        let out = plan
            .preview(&p, &[src], &Options::default())
            .unwrap()
            .commit(&mut p)
            .unwrap()
            .files
            .remove(0);
        let masked = if format == Format::Docx {
            part(&out.data, DOC)
        } else {
            String::from_utf8(out.data.clone()).unwrap()
        };
        assert!(!masked.contains("星屿"));
        for word in ["24星屿01", "星屿集团"] {
            assert_eq!(masked.matches(&plan.tag(word).unwrap()).count(), 2);
        }
        let restored = p
            .doc_save_restored(input(format, &out.data, &policy), Selection::default())
            .unwrap()
            .data;
        if format == Format::Docx {
            assert_eq!(visible(&part(&restored, DOC)), visible(&part(&data, DOC)));
        } else {
            assert_eq!(restored, data);
        }
    }
}

#[test]
fn word_residue_prefers_readable_text_without_losing_hidden_hits() {
    let mut p = Project::new("合成".into()).unwrap();
    for name in ["星屿集团", "霁岚属性", "云帆注释", "藏屿内容"] {
        p.add(Kind::Sensitive, name.into(), vec![]).unwrap();
    }
    let data = docx(
        r#"<w:p secret="霁岚属性"><!--云帆注释--><w:r><w:t>担保方为</w:t></w:r><w:r><w:rPr><w:sz w:val="24"/></w:rPr><w:t>星屿集团。</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>藏屿内容</w:t></w:r></w:p>"#,
    );
    let hits = p.doc_scan_residue(Format::Docx, &data).unwrap();
    for name in ["霁岚属性", "云帆注释", "藏屿内容"] {
        assert!(hits.iter().any(|h| h.part == DOC && h.original == name));
    }
    let hit = hits
        .iter()
        .find(|h| h.part == DOC && h.original == "星屿集团")
        .unwrap();
    assert!(
        hit.snippet.contains("担保方为星屿集团。")
            && !hit.snippet.contains("<w:")
            && !hit.snippet.contains("</w:"),
        "{}",
        hit.snippet
    );
}
