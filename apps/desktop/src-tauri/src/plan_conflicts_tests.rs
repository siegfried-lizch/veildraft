//! 真实命令层回归，全部用内存合成的 Word，默认执行，无需 WebView 或模型。
use super::*;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn mixed_word() -> Vec<u8> {
    let mut doc = ZipWriter::new(Cursor::new(Vec::new()));
    let mut base = zip::ZipArchive::new(Cursor::new(include_bytes!(
        "../../../../fixtures/ooxml/synthetic.docx"
    )))
    .unwrap();
    for i in 0..base.len() {
        let entry = base.by_index(i).unwrap();
        if entry.name().unwrap() != "word/document.xml" {
            doc.raw_copy_file(entry).unwrap();
        }
    }
    doc.start_file("word/document.xml", SimpleFileOptions::default())
        .unwrap();
    write!(doc,r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#).unwrap();
    for text in [
        "占注册资本的 100%，按面值的 100% 发行，注册资本实缴比例 51.00%，注册资本对应股数 1,000 万股。",
        "法定利率 3.85%及变动 (-12.5%)。",
        "股东星河科技注册资本 6420元。",
        "合成星河科技有限公司（以下简称“星河科技”或“星河示例”），出资８７．６５元，持股32.1%，合成远山材料有限公司，持股67.9%，出资234.56元。",
    ] {
        write!(doc, "<w:p><w:r><w:t>{text}</w:t></w:r></w:p>").unwrap();
    }
    write!(doc, "<w:tbl>").unwrap();
    for cell in ["金额（元）", "54.01%", "734.56"] {
        write!(
            doc,
            "<w:tr><w:tc><w:p><w:r><w:t>{cell}</w:t></w:r></w:p></w:tc></w:tr>"
        )
        .unwrap();
    }
    write!(doc, "</w:tbl></w:body></w:document>").unwrap();
    doc.finish().unwrap().into_inner()
}

#[test]
fn desktop_numeric_matrix() {
    let bytes = mixed_word();
    for fast in [false, true] {
        for amount in ["Pass", "Mask", "Scale"] {
            for ratio in ["Mask", "Pass"] {
                for quantity in ["Mask", "Pass"] {
                    println!("极速={fast} 金额={amount} 比率={ratio} 定量={quantity}");
                    run_numeric_case(&bytes, fast, amount, ratio, quantity);
                }
            }
        }
    }
}

fn run_numeric_case(bytes: &[u8], fast: bool, amount: &str, ratio: &str, quantity: &str) {
    let (dir, s) = setup_mode(fast);
    let src = dir.path().join("合成混排.docx");
    fs::write(&src, bytes).unwrap();
    let dst = dir.path().join("输出");
    fs::create_dir(&dst).unwrap();
    let inspect = |path: &Path| {
        quick::inspect(
            &s,
            req(json!({"source":{"kind":"Files","paths":[path]},"taskId":"drop"})),
            None,
        )
        .unwrap()
    };
    let scan = if fast {
        inspect(&src)["mask"].take()
    } else {
        json!(
            doc::doc_inspect_files(&s, req(json!({"paths":[src],"taskId":"scan"})), None).unwrap()
        )
    };
    check_summary(
        &scan,
        json!({
            "amountCount":5, "tableAmountCount":1, "publicAnchorCount":2,
            "ratioCount":7, "tableRatioCount":1, "quantityCount":1, "tableQuantityCount":0
        }),
    );
    let cols = scan["files"][0]["wordTables"][0]["candidateAmountColumns"]
        .as_array()
        .unwrap();
    assert_eq!(cols.len(), 2);
    assert!(
        cols.iter()
            .all(|c| c["sampleCount"] == 1 && c["defaultSelected"] == true)
    );
    assert!(cols.iter().any(|c| c["columnRef"] == "A:Ratio"));
    let mut r = json!({
        "taskId":"exp", "planVersion":scan["plan"]["planVersion"], "outputDir":dst,
        "amountMode":amount, "ratioMode":ratio, "quantityMode":quantity,
        "excludedOriginals":[], "includedPublicOriginals":[],
        "filePolicies":[{"fileId":scan["files"][0]["fileId"],"revisionPolicy":"MaskRevisionsKeepTrack"}]
    });
    r["scaleRiskConfirmed"] = json!(amount == "Scale");
    let result = if fast {
        r["quickSessionId"] = scan["quickSessionId"].clone();
        if amount == "Scale" {
            let mut unconfirmed = r.clone();
            unconfirmed["scaleRiskConfirmed"] = json!(false);
            let err = quick::export(&s, req(unconfirmed), None, None).unwrap_err();
            assert_eq!(err.code, Code::InvalidInput);
            assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
            let batches = quick::list(&s).unwrap();
            assert_eq!(batches["memoryBatchCount"], 0);
            assert_eq!(batches["diskBatchCount"], 0);
        }
        quick::export(&s, req(r), None, None).unwrap()
    } else {
        r["scanSessionId"] = scan["scanSessionId"].clone();
        r["targetFileId"] = scan["files"][0]["fileId"].clone();
        let preview = json!(doc::doc_preview_mask(&s, req(r.clone())).unwrap());
        assert_eq!(preview["pendingBlockers"], json!([]));
        json!(doc::doc_export_masked(&s, req(r), None).unwrap())
    };
    let file = &result["exportedFiles"][0];
    assert_eq!(file["residueScanPassed"], true);
    assert_eq!(file["publicAnchorMaskedCount"], 2);
    assert_eq!(
        file["amountProcessedCount"],
        if amount == "Pass" { 2 } else { 5 }
    );
    let path = file["outputPath"].as_str().unwrap();
    let masked = read_fragments(path)
        .into_iter()
        .map(|f| f.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        masked.matches("[比率").count(),
        if ratio == "Mask" { 7 } else { 0 }
    );
    assert_eq!(
        masked.matches("[数值").count(),
        usize::from(quantity == "Mask")
    );
    assert_eq!(
        masked.matches("[金额").count(),
        if amount == "Mask" { 5 } else { 2 }
    );
    assert!(masked.contains("股东[公司A简称1]注册资本 [金额"));
    assert_eq!(masked.matches("[公司").count(), 5);
    let mut hidden = vec![
        "合成星河科技有限公司",
        "合成远山材料有限公司",
        "星河科技",
        "星河示例",
        "6420元",
        "3.85%",
    ];
    for (hide, words) in [
        (
            ratio == "Mask",
            &["100%", "51.00%", "-12.5%", "32.1%", "67.9%", "54.01%"][..],
        ),
        (quantity == "Mask", &["1,000 万股"][..]),
        (
            amount != "Pass",
            &["８７．６５元", "234.56元", "734.56"][..],
        ),
    ] {
        for word in words {
            if hide {
                hidden.push(word)
            } else {
                assert!(masked.contains(word), "{word} 应保留");
            }
        }
    }
    let words = hidden.into_iter().map(str::to_string).collect::<Vec<_>>();
    assert!(corpus::matches(&fs::read(path).unwrap(), &words).is_empty());
    let saved = if fast {
        let flow = inspect(Path::new(path));
        assert_eq!(flow["restore"]["resolution"], "UniqueHighConfidence");
        let id = &flow["restore"]["restorePreview"]["quickRestoreSessionId"];
        quick::save(&s, req(json!({"quickRestoreSessionId":id}))).unwrap()
    } else {
        let p = json!(
            doc::doc_preview_restore(
                &s,
                req(json!({"source":{"kind":"File","path":path},"taskId":"restore"})),
                None
            )
            .unwrap()
        );
        json!(
            doc::doc_save_restored(&s, req(json!({"restoreSessionId":p["restoreSessionId"]})))
                .unwrap()
        )
    };
    let fragments = |path: &str| {
        read_fragments(path)
            .into_iter()
            .map(|f| (f.location, f.text))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        fragments(saved["outputPath"].as_str().unwrap()),
        fragments(src.to_str().unwrap())
    );
    assert_eq!(fs::read(src).unwrap(), bytes);
}

fn check_summary(scan: &Value, expected: Value) {
    assert_eq!(scan["numericSummary"], expected);
    assert_eq!(scan["files"][0]["numericSummary"], expected);
    assert_eq!(
        scan["amounts"].as_array().unwrap().len() as u64,
        expected["amountCount"].as_u64().unwrap()
    );
    for (key, count) in expected.as_object().unwrap() {
        assert_eq!(&scan["summary"][key], count);
    }
}

#[test]
fn csv_column_defaults_and_counts_in_both_modes() {
    let original = "金额,持股比例,员工人数,注册资本\r\n8523.78,13.42%,518,9956.12\r\n45.6%,37.89,206人,2657.89\r\n824吨,57.34%,623,6734.25\r\n";
    for fast in [true, false] {
        for (keys, amounts, ratios, quantities) in [
            (None, 4, 4, 4),
            (Some(json!(["A:Ratio", "C"])), 3, 1, 3),
            (Some(json!(["A", "B", "A:Quantity"])), 4, 3, 1),
            (Some(json!([])), 3, 0, 0),
        ] {
            let (dir, s) = setup_mode(fast);
            let src = dir.path().join("合成混列.csv");
            fs::write(&src, original).unwrap();
            let scan = if fast {
                quick::inspect(
                    &s,
                    req(json!({"source":{"kind":"Files","paths":[src]},"taskId":"inspect"})),
                    None,
                )
                .unwrap()["mask"]
                    .take()
            } else {
                json!(
                    doc::doc_inspect_files(
                        &s,
                        req(json!({"paths":[src],"taskId":"inspect"})),
                        None
                    )
                    .unwrap()
                )
            };
            check_summary(
                &scan,
                json!({"amountCount":4,"tableAmountCount":4,"publicAnchorCount":3,"ratioCount":4,"tableRatioCount":4,"quantityCount":4,"tableQuantityCount":4}),
            );
            let csv = &scan["files"][0]["csvInfo"];
            assert_eq!(csv["columnCount"], 4);
            let cols = csv["candidateAmountColumns"].as_array().unwrap();
            assert_eq!(cols.len(), 6);
            for col in cols {
                let key = col["columnRef"].as_str().unwrap();
                assert_eq!(col["defaultSelected"], true);
                assert_eq!(col["publicAnchorCount"], if key == "D" { 3 } else { 0 });
                assert_eq!(col["sampleCount"], if key.starts_with('A') { 1 } else { 3 });
            }
            let mut policy = json!({"fileId":"f0"});
            if let Some(columns) = keys {
                policy["selectedCsvColumns"] = columns;
            }
            let mut r = json!({"taskId":"export","planVersion":scan["planVersion"],"amountMode":"Mask","ratioMode":"Mask","quantityMode":"Mask","filePolicies":[policy],"excludedOriginals":[],"includedPublicOriginals":[],"scaleRiskConfirmed":false});
            let out = if fast {
                r["quickSessionId"] = scan["quickSessionId"].clone();
                quick::export(&s, req(r), None, None).unwrap()
            } else {
                r["scanSessionId"] = scan["scanSessionId"].clone();
                json!(doc::doc_export_masked(&s, req(r), None).unwrap())
            };
            let result = &out["exportedFiles"][0];
            let text = fs::read_to_string(result["outputPath"].as_str().unwrap()).unwrap();
            assert_eq!(text.matches("[金额").count(), amounts);
            assert_eq!(text.matches("[比率").count(), ratios);
            assert_eq!(text.matches("[数值").count(), quantities);
            assert_eq!(result["publicAnchorMaskedCount"], 3);
            assert_eq!(result["residueScanPassed"], true);
        }
    }
}

#[test]
fn scaled_output_does_not_authorize_hidden_duplicate() {
    let mut z = ZipWriter::new_append(Cursor::new(mixed_word())).unwrap();
    z.start_file("custom/extra.xml", SimpleFileOptions::default())
        .unwrap();
    write!(z, "<note>54.01%</note>").unwrap();
    let bytes = z.finish().unwrap().into_inner();
    for fast in [true, false] {
        let (dir, s) = setup_mode(fast);
        let path = dir.path().join("合成拦截.docx");
        fs::write(&path, &bytes).unwrap();
        let dst = dir.path().join("输出");
        fs::create_dir(&dst).unwrap();
        let scan = if fast {
            quick::inspect(
                &s,
                req(json!({"source":{"kind":"Files","paths":[path]},"taskId":"inspect"})),
                None,
            )
            .unwrap()["mask"]
                .take()
        } else {
            json!(
                doc::doc_inspect_files(&s, req(json!({"paths":[path],"taskId":"scan"})), None)
                    .unwrap()
            )
        };
        let mut r = json!({"taskId":"export","planVersion":scan["plan"]["planVersion"],"amountMode":"Scale","scaleRiskConfirmed":true,"ratioMode":"Mask","quantityMode":"Mask","filePolicies":[{"fileId":scan["files"][0]["fileId"],"revisionPolicy":"MaskRevisionsKeepTrack"}],"excludedOriginals":[],"includedPublicOriginals":[],"outputDir":dst});
        let err = if fast {
            r["quickSessionId"] = scan["quickSessionId"].clone();
            quick::export(&s, req(r), None, None).unwrap_err()
        } else {
            r["scanSessionId"] = scan["scanSessionId"].clone();
            doc::doc_export_masked(&s, req(r), None)
                .err()
                .expect("隐藏部件残留必须拦截")
        };
        assert_eq!(err.code, Code::ResidueDetected);
        assert!(
            err.detail.unwrap()["hits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["location"] == "custom/extra.xml")
        );
        assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
