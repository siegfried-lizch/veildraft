use super::*;
use std::{
    fs,
    io::{Cursor, Write},
};
use veildraft_core::model::Project;

struct Test {
    bus: Bus,
    cache: PathBuf,
    _dir: tempfile::TempDir,
}

impl Test {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cache = root.join("cache");
        let data = root.join("data");
        fs::create_dir(&cache).unwrap();
        fs::create_dir(&data).unwrap();
        let t = Self {
            bus: Bus::new(),
            cache,
            _dir: dir,
        };
        let args =
            json!({"platform":"android","dataDir":data,"cacheDir":t.cache,"nerAssetDir":null});
        for _ in 0..2 {
            let init = t.ok("mobile_init", args.clone());
            assert_eq!(init["initialized"], true);
            assert_eq!(init["nerEngine"]["availableModes"], json!(["ruleOnly"]));
            assert_eq!(init["quickSettings"]["memoryOnlyMode"], true);
        }
        t
    }
    fn call(&self, cmd: &str, params: Value) -> Value {
        let request = json!({"v":1,"id":"test","cmd":cmd,"params":params});
        let response = self.bus.call(request.to_string().as_bytes());
        assert_eq!(response["id"], "test");
        assert_eq!(response["v"], 1);
        response
    }
    fn ok(&self, cmd: &str, params: Value) -> Value {
        let mut r = self.call(cmd, params);
        assert_eq!(r["ok"], true, "{cmd} {}", r["error"]);
        r["data"].take()
    }
    fn inspect(&self, source: Value, flow: &str) -> Value {
        self.ok(
            "quick_inspect_input",
            json!({"taskId":"scan","source":source,"forceFlow":flow}),
        )
    }
    fn export(&self, scan: &Value) -> Value {
        self.ok("quick_export_masked", export_args(&scan["mask"]))
    }
    fn save(&self, source: Value) -> Value {
        let r = self.inspect(source, "Restore");
        let preview = &r["restore"]["restorePreview"];
        assert_eq!(
            preview["matchedTarget"]["targetKind"], "QuickBatch",
            "{}",
            r["restore"]["resolution"]
        );
        self.ok(
            "quick_save_restored",
            json!({"quickRestoreSessionId":preview["quickRestoreSessionId"]}),
        )
    }
}
fn export_args(mask: &Value) -> Value {
    json!({"quickSessionId":mask["quickSessionId"],"planVersion":mask["planVersion"],"taskId":"export","amountMode":"Mask","filePolicies":[],"excludedOriginals":[],"includedPublicOriginals":[]})
}
fn text(s: &str) -> Value {
    json!({"kind":"Text","text":s})
}
fn file(p: &Path) -> Value {
    json!({"kind":"Files","paths":[p]})
}

#[test]
fn text_round_trip_matches_shared_commands() {
    for original in [
        "甲方星屿零号示例公司向李律师支付1,234.56元。",
        include_str!("../../../../fixtures/v1.txt"),
    ] {
        let t = Test::new();
        let scan = t.inspect(text(original), "Mask");
        let args = |scan: &Value| {
            let mut args = export_args(&scan["mask"]);
            if original.contains("虚拟人甲") {
                args["extraManualTerms"] = json!([{"kind":"Person","original":"虚拟人甲"}]);
            }
            args
        };
        let masked = t.ok("quick_export_masked", args(&scan));
        let msg = masked["maskedText"].as_str().unwrap();
        assert_ne!(msg, original);
        let desktop = tempfile::tempdir().unwrap();
        let app = &AppState::new(Boot {
            self_check: true,
            mode: StorageMode::Standard,
            data: Ok(desktop.path().canonicalize().unwrap()),
        });
        app.update_prefs(|p| p.quick_settings.memory_only_mode = true)
            .unwrap();
        let input = json!({"source":text(original),"taskId":"desktop","forceFlow":"Mask"});
        let scan = quick::inspect(app, serde_json::from_value(input).unwrap(), None).unwrap();
        let result = quick::export(
            app,
            serde_json::from_value(args(&scan)).unwrap(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(result["maskedText"], msg);
        let formatted = t.ok(
            "text_format_for_ai",
            json!({"text":msg,"prependAiNotice":true}),
        );
        assert_eq!(formatted["formattedText"], document::for_ai(msg, true));
        assert_eq!(masked["maskedTextForAi"], formatted["formattedText"]);
        assert_eq!(t.save(text(msg))["restoredText"], original);
    }
}

fn fragments(path: &Path) -> Vec<String> {
    let p = Project::new("合成".into()).unwrap();
    p.doc_inspect_files(&[document::Input {
        data: &fs::read(path).unwrap(),
        format: document::Format::parse(path.to_str().unwrap()).unwrap(),
        policy: &Default::default(),
    }])
    .remove(0)
    .unwrap()
    .fragments
    .into_iter()
    .map(|f| f.text)
    .collect()
}
fn fixture(name: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/office-corpus")
            .join(name),
    )
    .unwrap()
}
#[test]
fn office_single_file() {
    for name in ["W01.docx", "W03.docx", "X01.xlsx", "E01.xlsx"] {
        let t = Test::new();
        let src = t.cache.join("inbox").join(name);
        fs::write(&src, fixture(name)).unwrap();
        let scan = t.inspect(file(&src), "Mask");
        let out = t.export(&scan);
        let result = &out["exportedFiles"][0];
        assert_eq!(result["residueScanPassed"], true, "{name}");
        let path = Path::new(result["outputPath"].as_str().unwrap());
        assert!(path.starts_with(t.cache.join("outbox/export")));
        assert_eq!(fs::read(&src).unwrap(), fixture(name));
        if name.ends_with(".xlsx") {
            assert_eq!(result["excelRecalcNotice"], true);
            assert!(result["publicAnchorMaskedCount"].is_number());
            let desktop = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
            let app = &AppState::new(Boot {
                self_check: true,
                mode: StorageMode::Standard,
                data: Ok(desktop.path().canonicalize().unwrap()),
            });
            app.update_prefs(|p| p.quick_settings.memory_only_mode = true)
                .unwrap();
            let req = json!({"source":file(&src),"taskId":"desk","forceFlow":"Mask"});
            let scan = quick::inspect(app, serde_json::from_value(req).unwrap(), None).unwrap();
            let mut args = export_args(&scan["mask"]);
            args["outputDir"] = json!(desktop.path());
            let desk =
                quick::export(app, serde_json::from_value(args).unwrap(), None, None).unwrap();
            for field in [
                "publicAnchorMaskedCount",
                "amountProcessedCount",
                "replacementCount",
            ] {
                assert_eq!(
                    result[field], desk["exportedFiles"][0][field],
                    "{name}: {field}"
                );
            }
        } else {
            let mut src_zip = zip::ZipArchive::new(Cursor::new(fixture(name))).unwrap();
            let mut masked = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
            let mut unchanged = 0;
            for i in 0..src_zip.len() {
                let mut part = src_zip.by_index(i).unwrap();
                let key = part.name().unwrap().into_owned();
                if key.ends_with(".xml")
                    && !key.starts_with("word/document")
                    && !key.starts_with("word/header")
                    && !key.starts_with("docProps/")
                {
                    let mut expected = vec![];
                    let mut actual = vec![];
                    std::io::copy(&mut part, &mut expected).unwrap();
                    std::io::copy(&mut masked.by_name(&key).unwrap(), &mut actual).unwrap();
                    assert!(expected == actual, "{name} {key}");
                    unchanged += 1;
                }
            }
            assert!(unchanged > 0);
            let saved = t.save(file(path));
            let back = Path::new(saved["outputPath"].as_str().unwrap());
            assert_eq!(fragments(&src), fragments(back), "{name}");
        }
    }
}

#[test]
fn unsupported_and_untrusted_sources() {
    let t = Test::new();
    let err = |source| {
        t.call(
            "quick_inspect_input",
            json!({"taskId":"scan","source":source}),
        )["error"]["code"]
            .clone()
    };
    for (name, code) in [
        ("P20.pdf", "ERR_MOBILE_PDF_UNSUPPORTED"),
        ("a.PNG", "ERR_MOBILE_OCR_UNSUPPORTED"),
        ("a.doc", "ERR_UNSUPPORTED_FORMAT"),
        ("a.xlsm", "ERR_UNSUPPORTED_FORMAT"),
    ] {
        let p = t.cache.join("inbox").join(name);
        fs::write(
            &p,
            if name == "P20.pdf" {
                fixture(name)
            } else {
                vec![]
            },
        )
        .unwrap();
        assert_eq!(err(file(&p)), code);
    }
    assert_eq!(
        err(json!({"kind":"Files","paths":["a","b"]})),
        "ERR_MOBILE_FILE_COUNT_LIMIT"
    );
    let outside = t._dir.path().join("outside.txt");
    fs::write(&outside, "private").unwrap();
    assert_eq!(err(file(&outside)), "ERR_INVALID_INPUT");
    #[cfg(unix)]
    {
        let link = t.cache.join("inbox/link.txt");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert_eq!(err(file(&link)), "ERR_INVALID_INPUT");
    }
    assert_eq!(
        err(file(&t.cache.join("inbox/../escape.txt"))),
        "ERR_INVALID_INPUT"
    );
    assert_eq!(
        err(json!({"kind":"Files","paths":["a"],"folderRoot":t.cache})),
        "ERR_INVALID_INPUT"
    );
    let mut z = zip::ZipWriter::new_append(Cursor::new(fixture("W01.docx"))).unwrap();
    z.start_file(
        "word/embeddings/oleObject1.bin",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    z.write_all(b"synthetic").unwrap();
    let path = t.cache.join("inbox/ole.docx");
    fs::write(&path, z.finish().unwrap().into_inner()).unwrap();
    assert_eq!(err(file(&path)), "ERR_EMBEDDED_OLE_BLOCKED");
}

#[test]
fn progress_and_cancel_bypass_worker_lock() {
    let t = Test::new();
    let s = t.bus.session.get().unwrap();
    let _guard = lock(&t.bus.serial);
    let slot = s.progress.clone();
    let ch: Channel<ProgressDto> = Arc::new(move |dto| *lock(&slot) = Some(dto));
    let mut active = crate::state::Progress::new(&s.app, "running", Some(&ch));
    active.send("Reading", 0, 1, "读取", true);
    let poll = || t.ok("task_poll_progress", json!({"taskId":"running"}));
    assert_eq!(poll()["progress"]["phase"], "Reading");
    assert!(!t.bus.cancel("other"));
    assert!(t.bus.cancel("running"));
    assert_eq!(active.check().unwrap_err().code, Code::Cancelled);
    drop(active);
    assert_eq!(poll()["done"], true);
    assert!(!t.bus.cancel("running"));
}

#[test]
fn existing_literal_is_not_masked_twice() {
    let t = Test::new();
    let scan = t.inspect(text(include_str!("../../../../fixtures/m0.txt")), "Mask");
    let r = t.call("quick_export_masked", export_args(&scan["mask"]));
    assert_eq!(r["error"]["code"], "ERR_CONFLICT");
    assert_eq!(r["error"]["detail"]["reason"], "Literal");
}

#[test]
fn settings_key_exchange_and_session_only_delete() {
    let t = Test::new();
    for mode in ["localLarge", "localLite"] {
        let r = t.call("app_update_settings", json!({"recognitionMode":mode}));
        assert_eq!(r["error"]["code"], "ERR_MOBILE_MODE_UNSUPPORTED");
    }
    t.ok("app_update_settings", json!({"maskRegionsByDefault":true}));
    assert_eq!(
        t.ok("app_get_settings", json!({}))["settings"]["maskRegionsByDefault"],
        true
    );
    let sample = "李律师核对款项12345元。";
    let scan = t.inspect(text(sample), "Mask");
    let masked = t.export(&scan);
    let id = &masked["batch"]["batchId"];
    let key = t.ok(
        "quick_export_key_file",
        json!({"batchId":id,"password":"合成口令"}),
    );
    let path = Path::new(key["outputPath"].as_str().unwrap());
    assert!(path.starts_with(t.cache.join("outbox")));
    assert!(
        fs::read(path)
            .unwrap()
            .starts_with(b"age-encryption.org/v1")
    );
    t.ok("quick_delete_batch", json!({"batchId":id}));
    assert_eq!(t.ok("quick_list_batches", json!({}))["memoryBatchCount"], 0);
    let r = t.ok(
        "quick_import_key_file",
        json!({"path":path,"password":"合成口令"}),
    );
    assert_eq!(r["batch"]["memoryOnly"], true);
    let msg = text(masked["maskedText"].as_str().unwrap());
    let found = t.ok("quick_match_batches", json!({"source":msg}));
    let target = &found["candidates"][0];
    let preview=t.ok("quick_preview_restore",json!({"taskId":"restore","source":msg,"targetKind":target["targetKind"],"targetId":target["targetId"]}));
    assert_eq!(preview["restoredText"], sample);
}

#[test]
fn invalid_output_and_error_details_never_disclose_input() {
    let t = Test::new();
    let mut args = export_args(&t.inspect(text("李律师支付123元。"), "Mask")["mask"]);
    args["outputDir"] = json!(t._dir.path());
    assert_eq!(
        t.call("quick_export_masked", args)["error"]["code"],
        "ERR_INVALID_INPUT"
    );
    let error = CommandError::new(Code::Candidates)
        .detail("plan", json!({"original":"合成隐私"}))
        .detail("planVersion", 2.into());
    let dto = Failure::Shared(error).dto();
    assert!(!dto.to_string().contains("合成隐私"));
    assert_eq!(dto["detail"]["planVersion"], 2);
}
