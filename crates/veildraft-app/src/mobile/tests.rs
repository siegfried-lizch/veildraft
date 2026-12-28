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
        let returned = text(formatted["formattedText"].as_str().unwrap());
        let preview = t.inspect(returned.clone(), "Restore");
        let restored = &preview["restore"]["restorePreview"];
        assert_eq!(restored["report"]["totalSuspectCount"], 0);
        assert_eq!(restored["restoredText"], original);
        assert_eq!(t.save(returned)["restoredText"], original);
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
        let preview = t.ok("mobile_preview_output", json!({"path":path,"offset":0}));
        assert!(!preview["text"].as_str().unwrap().is_empty());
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

impl Test {
    fn keyed() -> (Self, Value) {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cache = root.join("cache");
        let data = root.join("data");
        fs::create_dir(&cache).unwrap();
        fs::create_dir(&data).unwrap();
        let args = json!({"platform":"ios","dataDir":data,"cacheDir":cache,"deviceMasterKeyHex":"83".repeat(32)});
        let t = Self {
            bus: Bus::new(),
            cache,
            _dir: dir,
        };
        let init = t.ok("mobile_init", args.clone());
        assert_eq!(init["quickSettings"]["memoryOnlyMode"], false);
        (t, args)
    }
}
#[test]
fn device_storage_restart_and_clear() {
    let (mut t, init) = Test::keyed();
    let sample = "李律师支付12345元。";
    let out = t.export(&t.inspect(text(sample), "Mask"));
    let id = &out["batch"]["batchId"];
    assert_eq!(out["memoryOnly"], false);
    let key = t.ok(
        "quick_export_key_file",
        json!({"batchId":id,"password":"合成口令"}),
    );
    let path = &key["outputPath"];
    t.ok("quick_delete_batch", json!({"batchId":id}));
    assert_eq!(
        t.call(
            "quick_import_key_file",
            json!({"path":path,"password":"wrong"})
        )["error"]["code"],
        "ERR_CRYPTO_UNLOCK_FAILED"
    );
    let r = t.ok(
        "quick_import_key_file",
        json!({"path":path,"password":"合成口令","persistToDisk":true}),
    );
    assert_eq!(r["batch"]["memoryOnly"], false);
    assert_eq!(r["batch"]["retentionAtCreation"], "Days7");
    t.ok(
        "rules_quick_upsert",
        json!({"term":"星河能源","action":"Block"}),
    );
    t.ok("app_update_settings", json!({"retention":"Days30"}));
    let root = t._dir.path().join("data");
    let blob = fs::read(root.join("global-rules.age")).unwrap();
    assert!(blob.starts_with(b"age-encryption.org/v1"));
    assert!(!String::from_utf8_lossy(&blob).contains("星河能源"));
    t.bus = Bus::new();
    let mut wrong = init.clone();
    wrong["deviceMasterKeyHex"] = json!("42".repeat(32));
    assert_eq!(t.call("mobile_init", wrong)["ok"], false);
    assert_eq!(
        t.ok("mobile_init", init)["quickSettings"]["retention"],
        "Days30"
    );
    assert_eq!(
        t.ok("rules_get_global", json!({}))["block"],
        json!(["星河能源"])
    );
    assert_eq!(t.ok("quick_list_batches", json!({}))["diskBatchCount"], 1);
    assert_eq!(
        t.save(text(out["maskedText"].as_str().unwrap()))["restoredText"],
        sample
    );
    let r = t.ok(
        "quick_clear_all_batches",
        json!({"scope":"All","includeReadonlyPacks":true}),
    );
    assert_eq!(r["deletedCount"], 1);
    assert_eq!(r["failedCount"], 0);
    assert!(!root.join("global-rules.age").exists());
    assert!(!root.join("identity.sealed").exists());
    assert_eq!(t.ok("quick_list_batches", json!({}))["diskBatchCount"], 0);
}

#[test]
fn pack_preview_is_readonly_and_expires_on_delete() {
    use veildraft_core::{model::Kind, vault::Vault};
    let (mut t, init) = Test::keyed();
    let mut p = Project::new("合成".into()).unwrap();
    for name in [
        "星河能源有限公司",
        "星港能源有限公司",
        "星岛能源有限公司",
        "星湖能源有限公司",
        "星溪能源有限公司",
    ] {
        p.add(Kind::Company, name.into(), vec![]).unwrap();
    }
    for text in ["星河能源有限公司", "星港能源有限公司"] {
        p.text_mask_inline(text, &Default::default(), true).unwrap();
    }
    let (vault, _) = Vault::create(&t._dir.path().join("source"), p, "合成口令".into()).unwrap();
    let bytes = vault
        .export_pack("source", "1.0.0", 123, "合成口令".into())
        .unwrap();
    let path = t.cache.join("inbox/desktop.veildraft-pack");
    fs::write(&path, bytes).unwrap();
    let check = t.ok(
        "pack_inspect_readonly",
        json!({"taskId":"unlock","path":path,"password":"合成口令"}),
    );
    assert_eq!(check["entityCount"], 5);
    assert_eq!(check["batchCount"], 2);
    let id = &check["projectId"];
    t.ok(
        "pack_import_readonly",
        json!({"packSessionId":check["packSessionId"]}),
    );
    t.bus = Bus::new();
    assert_eq!(t.ok("mobile_init", init)["readonlyPackCount"], 1);
    let source = text("[公司A]");
    assert_eq!(
        t.ok("quick_match_batches", json!({"source":source}))["candidates"][0]["targetId"],
        *id
    );
    let args = json!({"taskId":"read","targetKind":"ReadonlyPack","targetId":id,"source":source,"projectBatchId":check["batchIds"][0]});
    assert_eq!(
        t.call("quick_export_masked", args.clone())["error"]["code"],
        "ERR_MOBILE_PACK_READONLY"
    );
    let preview = t.ok("quick_preview_restore", args.clone());
    assert_eq!(preview["restoredText"], "星河能源有限公司");
    assert_eq!(
        t.ok(
            "quick_save_restored",
            json!({"quickRestoreSessionId":preview["quickRestoreSessionId"]})
        )["restoredText"],
        preview["restoredText"]
    );
    let again = t.ok("quick_preview_restore", args);
    t.ok("pack_delete_readonly", json!({"projectId":id}));
    assert_eq!(
        t.call(
            "quick_save_restored",
            json!({"quickRestoreSessionId":again["quickRestoreSessionId"]})
        )["ok"],
        false
    );
}

#[test]
fn transient_memory_pressure_is_rechecked_on_the_next_scan() {
    let t = Test::new();
    let s = t.bus.session.get().unwrap();
    *lock(&s.app.ner_status) = settings::Ner::Deferred(settings::RecognitionMode::LocalLite);
    let status = t.ok("app_get_ner_status", json!({}));
    assert_eq!(status["activeMode"], "ruleOnly");
    assert_eq!(status["requestedMode"], "localLite");
    assert!(status["degradedReason"].as_str().unwrap().contains("内存"));
    // This fixture only has rules. A new scan must re-evaluate its preferences.
    let scan = t.inspect(text("星河能源有限公司"), "Mask");
    assert_eq!(scan["lowMemoryDegraded"], false);
    assert!(matches!(*lock(&s.app.ner_status), settings::Ner::Disabled));
}

#[test]
fn temp_scope_and_pressure() {
    let t = Test::new();
    let keep = t.cache.join("inbox/keep.txt");
    fs::write(&keep, "keep").unwrap();
    fs::write(t.cache.join("inbox/old.txt"), "old").unwrap();
    fs::write(t.cache.join("outbox/old.txt"), "old").unwrap();
    let outside = t._dir.path().join("outside");
    fs::write(&outside, "outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, t.cache.join("inbox/link")).unwrap();
    let r = t.ok(
        "mobile_cleanup_temp",
        json!({"scope":"Inbox","keepPaths":[keep]}),
    );
    assert_eq!(r["removedFiles"], 1);
    assert!(keep.is_file() && outside.is_file() && t.cache.join("outbox/old.txt").is_file());
    for args in [
        json!({"availableMemoryMb":420}),
        json!({"availableMemoryMb":550,"thermalState":"Critical"}),
    ] {
        assert_eq!(
            t.ok("mobile_update_runtime_state", args)["modelAllowedByMemory"],
            false
        );
    }
    assert_eq!(t.inspect(text("测试"), "Mask")["lowMemoryDegraded"], true);
    let r = t.ok(
        "mobile_update_runtime_state",
        json!({"availableMemoryMb":550,"lowPowerMode":true}),
    );
    assert_eq!(r["recommendedThreads"], 1);
    assert_eq!(r["modelAllowedByMemory"], true);
    for n in [20000, 20001] {
        let r = t.inspect(text(&"字".repeat(n)), "Mask");
        assert_eq!(r["modelSkippedDueToLength"], n > 20000);
    }
}

#[test]
fn require_alias_and_region_review() {
    let t = Test::new();
    for (input, first, code, next) in [
        (
            "星河能源有限公司（以下简称“星河”）通知星河办理。",
            None,
            "ERR_SHORT_ALIAS_UNCONFIRMED",
            "星河",
        ),
        (
            "江苏省发展和改革委员会位于江苏省。",
            Some("江苏省"),
            "ERR_RESIDUE_DETECTED",
            "江苏省发展和改革委员会",
        ),
    ] {
        let scan = t.inspect(text(input), "Mask");
        let mut args = export_args(&scan["mask"]);
        let toggle = |args: &mut Value, original: &str| {
            let plan=t.ok("mask_plan_update",json!({"scanSessionId":args["quickSessionId"],"planVersion":args["planVersion"],"action":"toggle","original":original,"selected":true}));
            args["planVersion"] = plan["planVersion"].clone();
        };
        if let Some(term) = first {
            toggle(&mut args, term)
        }
        assert_eq!(
            t.call("quick_export_masked", args.clone())["error"]["code"],
            code
        );
        toggle(&mut args, next);
        assert!(
            !t.ok("quick_export_masked", args)["maskedText"]
                .as_str()
                .unwrap()
                .contains(next)
        );
    }
}

#[test]
fn mask_presentation_embedded_workbook_by_default() {
    let t = Test::new();
    let mut ppt = zip::ZipWriter::new_append(Cursor::new(
        include_bytes!("../../../../fixtures/ooxml/synthetic.pptx").to_vec(),
    ))
    .unwrap();
    let part = "ppt/embeddings/book.xlsx";
    ppt.start_file(part, zip::write::SimpleFileOptions::default())
        .unwrap();
    let xlsx = include_bytes!("../../../../fixtures/ooxml/synthetic.xlsx");
    ppt.write_all(xlsx).unwrap();
    let src = t.cache.join("inbox/demo.pptx");
    fs::write(&src, ppt.finish().unwrap().into_inner()).unwrap();
    let out = t.export(&t.inspect(file(&src), "Mask"));
    let path = Path::new(out["exportedFiles"][0]["outputPath"].as_str().unwrap());
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut body = Vec::new();
    std::io::copy(&mut zip.by_name(part).unwrap(), &mut body).unwrap();
    assert!(body != xlsx);
}

fn with_parts(name: &str, parts: &[(&str, &[u8])]) -> Vec<u8> {
    let data = if name == "synthetic.pptx" {
        include_bytes!("../../../../fixtures/ooxml/synthetic.pptx").to_vec()
    } else {
        fixture(name)
    };
    let mut zip = zip::ZipWriter::new_append(Cursor::new(data)).unwrap();
    for (path, bytes) in parts {
        zip.start_file(*path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn mobile_review_snapshot_is_readonly_and_scoped() {
    let t = Test::new();
    let path = t.cache.join("inbox/new.docx");
    fs::write(
        &path,
        with_parts(
            "W01.docx",
            &[("custom/extra.xml", "<x>电话13800138000。</x>".as_bytes())],
        ),
    )
    .unwrap();
    let scan = t.inspect(file(&path), "Mask");
    let mut args = export_args(&scan["mask"]);
    let err = t.call("quick_export_masked", args.clone());
    assert_eq!(err["error"]["code"], "ERR_REVIEW_CANDIDATES");
    assert!(!err.to_string().contains("13800138000"));
    let query = json!({"quickSessionId":args["quickSessionId"],"taskId":"export","planVersion":err["error"]["detail"]["planVersion"]});
    let cmd = "quick_get_export_review";
    for (key, bad) in [
        ("quickSessionId", json!("other")),
        ("taskId", json!("wrong")),
        ("planVersion", args["planVersion"].clone()),
        ("action", json!("edit")),
    ] {
        let mut q = query.clone();
        q[key] = bad;
        assert_eq!(t.call(cmd, q)["ok"], false);
    }
    let data = t.ok(cmd, query.clone());
    assert!(data["plan"].to_string().contains("13800138000"));
    assert_eq!(t.ok(cmd, query.clone()), data);
    let context = json!({"quickSessionId":args["quickSessionId"],"original":"13800138000"});
    let sample = t.ok("quick_get_context_samples", context.clone());
    assert_eq!(sample["totalOccurrences"], 1);
    assert_eq!(sample["samples"][0]["location"], "custom/extra.xml");
    assert!(
        sample["samples"][0]["beforeSnippet"]
            .as_str()
            .unwrap()
            .contains("13800138000")
    );
    assert!(
        !sample["samples"][0]["afterSnippet"]
            .as_str()
            .unwrap()
            .contains("13800138000")
    );
    let mut next = context;
    next["offset"] = json!(1);
    assert_eq!(
        t.ok("quick_get_context_samples", next)["samples"],
        json!([])
    );
    assert!(
        t.ok("quick_list_batches", json!({}))["batches"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    args["planVersion"] = query["planVersion"].clone();
    let out = t.ok("quick_export_masked", args);
    let output = fs::File::open(out["exportedFiles"][0]["outputPath"].as_str().unwrap()).unwrap();
    let mut zip = zip::ZipArchive::new(output).unwrap();
    if let Ok(mut part) = zip.by_name("custom/extra.xml") {
        let mut bytes = String::new();
        std::io::Read::read_to_string(&mut part, &mut bytes).unwrap();
        assert!(!bytes.contains("13800138000"), "hidden part retained");
    }
    assert_eq!(t.call(cmd, query)["ok"], false);
}

#[test]
fn release_only_after_residue_offer() {
    let t = Test::new();
    let path = t.cache.join("inbox/dirty.docx");
    let word = "苏州市星屿零号置业发展有限公司";
    fs::write(
        &path,
        with_parts(
            "W01.docx",
            &[(
                "custom/extra.xml",
                format!("<x secret='{word}'/>").as_bytes(),
            )],
        ),
    )
    .unwrap();
    let scan = t.inspect(file(&path), "Mask");
    let mut args = export_args(&scan["mask"]);
    let cmd = "quick_get_export_review";
    let query = json!({"quickSessionId":args["quickSessionId"],"taskId":"export","planVersion":args["planVersion"]});
    let err = t.call("quick_export_masked", args.clone());
    assert_eq!(err["error"]["code"], "ERR_RESIDUE_DETECTED");
    assert!(!err.to_string().contains(word));
    let hits = t.ok(cmd, query.clone());
    let hit = &hits["hits"][0];
    assert_eq!(hit["original"], word);
    assert_eq!(hit["location"], "custom/extra.xml");
    assert!(hit["allowKey"].is_string());
    args["confirmedPublicResidueAllow"] = json!([hit["allowKey"]]);
    t.ok("quick_export_masked", args);
    assert_eq!(t.call(cmd, query)["ok"], false);
}

fn residue_case(t: &Test, extra: &str) -> Value {
    let path = t.cache.join("inbox/dirty.docx");
    let hidden = format!("<x secret='苏州市星屿零号置业发展有限公司' second='{extra}'/>");
    fs::write(
        &path,
        with_parts("W01.docx", &[("custom/extra.xml", hidden.as_bytes())]),
    )
    .unwrap();
    let scan = t.inspect(file(&path), "Mask");
    export_args(&scan["mask"])
}

fn offered(t: &Test, args: &Value) -> Vec<String> {
    let err = t.call("quick_export_masked", args.clone());
    assert_eq!(err["error"]["code"], "ERR_RESIDUE_DETECTED");
    let progress = t.ok("task_poll_progress", json!({"taskId":args["taskId"]}));
    for reply in [err, progress] {
        assert!(!reply.to_string().contains("星屿"));
    }
    let review = t.ok("quick_get_export_review", json!({
        "quickSessionId":args["quickSessionId"],"taskId":args["taskId"],"planVersion":args["planVersion"]
    }));
    review["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["allowKey"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mobile_release_in_stages() {
    let t = Test::new();
    let mut args = residue_case(&t, "星屿置业");
    let keys = offered(&t, &args);
    assert_eq!(keys.len(), 2);
    args["confirmedPublicResidueAllow"] = json!([keys[0], "[金额1]"]);
    assert_eq!(
        t.call("quick_export_masked", args.clone())["error"]["code"],
        "ERR_INVALID_INPUT"
    );
    args["confirmedPublicResidueAllow"] = json!([]);
    assert_eq!(offered(&t, &args), keys);
    args["confirmedPublicResidueAllow"] = json!([keys[0]]);
    args["taskId"] = json!("second");
    assert_eq!(offered(&t, &args), keys[1..]);
    args["confirmedPublicResidueAllow"] = json!([keys[1]]);
    args["taskId"] = json!("third");
    let result = t.ok("quick_export_masked", args.clone());
    assert_eq!(result["publicReleased"], true);
    assert_eq!(t.call("quick_export_masked", args)["ok"], false);
}

#[test]
fn mobile_release_rejects_blocked_tag() {
    let (t, _) = Test::keyed();
    let word = "合成演练";
    t.ok("rules_quick_upsert", json!({"term":word,"action":"Block"}));
    let path = t.cache.join("inbox/blocked.docx");
    fs::write(
        &path,
        with_parts(
            "W01.docx",
            &[("custom/extra.xml", "<x secret='合成演练'/>".as_bytes())],
        ),
    )
    .unwrap();
    let scan = t.inspect(file(&path), "Mask");
    let mut args = export_args(&scan["mask"]);
    let err = t.call("quick_export_masked", args.clone());
    assert_eq!(err["error"]["code"], "ERR_RESIDUE_DETECTED");
    assert!(!err.to_string().contains(word));
    let review = t.ok("quick_get_export_review", json!({
        "quickSessionId":args["quickSessionId"],"taskId":args["taskId"],"planVersion":args["planVersion"]
    }));
    let hit = &review["hits"][0];
    assert_eq!(hit["fromBlocklist"], true);
    assert!(hit["allowKey"].is_null());
    args["confirmedPublicResidueAllow"] = json!([hit["matchedTag"]]);
    assert_eq!(
        t.call("quick_export_masked", args)["error"]["code"],
        "ERR_INVALID_INPUT"
    );
}

#[test]
fn mobile_release_expires_on_change() {
    for change in ["edit", "options", "cleanup", "rescan"] {
        let t = Test::new();
        let mut args = residue_case(&t, "星屿置业");
        let keys = offered(&t, &args);
        args["confirmedPublicResidueAllow"] = json!([keys[0]]);
        assert_eq!(offered(&t, &args), keys[1..]);
        match change {
            "edit" => {
                let plan = t.ok(
                    "mask_plan_update",
                    json!({
                        "scanSessionId":args["quickSessionId"],"planVersion":args["planVersion"],
                        "action":"toggle","original":"星屿置业","selected":true
                    }),
                );
                args["planVersion"] = plan["planVersion"].clone();
            }
            "options" => args["ratioMode"] = json!("Mask"),
            "cleanup" => {
                t.ok("mobile_cleanup_temp", json!({"scope":"All"}));
            }
            _ => args = residue_case(&t, "星屿置业"),
        }
        args["confirmedPublicResidueAllow"] = json!([keys[1]]);
        assert_eq!(t.call("quick_export_masked", args.clone())["ok"], false);
        args["confirmedPublicResidueAllow"] = json!([]);
        assert_eq!(offered(&t, &args), keys, "{change}");
    }
}

#[test]
fn mobile_release_retry_after_io_failure() {
    let t = Test::new();
    let mut args = residue_case(&t, "");
    args["confirmedPublicResidueAllow"] = json!(offered(&t, &args));
    // Break the destination after dispatch validation, at the actual write stage.
    let mut write = args.clone();
    write["outputDir"] = json!(t.cache.join("outbox/missing"));
    let err = quick::export(
        &t.bus.session.get().unwrap().app,
        serde_json::from_value(write).unwrap(),
        None,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, Code::IoFailed);
    assert_eq!(t.call("quick_export_masked", args.clone())["ok"], false);
    args["taskId"] = json!("retry");
    args["confirmedPublicResidueAllow"] = json!([]);
    let result = t.ok("quick_export_masked", args);
    assert_eq!(result["publicReleased"], true);
}

#[test]
fn region_conflict_is_never_releasable() {
    let t = Test::new();
    let scan = t.inspect(text("江苏省发展和改革委员会位于江苏省。"), "Mask");
    let mut args = export_args(&scan["mask"]);
    let edit = |word: &str, version: &Value| {
        t.ok("mask_plan_update",json!({"scanSessionId":scan["mask"]["quickSessionId"],"planVersion":version,"action":"toggle","original":word,"selected":true}))
    };
    args["planVersion"] = edit("江苏省", &args["planVersion"])["planVersion"].clone();
    let err = t.call("quick_export_masked", args.clone());
    assert!(!err.to_string().contains("江苏省"));
    let query = json!({"quickSessionId":args["quickSessionId"],"taskId":"export","planVersion":args["planVersion"]});
    let cmd = "quick_get_export_review";
    let hit = &t.ok(cmd, query.clone())["hits"][0];
    assert_eq!(hit["original"], "江苏省发展和改革委员会");
    assert!(hit["allowKey"].is_null());
    edit("江苏省发展和改革委员会", &args["planVersion"]);
    assert_eq!(t.call(cmd, query)["ok"], false);
}

#[test]
fn mobile_ole_requires_explicit_strip_and_preserves_source() {
    let t = Test::new();
    for (name, part) in [
        ("W01.docx", "word/embeddings/oleObject1.bin"),
        ("X01.xlsx", "xl/embeddings/oleObject1.bin"),
        ("synthetic.pptx", "ppt/embeddings/oleObject1.bin"),
    ] {
        let path = t.cache.join("inbox").join(name);
        let bytes = with_parts(name, &[(part, b"synthetic")]);
        fs::write(&path, &bytes).unwrap();
        let params = json!({"taskId":"scan","source":file(&path),"supportsOleReview":true});
        let scan = t.ok("quick_inspect_input", params.clone());
        let mut args = export_args(&scan["mask"]);
        assert_eq!(
            t.call("quick_export_masked", args.clone())["error"]["code"],
            "ERR_EMBEDDED_OLE_BLOCKED"
        );
        args["filePolicies"] =
            json!([{"fileId":scan["mask"]["files"][0]["fileId"],"olePolicy":"StripEmbeddedOle"}]);
        let result = t.ok("quick_export_masked", args);
        let out =
            fs::File::open(result["exportedFiles"][0]["outputPath"].as_str().unwrap()).unwrap();
        assert!(zip::ZipArchive::new(out).unwrap().by_name(part).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    let path = t.cache.join("inbox/mixed.docx");
    let params = json!({"taskId":"scan","source":file(&path),"supportsOleReview":true});
    let part = ("word/embeddings/oleObject1.bin", b"synthetic".as_slice());
    fs::write(
        &path,
        with_parts(
            "W01.docx",
            &[
                part,
                (
                    "word/embeddings/book.xlsx",
                    include_bytes!("../../../../fixtures/ooxml/synthetic.xlsx"),
                ),
            ],
        ),
    )
    .unwrap();
    assert_eq!(
        t.call("quick_inspect_input", params)["error"]["code"],
        "ERR_EMBEDDED_OLE_BLOCKED"
    );
}

#[test]
fn select_all_default_kept_then_export_and_restore() {
    let t = Test::new();
    let original =
        "江苏省发展和改革委员会位于江苏省。星河能源有限公司（以下简称“星河”）通知星河办理。";
    let scan = t.inspect(text(original), "Mask");
    let low = scan["mask"]["lowConfidenceCandidates"].as_array().unwrap();
    assert!(low.iter().any(|c| c["original"] == "星河"));
    let result = select_all_and_export(&t, &scan["mask"]);
    let masked = result["maskedText"].as_str().unwrap();
    assert!(
        !masked.contains("江苏") && !masked.contains("星河"),
        "{masked}"
    );
    assert_eq!(t.save(text(masked))["restoredText"], original);
}

#[test]
fn select_all_overlapping_model_and_public_then_export() {
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Hit, Prediction, ReviewHint, Suggestion},
    };

    // 固定预测位置，保留正式轻量模型的冲突过滤、候选生成及总线选择流程。
    struct Names;
    impl EntityModel for Names {
        fn suggest(&self, text: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            Ok(text
                .match_indices("郜岚")
                .map(|(start, name)| Suggestion {
                    range: start..start + name.len(),
                    kind: Kind::Person,
                })
                .collect())
        }
        fn review(
            &self,
            input: &str,
            anchors: &[Hit],
            predictions: Vec<Prediction>,
        ) -> veildraft_core::Result<Vec<ReviewHint>> {
            veildraft_ner::Variant::Lite.review(input, anchors, predictions)
        }
    }
    let t = Test::new();
    let app = &t.bus.session.get().unwrap().app;
    *lock(&app.ner_status) =
        settings::Ner::Ready(settings::RecognitionMode::LocalLite, Arc::new(Names));
    // 发文号前的第二处机构名在初扫时被排除。全选后词典匹配两处，
    // 第二处会与没有原锚点的「郜岚」提示重叠。
    let original = "郜岚市财政局位于江苏省。郜岚市财政局公告〔2026〕。";
    let scan = t.inspect(text(original), "Mask");
    let mask = &scan["mask"];
    let terms = mask["candidates"].as_array().unwrap();
    let low = mask["lowConfidenceCandidates"].as_array().unwrap();
    assert!(terms.iter().any(|c| c["original"] == "郜岚市财政局"
        && c["isPublicInstitution"] == true
        && c["occurrenceCount"] == 1));
    assert!(
        terms
            .iter()
            .any(|c| c["original"] == "江苏省" && c["isRegion"] == true)
    );
    assert!(low.iter().any(|c| c["source"] == "ModelFusion"
        && c["original"] == "郜岚"
        && c["occurrenceCount"] == 2));
    let result = select_all_and_export(&t, mask);
    let masked = result["maskedText"].as_str().unwrap();
    assert!(
        !masked.contains("郜岚") && !masked.contains("市财政局") && !masked.contains("江苏"),
        "{masked}"
    );
    assert_eq!(t.save(text(masked))["restoredText"], original);
}

fn select_all_and_export(t: &Test, mask: &Value) -> Value {
    let mut args = export_args(mask);
    let low = mask["lowConfidenceCandidates"].as_array().unwrap();
    for c in mask["candidates"].as_array().unwrap().iter().chain(low) {
        let plan = t.ok(
            "mask_plan_update",
            json!({
                "scanSessionId":args["quickSessionId"], "planVersion":args["planVersion"],
                "action":"toggle", "original":c["original"], "selected":true
            }),
        );
        args["planVersion"] = plan["planVersion"].clone();
    }
    t.ok("quick_export_masked", args)
}

#[test]
fn preview_is_read_only_scoped_and_paged() {
    let t = Test::new();
    let read = |path: &Path, offset: usize| {
        t.call(
            "mobile_preview_output",
            json!({"path":path,"offset":offset}),
        )
    };
    let text = "文".repeat(5460) + "[公司A]，末尾";
    for ext in ["txt", "md", "csv"] {
        let path = t.cache.join("outbox").join(format!("file.{ext}"));
        fs::write(&path, &text).unwrap();
        let r = read(&path, 0);
        let next = r["data"]["next"].as_u64().unwrap() as usize;
        assert_eq!(next, 16380);
        let last = read(&path, next);
        assert_eq!(last["data"]["text"], "[公司A]，末尾");
        assert!(last["data"]["next"].is_null());
        assert_eq!(read(&path, 1)["ok"], false);
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
    for name in ["W01.docx", "X01.xlsx", "synthetic.pptx"] {
        let path = t.cache.join("outbox").join(name);
        let bytes = with_parts(name, &[]);
        fs::write(&path, &bytes).unwrap();
        let r = read(&path, 0);
        assert!(!r["data"]["text"].as_str().unwrap().is_empty());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    for name in [
        "inbox/secret.txt",
        "outbox/key.vdkey",
        "outbox/../secret.txt",
    ] {
        let path = t.cache.join(name);
        fs::write(&path, b"private").unwrap();
        assert_eq!(read(&path, 0)["ok"], false);
    }
}

#[test]
fn region_context_and_export_cover_prefixes_but_skip_full_entities() {
    let t = Test::new();
    let original =
        "江苏、浙江、安徽。江苏霁岚云帆、浙江星屿云帆、安徽云岚星帆。江苏霁岚股份有限公司。";
    let scan = t.inspect(text(original), "Mask");
    let mut args = export_args(&scan["mask"]);
    for word in ["江苏", "浙江", "安徽"] {
        let plan=t.ok("mask_plan_update",json!({"scanSessionId":args["quickSessionId"],"planVersion":args["planVersion"],"action":"toggle","original":word,"selected":true}));
        args["planVersion"] = plan["planVersion"].clone();
    }
    let samples = t.ok(
        "quick_get_context_samples",
        json!({"quickSessionId":args["quickSessionId"],"original":"江苏"}),
    );
    assert_eq!(samples["totalOccurrences"], 2);
    assert!(
        samples["samples"][1]["afterSnippet"]
            .as_str()
            .unwrap()
            .contains("[地区A]霁岚云帆")
    );
    let out = t.ok("quick_export_masked", args);
    let masked = out["maskedText"].as_str().unwrap();
    assert_eq!(
        masked,
        "[地区A]、[地区B]、[地区C]。[地区A]霁岚云帆、[地区B]星屿云帆、[地区C]云岚星帆。[公司A]。"
    );
    assert_eq!(t.save(text(masked))["restoredText"], original);
}

#[test]
fn select_all_skips_model_hint_only_inside_allowed_name() {
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Suggestion},
    };
    const SHORT: &str = "星屿集团";
    const ALLOWED: &str = "云帆星屿集团";
    struct Names;
    impl EntityModel for Names {
        fn suggest(&self, input: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            Ok(input
                .match_indices(SHORT)
                .map(|(start, _)| Suggestion {
                    range: start..start + SHORT.len(),
                    kind: Kind::Organization,
                })
                .collect())
        }
    }

    let t = Test::new();
    t.ok(
        "rules_quick_upsert",
        json!({"term": ALLOWED, "action": "Allow"}),
    );
    let app = &t.bus.session.get().unwrap().app;
    *lock(&app.ner_status) =
        settings::Ner::Ready(settings::RecognitionMode::LocalLite, Arc::new(Names));
    let original = "云帆星屿集团与霁岚智造有限公司签约。";
    let scan = t.inspect(text(original), "Mask");
    let mask = &scan["mask"];
    let low = mask["lowConfidenceCandidates"].as_array().unwrap();
    assert!(
        low.iter()
            .all(|c| c["original"] != SHORT && c["occurrenceCount"] != 0),
        "{low:?}"
    );
    // 未列出的短词仍可像普通补词一样查询原文，不受隐藏的模型提示影响。
    let context = t.ok(
        "quick_get_context_samples",
        json!({"quickSessionId": mask["quickSessionId"], "original": SHORT}),
    );
    assert_eq!(context["totalOccurrences"], 1);
    // 不能通过旧请求勾选已过滤的词，失败也不得改变计划版本。
    let toggle = t.call(
        "mask_plan_update",
        json!({
            "scanSessionId": mask["quickSessionId"], "planVersion": mask["planVersion"],
            "action": "toggle", "original": SHORT, "selected": true
        }),
    );
    assert_eq!(toggle["error"]["code"], "ERR_INVALID_INPUT");
    let result = select_all_and_export(&t, mask);
    let masked = result["maskedText"].as_str().unwrap();
    assert!(masked.contains(ALLOWED) && !masked.contains("霁岚智造"));
    assert_eq!(t.save(text(masked))["restoredText"], original);

    // 同词另有独立出现时，只统计放行长名之外的命中。
    let scan = t.inspect(text("云帆星屿集团、星屿集团。"), "Mask");
    let low = scan["mask"]["lowConfidenceCandidates"].as_array().unwrap();
    assert!(low.iter().any(|c| c["source"] == "ModelFusion"
        && c["original"] == SHORT
        && c["occurrenceCount"] == 1));
}

#[test]
fn model_hint_counts_context_highlights_and_export_cover_later_mentions() {
    use veildraft_core::ner::{EntityModel, Prediction, Suggestion};
    struct FirstOnly;
    impl EntityModel for FirstOnly {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            unreachable!()
        }
        fn predict(
            &self,
            s: &str,
            _: &dyn Fn() -> bool,
        ) -> veildraft_core::Result<Vec<Prediction>> {
            if !s.starts_with("首段") {
                return Ok(vec![]);
            }
            Ok([("24星屿01", "security_name"), ("星屿集团", "org")]
                .into_iter()
                .map(|(word, label)| {
                    let i = s.find(word).unwrap();
                    Prediction {
                        range: i..i + word.len(),
                        label,
                        score: 0.9,
                    }
                })
                .collect())
        }
    }
    let t = Test::new();
    let app = &t.bus.session.get().unwrap().app;
    *lock(&app.ner_status) =
        settings::Ner::Ready(settings::RecognitionMode::LocalLite, Arc::new(FirstOnly));
    let original = "首段：24星屿01、星屿集团。\n（2）24星屿01，由星屿集团提供担保。";
    let scan = t.inspect(text(original), "Mask");
    let mask = &scan["mask"];
    let mut args = export_args(mask);
    let id = args["quickSessionId"].clone();
    for word in ["24星屿01", "星屿集团"] {
        let low = mask["lowConfidenceCandidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["original"] == word)
            .unwrap();
        assert_eq!(low["source"], "ModelFusion");
        assert_eq!(low["defaultSelected"], false);
        assert_eq!(low["occurrenceCount"], 2);
        let plan = t.ok(
            "mask_plan_update",
            json!({
                "scanSessionId": id, "planVersion": args["planVersion"],
                "action": "toggle", "original": word, "selected": true
            }),
        );
        let term = plan["entities"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|entity| entity["terms"].as_array().unwrap())
            .find(|term| term["original"] == word)
            .unwrap();
        assert_eq!(term["occurrenceCount"], 2);
        assert_eq!(term["selected"], true);
        args["planVersion"] = plan["planVersion"].clone();
        let samples = t.ok(
            "quick_get_context_samples",
            json!({"quickSessionId":id,"original":word}),
        );
        assert_eq!(samples["totalOccurrences"], 2);
        assert!(
            samples["samples"][1]["beforeSnippet"]
                .as_str()
                .unwrap()
                .contains("担保")
        );
    }
    let page = crate::doc::quick::quick_view(
        app,
        serde_json::from_value(json!({"quickSessionId":id})).unwrap(),
    )
    .unwrap();
    assert_eq!(page["blocks"].as_array().unwrap().len(), 2);
    for line in page["blocks"].as_array().unwrap() {
        let highlights = line["highlights"].as_array().unwrap();
        assert_eq!(highlights.len(), 2);
        assert!(highlights.iter().all(|h| h["state"] == "WillMask"));
    }
    let out = t.ok("quick_export_masked", args);
    let masked = out["maskedText"].as_str().unwrap();
    assert!(!masked.contains("星屿"));
    assert_eq!(t.save(text(masked))["restoredText"], original);
}

#[test]
fn selected_short_region_context_tracks_export_with_long_form_retained() {
    let t = Test::new();
    let original = "江苏、江苏省。江苏省内。江苏省人民医院。";
    let scan = t.inspect(text(original), "Mask");
    let mut args = export_args(&scan["mask"]);
    for (word, selected) in [("江苏省", false), ("江苏", true)] {
        let plan = t.ok(
            "mask_plan_update",
            json!({
                "scanSessionId":args["quickSessionId"], "planVersion":args["planVersion"],
                "action":"toggle", "original":word, "selected":selected,
            }),
        );
        args["planVersion"] = plan["planVersion"].clone();
    }
    let samples = t.ok(
        "quick_get_context_samples",
        json!({
            "quickSessionId": args["quickSessionId"], "original":"江苏"
        }),
    );
    let out = t.ok("quick_export_masked", args);
    let masked = out["maskedText"].as_str().unwrap();
    assert_eq!(masked, "[地区A]、[地区A]省。[地区A]省内。江苏省人民医院。");
    assert_eq!(
        samples["totalOccurrences"],
        masked.matches("[地区A]").count()
    );
    assert_eq!(t.save(text(masked))["restoredText"], original);
}
