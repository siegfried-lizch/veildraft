use veildraft_core::{
    Error,
    document::{Format, Input, Options, Policy, Selection, view},
    model::{AmountMode, Form, GlobalRules, Kind, Project},
    quick::{
        InputKind, QuickBatchPayload, Retention,
        merge::{Action, Resolution},
    },
};
fn project(full: &str) -> Project {
    let mut p = Project::new("合成项目".into()).unwrap();
    p.add(
        Kind::Company,
        full.into(),
        vec![(Form::Short, "合成简称".into())],
    )
    .unwrap();
    p
}
fn input<'a>(text: &'a str, policy: &'a Policy) -> Input<'a> {
    Input {
        format: Format::Txt,
        data: text.as_bytes(),
        policy,
    }
}
#[test]
fn confirm_only_revalidated_ranges() {
    let mut p = project("虚构甲样本");
    p.add(
        Kind::Company,
        "虚构乙样本".into(),
        vec![(Form::English, "Synthetic B".into())],
    )
    .unwrap();
    let policy = Policy::default();
    let doc = input(
        "😀公司A 公司A 公司A、B 公司A/ B 公司A简称 Company a company B [公司Z] 公司A、Q 【公司A】",
        &policy,
    );
    let result = p.doc_preview_restore(doc, Selection::default()).unwrap();
    let items = &result.report.suspect_items;
    assert_eq!(items.len(), 9);
    assert_eq!(items[0].suggestion.highlight_start, 2);
    assert_eq!(
        items[2].confirmation().unwrap().replacement,
        "虚构甲样本、虚构乙样本"
    );
    assert_eq!(
        items[3].confirmation().unwrap().replacement,
        "虚构甲样本/ 虚构乙样本"
    );
    assert_eq!(items[4].confirmation().unwrap().replacement, "合成简称");
    assert_eq!(items[5].confirmation().unwrap().replacement, "虚构甲样本");
    assert_eq!(
        items[6].suggestion.ambiguous_candidates,
        ["虚构乙样本", "Synthetic B"]
    );
    assert!(items[6..].iter().all(|i| i.confirmation().is_none()));
    let check = items[1].confirmation().unwrap();
    let before = p.events().len();
    for n in 0..4 {
        let mut tampered = check.clone();
        match n {
            0 => tampered.range = items[0].range.clone(),
            1 => tampered.location.clear(),
            2 => tampered.matched_text.clear(),
            _ => tampered.replacement.clear(),
        }
        assert!(matches!(
            p.save_confirmed(doc, Selection::default(), &[tampered]),
            Err(Error::SuspectMismatch)
        ));
    }
    assert_eq!(before, p.events().len());
    let out = p
        .save_confirmed(doc, Selection::default(), &[check])
        .unwrap();
    assert_eq!(out.report.total_suspect_count, 8);
    assert!(
        String::from_utf8(out.data)
            .unwrap()
            .starts_with("😀公司A 虚构甲样本 公司A、B")
    );
}
#[test]
fn scaled_review_is_never_confirmable() {
    let mut p = project("虚构零号");
    let opts = Options {
        mode: AmountMode::Scale,
        scale_confirmed: true,
        ..Default::default()
    };
    p.text_mask_inline("货款120元", &opts, true).unwrap();
    let r = p
        .text_restore_inline("新增330元", Selection::default(), false)
        .unwrap();
    let item = &r.report.suspect_items[0];
    assert!(item.inferred_value.is_some() && item.confirmation().is_none());
    assert_eq!(item.suggestion.context_snippet, "新增330元");
}
#[test]
fn search_offsets_selection_and_limits() {
    let blocks = || view::sections("正文", "😀合成简称合成\n无关\n合成");
    let mut req = view::Request {
        query: Some("合成".into()),
        limit: Some(1),
        ..Default::default()
    };
    req.overlay.extra_originals = vec!["合成".into(), "合成简称".into()];
    let page = view::page(blocks(), &[], None, req).unwrap();
    assert_eq!(
        (
            page.total_matches,
            page.matched_block_count,
            page.total_blocks
        ),
        (3, 2, 3)
    );
    assert!(page.has_more);
    let b = &page.blocks[0];
    assert_eq!(b.search_matches, [2..4, 6..8]);
    assert_eq!((b.highlights[0].start, b.highlights[0].end), (2, 6));
    assert!(view::check_selection(b.text, 2..6, "合成简称").is_ok());
    assert!(view::check_selection(b.text, 1..6, "合成简称").is_err());
    assert!(!view::valid_term("[公司A]"));
    let req = view::Request {
        limit: Some(500),
        offset: usize::MAX,
        ..Default::default()
    };
    let page = view::page(blocks(), &[], None, req).unwrap();
    assert_eq!(page.limit, 200);
    assert!(!page.has_more && page.blocks.is_empty());
}
#[test]
fn glossary_encodings_and_atomicity() {
    let mut p = project("虚构甲样本");
    let csv = "原文,类别,简称\r\n\"合成,乙\",企业,合乙；合乙\r\n虚构甲样本,公司,新简称\r\n全角Ａ,地址,\r\n全角A,地址,\r\n虚构丙,公司,合成简称\r\n甲方,,\r\n[公司A],,\r\n";
    let (bytes, _, _) = encoding_rs::GB18030.encode(csv);
    let plan = p.preview_bulk(&bytes, true, Kind::Sensitive).unwrap();
    assert!(plan.header_skipped);
    assert_eq!(plan.rows()[0].line_number, 2);
    let s = &plan.summary;
    assert_eq!(
        (
            s.will_add_count,
            s.will_append_alias_count,
            s.skipped_duplicate_count,
            s.conflict_count,
            s.short_alias_review_count
        ),
        (2, 1, 1, 3, 1)
    );
    assert!(p.commit_bulk(&plan, false).is_err());
    assert_eq!(p.entities().len(), 1);
    assert_eq!(p.commit_bulk(&plan, true).unwrap(), 1);
    assert!(!p.entities()[1].aliases[1].confirmed);
    let plan = p
        .preview_bulk(
            "#注释\n\n合成丁\t人名\n合成丁,人名,丁".as_bytes(),
            false,
            Kind::Person,
        )
        .unwrap();
    assert_eq!(plan.rows()[0].line_number, 3);
    p.commit_bulk(&plan, true).unwrap();
    assert_eq!(p.entities()[3].aliases.len(), 2);
    assert!(matches!(
        p.preview_bulk(&vec![0; 4194305], true, Kind::Company),
        Err(Error::BulkLimit)
    ));
    assert!(matches!(
        p.preview_bulk("同词\n".repeat(5001).as_bytes(), true, Kind::Company),
        Err(Error::BulkLimit)
    ));
}
fn export(p: &mut Project, text: &str) -> veildraft_core::document::Export {
    p.doc_export_masked(
        &[input(text, &Policy::default())],
        &Options {
            mode: AmountMode::Mask,
            ..Default::default()
        },
    )
    .unwrap()
}
fn payload() -> (QuickBatchPayload, String) {
    let mut q = project("虚构乙样本");
    q.add(Kind::Person, "虚构同名".into(), vec![]).unwrap();
    let ex = export(&mut q, "虚构乙样本委托虚构同名，货款130元");
    let text = String::from_utf8(ex.files[0].data.clone()).unwrap();
    (
        QuickBatchPayload::new(q, &ex, InputKind::Text, "合成".into(), Retention::OnExit).unwrap(),
        text,
    )
}
#[test]
fn merge_actions_and_independent_histories() {
    let (q, text) = payload();
    for action in [
        Action::KeepTargetMapping,
        Action::RetireTargetAndUseIncoming,
        Action::SkipIncomingEntity,
    ] {
        let mut p = project("虚构甲样本");
        p.add(Kind::Person, "虚构同名".into(), vec![]).unwrap();
        let history = "虚构甲样本付款200元";
        let old = export(&mut p, history);
        let plan = p.preview_merge_quick_batch(&q).unwrap();
        assert_eq!(plan.summary.reused_entity_count, 1);
        assert_eq!(plan.conflicts.len(), 1);
        assert!(matches!(
            p.apply_merge_quick_batch(&q, &[], None),
            Err(Error::Unresolved)
        ));
        p.apply_merge_quick_batch(
            &q,
            &[Resolution {
                conflict_id: "mc-0".into(),
                action,
            }],
            None,
        )
        .unwrap();
        assert_eq!(
            p.entities()[0].active,
            action != Action::RetireTargetAndUseIncoming
        );
        assert_eq!(
            p.entities().len(),
            if action == Action::SkipIncomingEntity {
                2
            } else {
                3
            }
        );
        assert_eq!(
            p.text_restore_inline(&text, Selection::default(), false)
                .unwrap()
                .data,
            "虚构乙样本委托虚构同名，货款130元".as_bytes()
        );
        assert_eq!(
            p.text_restore_inline(
                std::str::from_utf8(&old.files[0].data).unwrap(),
                Selection::default(),
                false
            )
            .unwrap()
            .data,
            history.as_bytes()
        );
        assert!(p.preview_merge_quick_batch(&q).is_err());
    }
}
#[test]
fn allowlist_and_short_code() {
    let (q, text) = payload();
    for action in [
        Action::KeepTargetAllowlist,
        Action::RemoveFromProjectAllowlist,
    ] {
        let mut p = Project::new("合成".into()).unwrap();
        let mut rules = GlobalRules::default();
        rules.allow.insert("虚构乙样本".into());
        p.apply_rules(&rules).unwrap();
        let plan = p.preview_merge_quick_batch(&q).unwrap();
        assert_eq!(plan.conflicts[0].kind, "AllowlistConflict");
        p.apply_merge_quick_batch(
            &q,
            &[Resolution {
                conflict_id: "mc-0".into(),
                action,
            }],
            None,
        )
        .unwrap();
        assert_eq!(
            p.rules().allowed("虚构乙样本"),
            action == Action::KeepTargetAllowlist
        );
        let name = format!("样例_脱敏_{}_修改.txt", q.meta.short_code);
        let policy = Policy::default();
        let changed = format!("{text}修订");
        let doc = input(&changed, &policy);
        let batch = p.batch_for_filename(&name, doc).unwrap();
        assert_eq!(batch, Some(p.batches()[0].id));
        let r = p
            .doc_preview_restore(doc, Selection { batch, file: None })
            .unwrap();
        assert_eq!(r.data, "虚构乙样本委托虚构同名，货款130元修订".as_bytes());
    }
}

#[test]
fn office_confirmation_preserves_revision_boundaries_and_formula() {
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    fn xml(bytes: &[u8], name: &str) -> String {
        let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }
    let word = r#"<w:ins w:id="92" w:author="合成"><w:r><w:t>公司A</w:t></w:r></w:ins><w:del w:id="93"><w:r><w:delText>公司A</w:delText></w:r></w:del></w:p>"#;
    let excel = r#"<row r="5"><c r="A5" t="inlineStr"><is><t>公司A 公司A</t></is></c><c r="B5"><f>IF(A5="公司A",1,0)</f><v>1</v></c></row></sheetData>"#;
    for (format, bytes, path, marker, extra) in [
        (
            Format::Docx,
            include_bytes!("../../../fixtures/ooxml/synthetic.docx").as_slice(),
            "word/document.xml",
            "</w:p>",
            word,
        ),
        (
            Format::Xlsx,
            include_bytes!("../../../fixtures/ooxml/synthetic.xlsx").as_slice(),
            "xl/worksheets/sheet1.xml",
            "</sheetData>",
            excel,
        ),
    ] {
        let mut src = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut dest = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let f = src.by_index(i).unwrap();
            if f.name().unwrap() != path {
                dest.raw_copy_file(f).unwrap();
            }
        }
        dest.start_file(path, SimpleFileOptions::default()).unwrap();
        dest.write_all(xml(bytes, path).replacen(marker, extra, 1).as_bytes())
            .unwrap();
        let data = dest.finish().unwrap().into_inner();
        let doc = Input {
            format,
            data: &data,
            policy: &Policy::default(),
        };
        let p = project("合成原词");
        let before = p.doc_preview_restore(doc, Selection::default()).unwrap();
        let items: Vec<_> = before
            .report
            .suspect_items
            .iter()
            .filter(|i| i.matched_text == "公司A")
            .collect();
        assert_eq!(items.len(), 2);
        let result = p
            .restore_confirmed(
                doc,
                Selection::default(),
                &[items[0].confirmation().unwrap()],
            )
            .unwrap();
        assert!(
            xml(&result.data, path).contains(
                &extra
                    .replacen("公司A", "合成原词", 1)
                    .replace("<v>1</v>", "")
            )
        );
    }
}

#[test]
fn identical_masked_content_requires_explicit_batch() {
    let (q, text) = payload();
    let mut p = project("虚构甲样本");
    p.add(Kind::Person, "虚构同名".into(), vec![]).unwrap();
    let old = export(&mut p, "虚构甲样本委托虚构同名，货款567元");
    assert_eq!(text.as_bytes(), old.files[0].data);
    p.apply_merge_quick_batch(
        &q,
        &[Resolution {
            conflict_id: "mc-0".into(),
            action: Action::KeepTargetMapping,
        }],
        None,
    )
    .unwrap();
    assert!(matches!(
        p.text_restore_inline(&text, Selection::default(), false),
        Err(Error::Selection(_))
    ));
    let native = Selection {
        batch: Some(old.batch),
        file: None,
    };
    assert_eq!(
        p.text_restore_inline(&text, native, false).unwrap().data,
        "虚构甲样本委托虚构同名，货款567元".as_bytes()
    );
}

#[test]
fn active_alias_and_overlay_use_original_unicode_spans() {
    let p = project("合成ABC");
    let mut r = view::Request::default();
    r.overlay.excluded_originals.push("合成ABC".into());
    let page = view::page(view::sections("正文", "😀合成ＡＢＣ"), &[], Some(&p), r).unwrap();
    let h = &page.blocks[0].highlights[0];
    assert_eq!((h.start, h.end, h.original), (2, 7, "合成ＡＢＣ"));
    assert!(h.state == view::State::Excluded);
    let mut oversized = view::Request::default();
    oversized.overlay.extra_originals = vec!["词".into(); 501];
    assert!(view::page(view::sections("正文", "词"), &[], None, oversized).is_err());
}

#[test]
fn ai_notice_only_at_the_start_of_returned_text() {
    use veildraft_core::document::{AI_NOTICE, for_ai};
    let mut p = project("虚构甲样本");
    let body = "  [公司A]确认。 \n";
    let expected = "  虚构甲样本确认。 \n";
    for text in [
        for_ai(body, true),
        format!(" \t\r\n{AI_NOTICE}  \r\n\r\n{body}"),
    ] {
        for record in [false, true] {
            let result = p
                .text_restore_inline(&text, Selection::default(), record)
                .unwrap();
            assert_eq!(result.report.total_suspect_count, 0);
            assert_eq!(result.report.total_exact_count, 1);
            assert_eq!(result.data, expected.as_bytes());
        }
    }
    let empty = Project::new("合成项目".into()).unwrap();
    for text in [
        format!("引用：{AI_NOTICE}\n\n正文"),
        format!("{AI_NOTICE}\n正文"),
        format!("{AI_NOTICE}补充\n\n正文"),
        format!("{}\n\n正文", AI_NOTICE.replace("真实信息", "示例")),
        "  普通正文 \r\n".into(),
    ] {
        let result = empty
            .doc_preview_restore(input(&text, &Policy::default()), Selection::default())
            .unwrap();
        assert_eq!(result.data, text.as_bytes());
    }
}

#[test]
fn ai_notice_does_not_shift_confirmations_or_pollute_batch_matching() {
    use veildraft_core::{document::for_ai, quick::masked_content};
    let mut p = project("虚构甲样本");
    let text = for_ai("😀公司A", true);
    let policy = Policy::default();
    let doc = Input {
        format: Format::Md,
        ..input(&text, &policy)
    };
    assert_eq!(masked_content(doc).unwrap(), "😀公司A");
    let result = p.doc_preview_restore(doc, Selection::default()).unwrap();
    assert_eq!(result.report.total_suspect_count, 1);
    let check = result.report.suspect_items[0].confirmation().unwrap();
    assert_eq!(check.range.start, "😀".len());
    let saved = p
        .save_confirmed(doc, Selection::default(), &[check])
        .unwrap();
    assert_eq!(saved.data, "😀虚构甲样本".as_bytes());
}

#[test]
fn ai_notice_examples_do_not_become_five_suspects_or_change_the_bom() {
    use veildraft_core::document::for_ai;
    let p = Project::new("合成项目".into()).unwrap();
    let policy = Policy::default();
    let body = "  正文\r\n";
    let wrapped = for_ai(body, true);
    let utf16 = |s: &str| {
        "\u{feff}"
            .encode_utf16()
            .chain(s.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    for (bytes, expected) in [
        (wrapped.as_bytes().to_vec(), body.as_bytes().to_vec()),
        (utf16(&wrapped), utf16(body)),
    ] {
        let result = p
            .doc_preview_restore(
                Input {
                    format: Format::Txt,
                    data: &bytes,
                    policy: &policy,
                },
                Selection::default(),
            )
            .unwrap();
        assert_eq!(result.report.total_suspect_count, 0);
        assert_eq!(result.data, expected);
    }
}
