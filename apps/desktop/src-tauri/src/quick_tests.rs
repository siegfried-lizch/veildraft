use crate::{
    doc::quick::*,
    error::Code,
    project, settings,
    state::{AppState, Boot, StorageMode, lock},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn test_state() -> (tempfile::TempDir, AppState) {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let data = root.path().join("org.veildraft.desktop");
    fs::create_dir(&data).unwrap();
    let s = AppState::new(Boot {
        self_check: true,
        mode: StorageMode::Standard,
        data: Ok(data),
    });
    (root, s)
}
fn req<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn inspect_source(s: &AppState, source: Value) -> Value {
    inspect(s, req(json!({"source":source,"taskId":"scan"})), None).unwrap()
}
fn text(t: &str) -> Value {
    json!({"kind":"Text","text":t})
}
fn files(paths: Value) -> Value {
    json!({"kind":"Files","paths":paths})
}
fn export_req(v: &Value) -> Value {
    json!({"quickSessionId":v["mask"]["quickSessionId"],"taskId":"export","filePolicies":[],"amountMode":"Mask","excludedOriginals":[],"includedPublicOriginals":[]})
}
#[test]
fn memory_selection_key_and_conversion() {
    let (root, s) = test_state();
    let data = s.data_dir().unwrap();
    let boot = json!(project::app_get_bootstrap(&s, None));
    assert_eq!(boot["quickSettings"]["retention"], "Days7");
    assert_eq!(boot["appIdentifier"], "org.veildraft.desktop");
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let rules = settings::upsert(&s, req(json!({"action":"Block","term":"合成密词"}))).unwrap();
    assert_eq!(rules["persisted"], false);
    let source = "😀王总和李律师向中国证监会提交合成密词。";
    let scan = inspect_source(&s, text(source));
    assert_eq!(scan["detectedFlow"], "Mask");
    let samples = context(
        &s,
        req(json!({"quickSessionId":scan["mask"]["quickSessionId"],"original":"王总"})),
    )
    .unwrap();
    assert_eq!(samples["samples"][0]["highlightStart"], 2);
    let mut r = export_req(&scan);
    r["amountMode"] = json!("Scale");
    assert_eq!(
        export(&s, req(r.clone()), None, None).unwrap_err().code,
        Code::InvalidInput
    );
    r["amountMode"] = json!("Mask");
    r["excludedOriginals"] = json!(["王总"]);
    r["includedPublicOriginals"] = json!(["中国证监会"]);
    let masked = export(&s, req(r), None, None).unwrap();
    let msg = masked["maskedText"].as_str().unwrap();
    assert!(
        msg.contains("王总")
            && !msg.contains("李律师")
            && !msg.contains("中国证监会")
            && !msg.contains("合成密词"),
        "{msg}"
    );
    assert!(
        !data.join("quick").exists()
            && !data.join("global-rules.age").exists()
            && !data.join("host-id.json").exists()
    );
    assert_eq!(close(&s).unwrap_err().code, Code::QuickMemory);
    let id = &masked["batch"]["batchId"];
    let preview = inspect_source(&s, text(msg));
    assert_eq!(preview["restore"]["restorePreview"]["restoredText"], source);
    assert_eq!(
        match_batches(
            &s,
            req(json!({"source":text(msg),"includeMemoryOnly":false}))
        )
        .unwrap()["resolution"],
        "NoMatch"
    );
    let key = export_key(
        &s,
        req(json!({"batchId":id,"outputDir":root.path(),"password":"合成口令"})),
    )
    .unwrap();
    let path = &key["outputPath"];
    assert!(
        fs::read(path.as_str().unwrap())
            .unwrap()
            .starts_with(b"age-encryption.org/v1")
    );
    close(&s).unwrap();
    assert_eq!(list(&s).unwrap()["memoryBatchCount"], 0);
    let err = import_key(&s, req(json!({"path":path,"password":"错误口令"}))).unwrap_err();
    assert!(!json!(err).to_string().contains("错误口令"));
    let restored = import_key(&s, req(json!({"path":path,"password":"合成口令"}))).unwrap();
    assert_eq!(restored["batch"]["memoryOnly"], true);
    let result=convert(&s,req(json!({"batchId":id,"dirName":"合成项目","name":"合成项目","password":"新口令","rememberMode":"Disabled","applyGlobalRules":false}))).unwrap();
    assert_eq!(result["quickBatchDeleted"], true);
    assert!(
        result["recoveryCode"]
            .as_str()
            .unwrap()
            .starts_with("AGE-SECRET-KEY-")
    );
    assert_eq!(list(&s).unwrap()["memoryBatchCount"], 0);
    let mut session = lock(&s.session);
    let p = session.as_mut().unwrap().vault.project_mut();
    assert_eq!(p.restore(msg.as_bytes()).unwrap(), source.as_bytes());
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn disk_flow_readonly_and_file_restore() {
    let (root, s) = test_state();
    let input = root.path().join("样例.txt");
    fs::write(&input, "王总和李律师核对款项12345元。").unwrap();
    let pdf = root.path().join("合成.PDF");
    let redirected = inspect_source(&s, files(json!([pdf])));
    assert_eq!(redirected["detectedFlow"], "UnsupportedOnly");
    assert_eq!(
        redirected["mask"]["pdfRedirects"][0]["error"]["code"],
        "ERR_QUICK_PDF_REQUIRES_PROJECT"
    );
    let scan = inspect_source(&s, files(json!([pdf, input, input])));
    assert_eq!(
        scan["mask"]["skippedDuplicates"].as_array().unwrap().len(),
        1
    );
    let result = export(&s, req(export_req(&scan)), None, None).unwrap();
    let path = Path::new(result["exportedFiles"][0]["outputPath"].as_str().unwrap());
    assert!(path.exists() && allowed(&s, path));
    let id = result["batch"]["batchId"].as_str().unwrap();
    assert_eq!(
        inspect_source(&s, files(json!([input, path])))["detectedFlow"],
        "Mixed"
    );
    let source = files(json!([path]));
    let flow = inspect_source(&s, source.clone());
    assert_eq!(flow["restore"]["resolution"], "UniqueHighConfidence");
    let view = preview(
        &s,
        req(json!({"batchId":id,"source":source,"taskId":"preview"})),
        None,
    )
    .unwrap();
    let result = save(
        &s,
        req(json!({"quickRestoreSessionId":view["quickRestoreSessionId"]})),
    )
    .unwrap();
    assert_eq!(
        fs::read(result["outputPath"].as_str().unwrap()).unwrap(),
        fs::read(input).unwrap()
    );
    let key = export_key(
        &s,
        req(json!({"batchId":id,"outputDir":root.path(),"password":"应急合成"})),
    )
    .unwrap();
    let host = s.data_dir().unwrap().join("host-id.json");
    let original = fs::read(&host).unwrap();
    fs::write(&host, br#"{"hostId":"00000000000000000000000000000000"}"#).unwrap();
    let list = list(&s).unwrap();
    assert_eq!(list["batches"][0]["decryptableOnThisHost"], false);
    assert!(!list.to_string().contains("样例"));
    assert_eq!(delete(&s, id).unwrap_err().code, Code::QuickForeign);
    let imported = import_key(
        &s,
        req(json!({"path":key["outputPath"],"password":"应急合成"})),
    )
    .unwrap();
    assert_ne!(imported["batch"]["batchId"], id);
    assert_eq!(imported["batch"]["exportedPaths"], json!([]));
    assert_eq!(
        inspect_source(&s, source)["restore"]["resolution"],
        "UniqueHighConfidence"
    );
    fs::write(host, original).unwrap();
    assert_eq!(
        clear(&s, req(json!({"scope":"DiskOnly"}))).unwrap()["deletedCount"],
        1
    );
    assert!(!allowed(&s, path));
    assert_eq!(delete(&s, id).unwrap_err().code, Code::QuickMissing);
}
#[test]
fn startup_uses_only_veildraft_data() {
    let (root, s) = test_state();
    let initial = settings::bootstrap(&s);
    let old = root.path().join("org.example.other");
    let project = old.join("projects/合成/project.age");
    fs::create_dir_all(project.parent().unwrap()).unwrap();
    fs::write(&project, b"synthetic").unwrap();
    fs::write(old.join("global-rules.json"), b"{}").unwrap();

    assert_eq!(settings::bootstrap(&s), initial);
    assert_eq!(initial["appIdentifier"], "org.veildraft.desktop");
    assert!(
        initial.get("legacyDataDir").is_none(),
        "首屏只使用素稿目录，请移除跨目录探测和提示"
    );
    let data = s.data_dir().unwrap();
    assert!(!data.join("projects/合成").exists());
    assert!(!data.join("global-rules.age").exists());
    assert_eq!(fs::read(project).unwrap(), b"synthetic");
    assert_eq!(fs::read(old.join("global-rules.json")).unwrap(), b"{}");
}

#[test]
fn office_defaults_and_no_hidden_markers() {
    let (root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    for ext in ["docx", "xlsx"] {
        let path = root.path().join(format!("样例.{ext}"));
        fs::copy(format!("../../../fixtures/ooxml/synthetic.{ext}"), &path).unwrap();
        let scan = inspect_source(&s, files(json!([path])));
        assert_eq!(scan["mask"]["files"][0]["recommendedAmountMode"], "Mask");
        let mut r = export_req(&scan);
        r["extraManualTerms"] = json!([{"kind":"Company","original":"虚构Q7样本"}]);
        let out = export(&s, req(r), None, None).unwrap();
        let file = &out["exportedFiles"][0]["outputPath"];
        let bytes = fs::read(file.as_str().unwrap()).unwrap();
        // 两份合成原件均自带一项名为「标记」的属性。检查解压后的内容，不能只检查 ZIP 目录。
        use std::io::{Cursor, Read};
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        for index in 0..zip.len() {
            let mut part = zip.by_index(index).unwrap();
            let mut bytes = vec![];
            part.read_to_end(&mut bytes).unwrap();
            let content = String::from_utf8_lossy(&bytes);
            assert!(
                !content.contains("虚构Q7样本")
                    && !content.contains(out["batch"]["batchId"].as_str().unwrap())
            );
            if part.name().unwrap() == "docProps/custom.xml" {
                assert!(!content.contains("<property "));
                assert!(!content.contains(out["batch"]["shortCode"].as_str().unwrap()));
            }
        }
        let flow = inspect_source(&s, files(json!([file])));
        assert_eq!(flow["restore"]["resolution"], "UniqueHighConfidence");
    }
}

#[test]
fn unreadable_settings_never_turn_memory_into_disk() {
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let scan = inspect_source(&s, text("王总和李律师。"));
    let data = s.data_dir().unwrap();
    fs::write(data.join("ui-state.json"), b"{").unwrap();
    assert!(
        export(&s, req(export_req(&scan)), None, None).is_err(),
        "读取偏好失败必须阻断落盘，不能回到默认磁盘模式"
    );
    assert!(!data.join("quick").exists());
}

#[test]
fn low_confidence_and_memory_overlay() {
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let source = "星屿零号示例公司（以下简称“星屿”）与星屿。";
    let scan = inspect_source(&s, text(source));
    assert!(
        !scan["mask"]["lowConfidenceCandidates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let result = export(&s, req(export_req(&scan)), None, None).unwrap();
    assert!(result["maskedText"].as_str().unwrap().contains("星屿"));
    let scan = inspect_source(&s, text(source));
    let mut r = export_req(&scan);
    r["includedLowConfidenceOriginals"] = json!(["星屿"]);
    let result = export(&s, req(r), None, None).unwrap();
    assert!(!result["maskedText"].as_str().unwrap().contains("星屿"));
}

#[test]
fn quick_registry_and_settings() {
    let source = include_str!("main.rs");
    let registered = source
        .split("generate_handler![")
        .nth(1)
        .unwrap()
        .split(']')
        .next()
        .unwrap();
    let names: std::collections::BTreeSet<_> = registered
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    assert_eq!(
        names.len(),
        53,
        "请保留 34 条基础命令、18 条增量命令和 1 条关闭拦截通道"
    );
    assert!(!names.contains("app_migrate_legacy_data"));
    assert!(names.contains("app_watch_close_blocked"));
    assert!(names.contains("doc_get_context_samples"));
    let (_root, s) = test_state();
    let bounds = json!({"x":-100,"y":20,"width":1024,"height":720,"maximized":false});
    settings::update(
        &s,
        req(json!({"windowBounds":bounds,"retention":"Days30","memoryOnlyMode":true})),
    )
    .unwrap();
    assert_eq!(
        settings::get(&s).unwrap()["settings"]["retention"],
        "Days30"
    );
    assert_eq!(settings::bootstrap(&s)["windowBounds"], bounds);
    assert_eq!(settings::status(&s)["state"], "RuleOnlyDegraded");
    let action =
        |action: &str| settings::upsert(&s, req(json!({"action":action,"term":"合成词"}))).unwrap();
    assert_eq!(action("Allow")["rules"]["allow"], json!(["合成词"]));
    assert_eq!(action("Block")["rules"]["allow"], json!([]));
    assert_eq!(action("Remove")["rules"]["block"], json!([]));
    let path = s.data_dir().unwrap().join("ui-state.json");
    assert!(!fs::read_to_string(path).unwrap().contains("合成词"));
}

#[test]
fn local_people_require_explicit_confirmation() {
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Suggestion},
    };
    struct Names;
    impl EntityModel for Names {
        fn suggest(&self, t: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            if t.contains("异常") {
                return Err(veildraft_core::Error::Invalid);
            }
            Ok(["幻星舟", "王总", "幻岛"]
                .into_iter()
                .filter_map(|w| {
                    t.find(w).map(|a| Suggestion {
                        range: a..a + w.len(),
                        kind: if w == "幻岛" {
                            Kind::Organization
                        } else {
                            Kind::Person
                        },
                    })
                })
                .collect())
        }
    }
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    *lock(&s.ner_status) = settings::Ner::Loading(
        settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(std::time::Instant::now()),
    );
    assert_eq!(settings::status(&s)["state"], "Loading");
    *lock(&s.ner_status) = settings::Ner::Loading(
        settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(std::time::Instant::now() - std::time::Duration::from_secs(9)),
    );
    assert_eq!(settings::status(&s)["state"], "RuleOnlyDegraded");
    *lock(&s.ner_status) = settings::Ner::Ready(
        crate::settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(Names),
    );
    let src = "😀幻星舟去幻岛，王总说已到。";
    for confirm in [false, true] {
        let scan = inspect_source(&s, text(src));
        assert_eq!(scan["nerEngine"]["state"], "Ready");
        let low = scan["mask"]["lowConfidenceCandidates"].as_array().unwrap();
        assert_eq!(low.len(), 2);
        assert!(low.iter().any(|x| x["original"] == "幻岛"
            && x["reviewBadge"] == "SuspectedOrg"
            && x["defaultSelected"] == false));
        let low = low
            .iter()
            .filter(|x| x["original"] == "幻星舟")
            .collect::<Vec<_>>();
        assert_eq!(low.len(), 1);
        assert_eq!(low[0]["occurrenceCount"], 1);
        assert_eq!(low[0]["defaultSelected"], false);
        let mut r = export_req(&scan);
        if confirm {
            r["includedLowConfidenceOriginals"] = json!(["幻星舟"]);
        }
        let result = export(&s, req(r), None, None).unwrap();
        let masked = result["maskedText"].as_str().unwrap();
        assert_eq!(masked.contains("幻星舟"), !confirm);
        assert!(!masked.contains("王总") && masked.contains("幻岛"));
    }
    // 只预测第一次。勾选后上下文、全文高亮与实际导出都覆盖两次。
    let scan = inspect_source(&s, text("😀幻星舟去幻岛，王总说幻星舟已到。"));
    let id = &scan["mask"]["quickSessionId"];
    let ctx = context(&s, req(json!({"quickSessionId":id,"original":"幻星舟"}))).unwrap();
    assert_eq!(ctx["totalOccurrences"], 2);
    let page = quick_view(
        &s,
        req(json!({"quickSessionId":id,"overlay":{"includedLowConfidenceOriginals":["幻星舟"]}})),
    )
    .unwrap();
    assert_eq!(
        page["blocks"][0]["highlights"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|h| h["original"] == "幻星舟")
            .count(),
        2
    );
    let mut r = export_req(&scan);
    r["includedLowConfidenceOriginals"] = json!(["幻星舟"]);
    let out = export(&s, req(r), None, None).unwrap();
    let masked = out["maskedText"].as_str().unwrap();
    assert!(!masked.contains("幻星舟"));
    assert_eq!(masked.matches("[人员").count(), 3);
    assert_eq!(
        preview_for_batch(&s, out["batch"]["batchId"].as_str().unwrap(), masked)["restoredText"],
        "😀幻星舟去幻岛，王总说幻星舟已到。"
    );
    let failed = inspect_source(&s, text("异常：王总"));
    assert_eq!(failed["nerEngine"]["state"], "RuleOnlyDegraded");
    settings::update(&s, req(json!({"personHints":false}))).unwrap();
    assert!(!s.checked_prefs().unwrap().quick_settings.person_hints);
    assert_eq!(
        inspect_source(&s, text(src))["mask"]["lowConfidenceCandidates"],
        json!([])
    );
}

#[test]
fn manual_term_context_and_corrected_export() {
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let scan = inspect_source(&s, text("甲方星屿零号示例公司与星屿零号签订协议。"));
    let lookup =
        |original: &str, limit: usize| {
            context(&s, req(json!({
        "quickSessionId":scan["mask"]["quickSessionId"], "original":original, "limit":limit
    }))).unwrap()
        };
    let word = "星屿零号";
    assert_eq!(lookup("星屿零浩", 50)["totalOccurrences"], 0);
    let count = lookup(word, 0);
    assert_eq!(count["totalOccurrences"], 2);
    assert_eq!(count["samples"], json!([]));
    let sample = &lookup(word, 1)["samples"][0];
    assert!(
        sample["afterSnippet"]
            .as_str()
            .unwrap()
            .contains("自动分配代号示例公司")
    );
    let mut r = export_req(&scan);
    r["excludedOriginals"] = json!(["星屿零号示例公司"]);
    r["extraManualTerms"] = json!([{"kind":"Company","original":word}]);
    let out = export(&s, req(r), None, None).unwrap();
    let masked = out["maskedText"].as_str().unwrap();
    assert!(
        masked.contains("]示例公司") && !masked.contains(word),
        "{masked}"
    );
}

#[test]
fn region_preference_only_sets_initial_selection() {
    let (_dir, s) = test_state();
    let source = "位于江苏省，江苏省，浙江省。";
    assert_eq!(
        settings::get(&s).unwrap()["settings"]["maskRegionsByDefault"],
        false
    );
    for enabled in [false, true] {
        settings::update(
            &s,
            req(json!({"memoryOnlyMode":true,"maskRegionsByDefault":enabled})),
        )
        .unwrap();
        assert_eq!(
            settings::get(&s).unwrap()["settings"]["maskRegionsByDefault"],
            enabled
        );
        let scan = inspect_source(&s, text(source));
        let mask = &scan["mask"];
        assert_eq!(mask["summary"]["regionCount"], 2);
        for c in mask["candidates"].as_array().unwrap() {
            assert_eq!(c["suggestedKind"], "Region");
            assert_eq!(c["isRegion"], true);
            assert_eq!(c["defaultSelected"], enabled);
            assert_eq!(c["isPublicInstitution"], false);
            assert!(c["previewTag"].as_str().unwrap().starts_with("[地区"));
        }
        let out = export(&s, req(export_req(&scan)), None, None).unwrap();
        assert_eq!(out["maskedText"], source, "旧请求缺省保留");
    }
    let scan = inspect_source(&s, text(source));
    let mut args = export_req(&scan);
    args["includedRegionOriginals"] = json!(["江苏省"]);
    let out = export(&s, req(args), None, None).unwrap();
    assert_eq!(out["maskedText"], "位于[地区A]，[地区A]，浙江省。");
    assert_eq!(
        inspect_source(&s, text(out["maskedText"].as_str().unwrap()))["restore"]["restorePreview"]
            ["restoredText"],
        source
    );
}

#[test]
fn quick_plan_stale_and_mandatory_guards_keep_session_usable() {
    let (_dir, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    settings::upsert(&s, req(json!({"action":"Block","term":"合成ABC"}))).unwrap();
    let scan = inspect_source(
        &s,
        text("合成ＡＢＣ。位于江苏省。星屿合成有限公司（以下简称“屿合”），屿合签收。"),
    );
    let id = &scan["mask"]["quickSessionId"];
    let change = |mut v: Value| {
        v["scanSessionId"] = id.clone();
        crate::doc::mask_plan_update(&s, req(v))
    };
    let bad =
        change(json!({"planVersion":1,"action":"toggle","original":"合成ＡＢＣ","selected":false}))
            .unwrap_err();
    assert_eq!(bad.code, Code::Mandatory);
    change(json!({"planVersion":1,"action":"toggle_regions","selected":true})).unwrap();
    let v = change(json!({"planVersion":2,"action":"toggle","original":"屿合","selected":true}))
        .unwrap();
    let mut r = export_req(&scan);
    r["planVersion"] = json!(1);
    assert_eq!(
        export(&s, req(r.clone()), None, None).unwrap_err().code,
        Code::PlanStale
    );
    r["planVersion"] = v["planVersion"].clone();
    let out = export(&s, req(r), None, None).unwrap();
    let result = out["maskedText"].as_str().unwrap();
    assert!(
        result.contains("[地区A]")
            && result.contains("[公司A简称]")
            && !result.contains("合成ＡＢＣ"),
        "{result}"
    );
}

#[test]
fn review_candidate_can_mask_or_keep_on_retry() {
    use std::io::{Cursor, Write};
    let (dir, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let path = dir.path().join("合成复查.docx");
    let original = "北湾晴霁合成有限公司";
    let mut zip = zip::ZipWriter::new_append(Cursor::new(
        include_bytes!("../../../../fixtures/office-corpus/W01.docx").to_vec(),
    ))
    .unwrap();
    zip.start_file("custom/note.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    write!(&mut zip, "<note>客户：{original}。</note>").unwrap();
    fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    for keep in [false, true] {
        let scan = inspect_source(&s, files(json!([path])));
        let mut args = export_req(&scan);
        let err = export(&s, req(args.clone()), None, None).unwrap_err();
        assert_eq!(err.code, Code::Candidates);
        let detail = err.detail.unwrap();
        let terms = &detail["plan"]["entities"];
        let term = terms
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|e| e["terms"].as_array().unwrap())
            .find(|t| t["original"] == original)
            .unwrap();
        assert_eq!(term["selected"], true);
        assert_eq!(term["samples"][0]["fileName"], "合成复查.docx");
        assert!(
            term["samples"][0]["snippet"]
                .as_str()
                .unwrap()
                .contains("客户")
        );
        args["planVersion"] = detail["planVersion"].clone();
        if keep {
            let updated=crate::doc::mask_plan_update(&s,req(json!({"scanSessionId":args["quickSessionId"],"planVersion":args["planVersion"],"action":"toggle","original":original,"selected":false}))).unwrap();
            args["planVersion"] = updated["planVersion"].clone();
        }
        let out = export(&s, req(args), None, None).unwrap();
        let file = out["exportedFiles"][0]["outputPath"].as_str().unwrap();
        let mut z = zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap();
        let text = std::io::read_to_string(z.by_name("custom/note.xml").unwrap()).unwrap();
        assert_eq!(text.contains(original), keep);
    }
}

#[test]
fn changed_global_blocklist_requires_rescan() {
    let (_dir, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let original = "合成词丁";
    let scan = inspect_source(&s, text(original));
    settings::upsert(&s, req(json!({"action":"Block","term":original}))).unwrap();
    let err = export(&s, req(export_req(&scan)), None, None).unwrap_err();
    assert_eq!(err.code, Code::PlanStale);
    assert_eq!(err.detail.unwrap()["rescanRequired"], true);
    let scan = inspect_source(&s, text(original));
    let term = &scan["mask"]["plan"]["entities"][0]["terms"][0];
    assert_eq!(term["mandatory"], true);
    let out = export(&s, req(export_req(&scan)), None, None).unwrap();
    assert!(!out["maskedText"].as_str().unwrap().contains(original));
}

#[test]
fn registered_hidden_hits_require_offered_keys_and_accumulate() {
    use std::io::{Cursor, Write};
    let (dir, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let names = ["合成晴屿科技有限公司", "合成远峰贸易有限公司"];
    let mut paths = vec![];
    for name in names {
        let path = dir.path().join(format!("{name}.docx"));
        let mut zip = zip::ZipWriter::new_append(Cursor::new(
            include_bytes!("../../../../fixtures/office-corpus/W01.docx").to_vec(),
        ))
        .unwrap();
        zip.start_file("custom/note.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        write!(&mut zip, "<note memo='{name}'/>").unwrap();
        zip.start_file(
            "word/header123.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        write!(&mut zip, "<w:hdr xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'><w:p><w:r><w:t>{name}</w:t></w:r></w:p></w:hdr>").unwrap();
        fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
        paths.push(path)
    }
    let scan = inspect_source(&s, files(json!(paths)));
    let mut args = export_req(&scan);
    args["planVersion"] = json!(1);
    args["confirmedPublicResidueAllow"] = json!(["[公司A]"]);
    assert_eq!(
        export(&s, req(args.clone()), None, None).unwrap_err().code,
        Code::InvalidInput
    );
    args["confirmedPublicResidueAllow"] = json!([]);
    for _ in 0..2 {
        let err = export(&s, req(args.clone()), None, None).unwrap_err();
        assert_eq!(err.code, Code::ResidueDetected);
        let detail = err.detail.unwrap();
        let hit = &detail["hits"][0];
        let key = hit["allowKey"].as_str().unwrap();
        assert!(hit["entityId"].is_string() && hit["fileId"].is_string());
        assert!(hit["fileName"].is_string() && hit["snippet"].is_string());
        assert_eq!(hit["location"], "custom/note.xml");
        assert_eq!(detail["groups"][key][0], 0);
        args["confirmedPublicResidueAllow"] = json!([key]);
    }
    let out = export(&s, req(args), None, None).unwrap();
    assert_eq!(out["exportedFiles"].as_array().unwrap().len(), 2);
}

#[test]
fn manual_spelling_and_kind_only_change_use_the_rendered_tag() {
    let (_dir, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let scan = inspect_source(&s, text("合成ＡＢＣ"));
    let id = &scan["mask"]["quickSessionId"];
    let first = crate::doc::mask_plan_update(
        &s,
        req(json!({
            "scanSessionId":id, "planVersion":1, "action":"add_term",
            "kind":"Sensitive","original":"合成ABC"
        })),
    )
    .unwrap();
    let entity = &first["entities"][0]["entityId"];
    let changed = crate::doc::mask_plan_update(
        &s,
        req(json!({
            "scanSessionId":id, "planVersion":2, "action":"rename_full",
            "entityId":entity,"kind":"Organization"
        })),
    )
    .unwrap();
    assert_eq!(changed["entities"][0]["entityId"], *entity);
    let term = &changed["entities"][0]["terms"][0];
    let mut r = export_req(&scan);
    r["planVersion"] = changed["planVersion"].clone();
    let out = export(&s, req(r), None, None).unwrap();
    assert_eq!(term["previewTag"], out["maskedText"]);
    assert_eq!(term["samples"][0]["previewTag"], out["maskedText"]);
}

#[test]
fn quick_scale_preference_does_not_authorize_export() {
    let (_dir, s) = test_state();
    let path = s.data_dir().unwrap().join("ui-state.json");
    fs::write(&path, br#"{"quickSettings":{"memoryOnlyMode":true}}"#).unwrap();
    assert_eq!(
        settings::bootstrap(&s)["quickSettings"]["scaleWarningAcknowledged"],
        false
    );
    settings::update(&s, req(json!({"scaleWarningAcknowledged":true}))).unwrap();
    assert_eq!(
        settings::get(&s).unwrap()["settings"]["scaleWarningAcknowledged"],
        true
    );
    let mut r = export_req(&inspect_source(&s, text("合同金额7800元。")));
    r["amountMode"] = json!("Scale");
    let err = export(&s, req(r), None, None).unwrap_err();
    let expected: crate::error::CommandError = veildraft_core::Error::ScaleRisk.into();
    assert_eq!(json!(err), json!(expected));
    assert_eq!(list(&s).unwrap()["memoryBatchCount"], 0);
    settings::update(&s, req(json!({"scaleWarningAcknowledged":false}))).unwrap();
    assert_eq!(
        settings::bootstrap(&s)["quickSettings"]["scaleWarningAcknowledged"],
        false
    );
}

#[test]
fn scale_roundtrip_conversion_and_inferred_review() {
    for memory in [true, false] {
        if !memory && !cfg!(any(windows, target_os = "macos")) {
            continue;
        }
        let (_root, s) = test_state();
        settings::update(&s, req(json!({"memoryOnlyMode":memory}))).unwrap();
        let source = "合成合同价款12345.60元，另付款6172.80元，注册资本8090元，法定利率3.85%。";
        let mut r = export_req(&inspect_source(&s, text(source)));
        r["amountMode"] = json!("Scale");
        r["scaleRiskConfirmed"] = json!(true);
        let out = export(&s, req(r), None, None).unwrap();
        let id = out["batch"]["batchId"].as_str().unwrap();
        let masked = out["maskedText"].as_str().unwrap();
        assert_eq!(out["batch"]["amountMode"], "Scale");
        assert_eq!(out["batch"]["memoryOnly"], memory);
        let data = s.data_dir().unwrap();
        let payload = if memory {
            assert!(!data.join("quick").exists());
            veildraft_core::quick::QuickBatchPayload::from_memory(&lock(&s.quick).memory[id])
                .unwrap()
        } else {
            assert!(lock(&s.quick).memory.is_empty());
            let meta = veildraft_core::quick::list(&data).unwrap().remove(0);
            veildraft_core::quick::load_batch(&data, &meta).unwrap()
        };
        let project = payload.project();
        let batch = &project.batches()[0];
        let k = batch.factor.unwrap();
        assert!(k > 1.into() && !(k + k).fract().is_zero());
        assert_eq!(
            batch
                .amounts
                .iter()
                .filter(|a| a.public_anchor && a.exported.starts_with("[金额"))
                .count(),
            2
        );
        let scaled = &batch.amounts[0].exported;
        assert_ne!(scaled, "12345.60元");
        let preview = inspect_source(&s, text(masked));
        assert_eq!(preview["restore"]["restorePreview"]["restoredText"], source);
        let edited = masked
            .replace("[金额1]", "【金额１】")
            .replace(scaled, "92831.99元");
        let review = preview_for_batch(&s, id, &edited);
        assert_eq!(
            review["restoredText"],
            source.replace("12345.60元", "92831.99元")
        );
        assert_eq!(review["report"]["totalVariantCount"], 1);
        assert_eq!(review["report"]["totalSuspectCount"], 1);
        let suspect = &review["report"]["suspectItems"][0];
        assert_eq!(suspect["kind"], "ScaledAmountInferred");
        assert!(
            suspect["inferredValue"].is_string()
                && suspect["hint"].as_str().unwrap().contains("标黄复核")
        );
        let converted = convert(
            &s,
            req(json!({
                "batchId":id, "dirName":"合成缩放", "name":"合成缩放",
                "password":"合成口令", "rememberMode":"Disabled", "applyGlobalRules":false
            })),
        )
        .unwrap();
        assert_eq!(converted["quickBatchDeleted"], true);
        let mut session = lock(&s.session);
        let project = session.as_mut().unwrap().vault.project_mut();
        assert_eq!(project.batches()[0].factor, Some(k));
        let back = project
            .text_restore_inline(masked, Default::default(), false)
            .unwrap();
        assert_eq!(back.data, source.as_bytes());
    }
}

fn preview_for_batch(s: &AppState, id: &str, returned: &str) -> Value {
    preview(
        s,
        req(json!({"source":text(returned),"batchId":id,"taskId":"review"})),
        None,
    )
    .unwrap()
}

#[test]
fn scaled_output_without_tags_is_not_masked_again() {
    let (root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let original = "合成合同价款18327.46元，合计123456.78元。";
    let path = root.path().join("纯金额.txt");
    fs::write(&path, original).unwrap();
    for source in [text(original), files(json!([path]))] {
        let mut r = export_req(&inspect_source(&s, source.clone()));
        r["amountMode"] = json!("Scale");
        r["scaleRiskConfirmed"] = json!(true);
        let out = export(&s, req(r), None, None).unwrap();
        let returned = if let Some(t) = out["maskedText"].as_str() {
            assert!(!t.contains('['));
            text(t)
        } else {
            files(json!([out["exportedFiles"][0]["outputPath"]]))
        };
        let v = inspect_source(&s, returned.clone());
        assert_eq!(v["detectedFlow"], "Restore");
        assert_eq!(v["restore"]["restorePreview"]["restoredText"], original);
        assert_eq!(inspect_source(&s, source)["detectedFlow"], "Mask");
        let forced = inspect(
            &s,
            req(json!({"source":returned,"forceFlow":"Mask","taskId":"force"})),
            None,
        )
        .unwrap();
        assert_eq!(forced["detectedFlow"], "Mask");
    }
}

#[test]
fn short_scaled_text_matches_only_the_exported_value() {
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let mut request = export_req(&inspect_source(&s, text("5元")));
    request["amountMode"] = json!("Scale");
    request["scaleRiskConfirmed"] = json!(true);
    let out = export(&s, req(request), None, None).unwrap();
    let returned = out["maskedText"].as_str().unwrap();
    assert_ne!(returned, "5元");
    assert_eq!(
        inspect_source(&s, text(returned))["restore"]["restorePreview"]["restoredText"],
        "5元"
    );
}

#[test]
fn conflict_review_is_document_wide_and_opt_in() {
    use veildraft_core::ner::{EntityModel, Hit, Prediction, ReviewHint, Suggestion};
    struct Locked;
    impl EntityModel for Locked {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            unreachable!()
        }
        fn predict(
            &self,
            t: &str,
            _: &dyn Fn() -> bool,
        ) -> veildraft_core::Result<Vec<Prediction>> {
            Ok([
                ("郜岚", "person"),
                ("林星\n舟", "person"),
                ("幻星智造", "org"),
                ("月砚", "alias"),
                ("幻星路甲号", "address"),
                ("星棠债", "security_name"),
                ("幻星署", "public"),
            ]
            .into_iter()
            .filter_map(|(w, label)| {
                t.find(w).map(|a| Prediction {
                    range: a..a + w.len(),
                    score: 0.99,
                    label,
                })
            })
            .collect())
        }
        fn review(
            &self,
            t: &str,
            h: &[Hit],
            p: Vec<Prediction>,
        ) -> veildraft_core::Result<Vec<ReviewHint>> {
            veildraft_ner::Variant::Lite.review(t, h, p)
        }
    }
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    *lock(&s.ner_status) = settings::Ner::Ready(
        settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(Locked),
    );
    let repeated = "星棠债。\n另见星棠债。";
    let scan = inspect_source(&s, text(repeated));
    let mut selected = export_req(&scan);
    selected["includedLowConfidenceOriginals"] = json!(["星棠债"]);
    let page = quick_view(
        &s,
        req(json!({"quickSessionId":selected["quickSessionId"],
        "overlay":{"includedLowConfidenceOriginals":["星棠债"]}})),
    )
    .unwrap();
    assert_eq!(page["blocks"][1]["highlights"][0]["original"], "星棠债");
    let out = export(&s, req(selected), None, None).unwrap();
    let masked = out["maskedText"].as_str().unwrap();
    assert!(!masked.contains("星棠债"));
    assert_eq!(
        preview_for_batch(&s, out["batch"]["batchId"].as_str().unwrap(), masked)["restoredText"],
        repeated
    );
    let scan = inspect_source(
        &s,
        text("郜岚市财政局。幻星智造。月砚。幻星路甲号。星棠债。幻星署。"),
    );
    let items = scan["mask"]["lowConfidenceCandidates"].as_array().unwrap();
    for badge in settings::SUPPORTED_BADGES {
        assert!(
            items.iter().any(|c| c["reviewBadge"] == *badge
                && c["source"] == "ModelFusion"
                && c["defaultSelected"] == false),
            "{badge} {items:?}"
        );
    }
    let mut req_all = export_req(&scan);
    req_all["includedLowConfidenceOriginals"] =
        json!(items.iter().map(|x| &x["original"]).collect::<Vec<_>>());
    req_all["includedPublicOriginals"] = json!(["郜岚市财政局"]);
    let all = export(&s, req(req_all), None, None).unwrap();
    let masked = all["maskedText"].as_str().unwrap();
    for item in items {
        assert!(!masked.contains(item["original"].as_str().unwrap()));
    }
    let restored = preview_for_batch(&s, all["batch"]["batchId"].as_str().unwrap(), masked);
    assert_eq!(
        restored["restoredText"],
        "郜岚市财政局。幻星智造。月砚。幻星路甲号。星棠债。幻星署。"
    );
    for (src, name, tail) in [
        ("郜岚市财政局", "郜岚", "市财政局"),
        ("联系人：林星\n舟。", "林星舟", "。"),
    ] {
        for selection in 0..3 {
            let scan = inspect_source(&s, text(src));
            let low = &scan["mask"]["lowConfidenceCandidates"][0];
            assert_eq!(low["original"], name);
            assert_eq!(low["reason"], "可能是人名，勾选后全文替换");
            let mut r = export_req(&scan);
            if selection == 1 {
                r["includedLowConfidenceOriginals"] = json!([name]);
            }
            if selection == 2 {
                let v=crate::doc::mask_plan_update(&s,req(json!({"scanSessionId":scan["mask"]["quickSessionId"],"planVersion":scan["mask"]["planVersion"],"action":"toggle","original":name,"selected":true}))).unwrap();
                r["planVersion"] = v["planVersion"].clone();
            }
            if name == "郜岚" && selection != 0 {
                // 仅勾选短人名时，保留的财政局不能拆开，仍交给残留检查拦截。
                assert_eq!(
                    export(&s, req(r), None, None).unwrap_err().code,
                    Code::ResidueDetected
                );
                continue;
            }
            let out = export(&s, req(r), None, None).unwrap();
            let masked = out["maskedText"].as_str().unwrap();
            if selection == 0 {
                if name == "郜岚" {
                    assert_eq!(masked, src)
                } else {
                    assert!(masked.ends_with("\n舟。"))
                }
            } else {
                let restored =
                    preview_for_batch(&s, out["batch"]["batchId"].as_str().unwrap(), masked);
                assert_eq!(restored["restoredText"], src);
                assert!(
                    masked.contains("[人员") && masked.ends_with(tail) && !masked.contains('舟'),
                    "{masked}"
                );
            }
        }
    }
}

#[test]
fn rescreen_once_before_plan_and_restore() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use veildraft_core::ner::{EntityModel, Prediction, Suggestion};
    struct Once(Arc<AtomicUsize>);
    impl EntityModel for Once {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            unreachable!()
        }
        fn predict(
            &self,
            t: &str,
            _: &dyn Fn() -> bool,
        ) -> veildraft_core::Result<Vec<Prediction>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(t.match_indices("霁屿幻舟有限公司")
                .map(|(a, w)| Prediction {
                    range: a..a + w.len(),
                    score: 0.95,
                    label: "org",
                })
                .collect())
        }
    }
    let (_root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    *lock(&s.ner_status) = settings::Ner::Ready(
        settings::RecognitionMode::LocalLite,
        Arc::new(Once(calls.clone())),
    );
    let source = "承接霁屿幻舟有限公司。由余项负责。";
    for action in 0..3 {
        let scan = inspect_source(&s, text(source));
        let low = &scan["mask"]["lowConfidenceCandidates"][0];
        assert_eq!(low["original"], "余项");
        assert_eq!(low["defaultSelected"], false);
        assert_eq!(low["reviewBadge"], "SuspectedPerson");
        assert_eq!(low["reason"], "规则命中，本地模型未确认为人名");
        let mut r = export_req(&scan);
        if action == 1 {
            r["includedLowConfidenceOriginals"] = json!(["余项"]);
        }
        if action == 2 {
            let v=crate::doc::mask_plan_update(&s,req(json!({"scanSessionId":scan["mask"]["quickSessionId"],"planVersion":scan["mask"]["planVersion"],"action":"toggle","original":"余项","selected":true}))).unwrap();
            r["planVersion"] = v["planVersion"].clone();
        }
        let out = export(&s, req(r), None, None).unwrap();
        let masked = out["maskedText"].as_str().unwrap();
        assert!(
            masked.starts_with("承接[公司") && masked.contains("余项") == (action == 0),
            "{masked}"
        );
        assert_eq!(
            preview_for_batch(&s, out["batch"]["batchId"].as_str().unwrap(), masked)["restoredText"],
            source
        );
        assert_eq!(calls.load(Ordering::SeqCst), action + 1);
    }
    let scan = inspect_source(&s, text("由余项负责。联系人：余项。"));
    assert!(
        scan["mask"]["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["original"] == "余项"
                && c["occurrenceCount"] == 2
                && c["defaultSelected"] == true)
    );
}

#[test]
fn rescreen_batch_rolls_back_if_later_prediction_fails() {
    use veildraft_core::ner::{EntityModel, Prediction, Suggestion};
    struct FailSecond;
    impl EntityModel for FailSecond {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            unreachable!()
        }
        fn predict(
            &self,
            t: &str,
            _: &dyn Fn() -> bool,
        ) -> veildraft_core::Result<Vec<Prediction>> {
            let Some(a) = t.find("霁屿幻舟有限公司") else {
                return Err(veildraft_core::Error::Invalid);
            };
            Ok(vec![Prediction {
                range: a..a + "霁屿幻舟有限公司".len(),
                score: 0.99,
                label: "org",
            }])
        }
    }
    let (root, s) = test_state();
    settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    *lock(&s.ner_status) = settings::Ner::Ready(
        settings::RecognitionMode::LocalLarge,
        std::sync::Arc::new(FailSecond),
    );
    let a = root.path().join("甲.txt");
    let b = root.path().join("乙.txt");
    fs::write(&a, "承接霁屿幻舟有限公司。由余项负责。").unwrap();
    fs::write(&b, "合成乙段。").unwrap();
    let scan = inspect_source(&s, files(json!([a, b])));
    assert!(matches!(&*lock(&s.ner_status), settings::Ner::Failed(_)));
    for w in ["承接霁屿幻舟有限公司", "余项"] {
        assert!(
            scan["mask"]["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["original"] == w && c["defaultSelected"] == true),
            "推理失败时应整批回退，保留原始规则"
        );
    }
}
