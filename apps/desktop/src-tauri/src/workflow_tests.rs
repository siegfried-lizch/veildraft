//! 工作流仅使用合成项目，不启动 WebView。
use crate::{
    doc::{self, quick},
    error::Code,
    project,
    state::{AppState, Boot, StorageMode, lock},
};
use serde_json::{Value, json};
use std::fs;
fn req<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn setup() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let data = dir.path().join("data");
    fs::create_dir(&data).unwrap();
    let s = AppState::new(Boot {
        data: Ok(data),
        self_check: true,
        mode: StorageMode::Standard,
    });
    project::vault_create(&s,req(json!({"dirName":"合成","name":"合成项目","password":"合成口令","rememberMode":"Disabled","applyGlobalRules":false}))).unwrap();
    (dir, s)
}
fn revision(s: &AppState) -> u64 {
    lock(&s.session).as_ref().unwrap().vault.revision()
}
fn scan(s: &AppState, text: &str) -> Value {
    json!(doc::inspect_text(s, req(json!({"text":text,"taskId":"合成"})), None).unwrap())
}
fn restore(s: &AppState, text: &str) -> Value {
    json!(
        doc::doc_preview_restore(
            s,
            req(json!({"source":{"kind":"Text","text":text},"taskId":"合成"})),
            None
        )
        .unwrap()
    )
}
fn bulk(s: &AppState) -> Value {
    doc::preview_bulk(s,req(json!({"source":{"kind":"Text","text":"虚构甲样本,公司,短甲\n甲方"},"defaultKind":"Company"}))).unwrap()
}
fn prepare(s: &AppState) {
    let plan = bulk(s);
    let mut commit = json!({"importSessionId":plan["importSessionId"],"expectedRevision":plan["projectRevision"],"skipConflicts":false});
    assert_eq!(
        doc::commit_bulk(s, req(commit.clone())).unwrap_err().code,
        Code::Conflict
    );
    commit["skipConflicts"] = json!(true);
    assert_eq!(
        doc::commit_bulk(s, req(commit.clone())).unwrap()["shortAliasReviewCount"],
        1
    );
    assert_eq!(
        doc::commit_bulk(s, req(commit)).unwrap_err().code,
        Code::Expired
    );
}
#[test]
fn project_text_guards_retry_confirm_and_clear() {
    let (_dir, s) = setup();
    prepare(&s);
    let v = scan(&s, "😀虚构甲样本\n货款230元。");
    assert_eq!(v["inputKind"], "Text");
    assert_eq!(v["files"][0]["path"], "");
    let id = &v["scanSessionId"];
    let page=doc::project_view(&s,req(json!({"scanSessionId":id,"query":"虚构","selection":{"blockIndex":0,"start":2,"end":7,"original":"虚构甲样本"}}))).unwrap();
    assert_eq!(page["blocks"][0]["highlights"][0]["start"], 2);
    let before = revision(&s);
    let mut args = json!({"taskId":"导出","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":id,"previewRevision":before+1});
    assert_eq!(
        doc::doc_export_masked(&s, req(args.clone()), None)
            .err()
            .unwrap()
            .code,
        Code::InvalidInput
    );
    assert_eq!(
        doc::export_text(&s, req(args.clone()), None)
            .unwrap_err()
            .code,
        Code::VaultStale
    );
    args["previewRevision"] = json!(before);
    args["includedLowConfidenceOriginals"] = json!(["伪造"]);
    assert_eq!(
        doc::export_text(&s, req(args.clone()), None)
            .unwrap_err()
            .code,
        Code::InvalidInput
    );
    assert_eq!(revision(&s), before);
    args["includedLowConfidenceOriginals"] = json!([]);
    let out = doc::export_text(&s, req(args.clone()), None).unwrap();
    assert_eq!(out["maskedText"], "😀[公司A]\n货款[金额1]。");
    assert_eq!(out["amountProcessedCount"], 1);
    assert_eq!(
        doc::export_text(&s, req(args), None).unwrap_err().code,
        Code::Expired
    );
    assert_eq!(revision(&s), before + 1);
    let v = restore(&s, "😀公司A 公司A [公司Z]");
    let items = &v["report"]["suspectItems"];
    assert_eq!(items[0]["highlightStart"], 2);
    assert_eq!(items[2]["confirmable"], false);
    let mut args =
        json!({"restoreSessionId":v["restoreSessionId"],"confirmedSuspectIds":["f0-s2"]});
    assert_eq!(
        doc::commit_restored(&s, req(args.clone()))
            .unwrap_err()
            .code,
        Code::SuspectMismatch
    );
    args["confirmedSuspectIds"] = json!(["f0-s1", "f0-s1"]);
    let saved = doc::commit_restored(&s, req(args)).unwrap();
    assert_eq!(saved["restoredText"], "😀公司A 虚构甲样本 [公司Z]");
    assert_eq!(saved["report"]["totalConfirmedSuspectCount"], 1);
    assert_eq!(saved["report"]["totalSuspectCount"], 2);
    scan(&s, "合成");
    restore(&s, "公司A");
    bulk(&s);
    project::vault_lock(&s);
    assert!(
        lock(&s.scans).is_empty()
            && lock(&s.restores).is_empty()
            && lock(&s.bulk_imports).is_none()
    );
}
fn quick_batch(s: &AppState, memory: bool) -> Value {
    crate::settings::update(s, req(json!({"memoryOnlyMode":memory}))).unwrap();
    let result = quick::inspect(
        s,
        req(json!({"source":{"kind":"Text","text":"😀合成乙样本"},"taskId":"极速"})),
        None,
    )
    .unwrap();
    let id = &result["mask"]["quickSessionId"];
    let page = quick::quick_view(
        s,
        req(json!({"quickSessionId":id,"overlay":{"extraOriginals":["合成乙样本"]}})),
    )
    .unwrap();
    assert_eq!(page["blocks"][0]["highlights"][0]["start"], 2);
    quick::export(s,req(json!({"quickSessionId":id,"taskId":"导出","filePolicies":[],"amountMode":"Mask","excludedOriginals":[],"includedPublicOriginals":[],"extraManualTerms":[{"kind":"Company","original":"合成乙样本"}]})),None,None).unwrap()
}
#[test]
fn quick_confirm_merge_and_reopen() {
    let (_dir, s) = setup();
    prepare(&s);
    let batch = quick_batch(&s, true);
    let id = &batch["batch"]["batchId"];
    assert_eq!(batch["maskedText"], "😀[公司A]");
    let preview = quick::preview(
        &s,
        req(json!({"batchId":id,"source":{"kind":"Text","text":"公司A 公司A"},"taskId":"还原"})),
        None,
    )
    .unwrap();
    let saved=quick::save(&s,req(json!({"quickRestoreSessionId":preview["quickRestoreSessionId"],"confirmedSuspectIds":["f0-s0"]}))).unwrap();
    assert_eq!(saved["restoredText"], "合成乙样本 公司A");
    let plan = quick::preview_merge(&s, req(json!({"batchId":id}))).unwrap();
    assert_eq!(plan["addedItems"][0]["targetTag"], "[公司B]");
    let saved=quick::merge(&s,req(json!({"batchId":id,"mergePreviewId":plan["mergePreviewId"],"expectedRevision":plan["targetProjectRevision"]}))).unwrap();
    assert_eq!(saved["quickBatchDeleted"], true);
    assert!(lock(&s.quick).memory.is_empty());
    project::vault_lock(&s);
    project::vault_unlock(
        &s,
        req(json!({"method":"Password","dirName":"合成","password":"合成口令"})),
    )
    .unwrap();
    assert_eq!(restore(&s, "😀[公司A]")["restoredText"], "😀合成乙样本");
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn foreign_batch_cannot_merge() {
    let (_dir, s) = setup();
    let result = quick_batch(&s, false);
    let id = &result["batch"]["batchId"];
    let host = s.data_dir().unwrap().join("host-id.json");
    let data = fs::read(&host).unwrap();
    fs::write(&host, br#"{"hostId":"00000000000000000000000000000000"}"#).unwrap();
    let rejected = quick::preview_merge(&s, req(json!({"batchId":id})));
    fs::write(host, data).unwrap();
    quick::delete(&s, id.as_str().unwrap()).unwrap();
    assert_eq!(rejected.unwrap_err().code, Code::QuickForeign);
}
#[test]
fn files_reject_invalid_ids_and_preserve_unselected_occurrences() {
    let (dir, s) = setup();
    prepare(&s);
    let path = dir.path().join("回传.txt");
    fs::write(&path, "公司A 公司A").unwrap();
    let v = json!(
        doc::doc_preview_restore(
            &s,
            req(json!({"source":{"kind":"File","path":path},"taskId":"还原"})),
            None
        )
        .unwrap()
    );
    let mut args =
        json!({"restoreSessionId":v["restoreSessionId"],"confirmedSuspectIds":["f9-s0"]});
    assert_eq!(
        doc::doc_save_restored(&s, req(args.clone()))
            .err()
            .unwrap()
            .code,
        Code::SuspectMismatch
    );
    args["confirmedSuspectIds"] = json!(["f0-s1"]);
    let saved = json!(doc::doc_save_restored(&s, req(args)).unwrap());
    assert_eq!(
        fs::read_to_string(saved["outputPath"].as_str().unwrap()).unwrap(),
        "公司A 虚构甲样本"
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "公司A 公司A");
}

#[test]
fn quick_multi_file_confirm_is_scoped_and_checked_before_any_write() {
    let (dir, s) = setup();
    let batch = quick_batch(&s, true);
    let a = dir.path().join("一.txt");
    let b = dir.path().join("二.txt");
    fs::write(&a, "公司A").unwrap();
    fs::write(&b, "公司A").unwrap();
    let v=quick::preview(&s,req(json!({"batchId":batch["batch"]["batchId"],"taskId":"核验","source":{"kind":"Files","paths":[a,b]}})),None).unwrap();
    let mut args = json!({"quickRestoreSessionId":v["quickRestoreSessionId"],"confirmedSuspectIds":["f0-s0","f9-s0"]});
    assert_eq!(
        quick::save(&s, req(args.clone())).unwrap_err().code,
        Code::SuspectMismatch
    );
    let one = dir.path().join("一_还原.txt");
    assert!(!one.exists());
    args["confirmedSuspectIds"] = json!(["f1-s0"]);
    let out = quick::save(&s, req(args)).unwrap();
    assert_eq!(out["report"]["confirmedSuspectItems"][0]["fileId"], "f1");
    assert_eq!(fs::read_to_string(one).unwrap(), "公司A");
    assert_eq!(
        fs::read_to_string(dir.path().join("二_还原.txt")).unwrap(),
        "合成乙样本"
    );
}
#[test]
fn merge_save_failure_locks_without_destroying_source() {
    let (_dir, s) = setup();
    let batch = quick_batch(&s, true);
    let id = &batch["batch"]["batchId"];
    let plan = quick::preview_merge(&s, req(json!({"batchId":id}))).unwrap();
    let path = lock(&s.session).as_ref().unwrap().path.join("project.age");
    fs::rename(&path, path.with_extension("moved")).unwrap();
    let args = json!({"mergePreviewId":plan["mergePreviewId"],"batchId":id,"expectedRevision":plan["targetProjectRevision"]});
    assert!(quick::merge(&s, req(args)).is_err());
    assert!(lock(&s.session).is_none() && lock(&s.merge_previews).is_none());
    assert!(lock(&s.quick).memory.contains_key(id.as_str().unwrap()));
}

#[test]
fn text_residue_short_alias_and_ai_reviews_are_bound_to_scan() {
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Suggestion},
    };
    struct LocalNames;
    impl EntityModel for LocalNames {
        fn suggest(&self, text: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            Ok(text
                .find("幻星舟")
                .map(|start| Suggestion {
                    range: start..start + "幻星舟".len(),
                    kind: Kind::Person,
                })
                .into_iter()
                .collect())
        }
    }
    let (_dir, s) = setup();
    prepare(&s);
    let before = revision(&s);
    let export = |v: &Value, people: Value| {
        doc::export_text(
            &s,
            req(
                json!({"taskId":"提交","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":v["scanSessionId"],"includedLowConfidenceOriginals":people}),
            ),
            None,
        )
    };
    let v = scan(&s, "虚构 甲样本");
    let out = export(&v, json!([])).unwrap();
    assert!(!out["maskedText"].as_str().unwrap().contains("虚构"));
    assert_eq!(revision(&s), before + 1);
    let before = revision(&s);
    let second = scan(&s, "短甲在此");
    assert_eq!(
        export(&second, json!([])).unwrap_err().code,
        Code::ShortAliasUnconfirmed
    );
    assert_eq!(revision(&s), before);
    *lock(&s.ner_status) = crate::settings::Ner::Ready(
        crate::settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(LocalNames),
    );
    let third = scan(&s, "😀幻星舟在此。");
    assert_eq!(third["candidates"][0]["defaultSelected"], false);
    assert_eq!(export(&v, json!([])).unwrap_err().code, Code::Expired);
    assert_eq!(
        export(&third, json!(["幻星舟"])).unwrap()["maskedText"],
        "😀[人员A]在此。"
    );
}
#[test]
fn bulk_file_limits_truncation_and_revision_guard() {
    let (dir, s) = setup();
    let csv = dir.path().join("词.csv");
    let source = || req(json!({"source":{"kind":"File","path":csv},"defaultKind":"Sensitive"}));
    fs::write(&csv, "重复词\n".repeat(5000)).unwrap();
    let plan = doc::preview_bulk(&s, source()).unwrap();
    assert_eq!(plan["truncated"], true);
    assert_eq!(plan["rows"].as_array().unwrap().len(), 2000);
    assert_eq!(plan["summary"]["totalLines"], 5000);
    let stale = req(
        json!({"importSessionId":plan["importSessionId"],"expectedRevision":revision(&s)+1,"skipConflicts":true}),
    );
    assert_eq!(
        doc::commit_bulk(&s, stale).unwrap_err().code,
        Code::VaultStale
    );
    fs::write(csv.as_path(), vec![0; 4194305]).unwrap();
    assert_eq!(
        doc::preview_bulk(&s, source()).unwrap_err().code,
        Code::BulkLimit
    );
}
#[test]
fn all_registries_are_disjoint_and_incremental_routes_are_reachable() {
    let src = include_str!("main.rs");
    let mut names = std::collections::BTreeSet::new();
    for (i, group) in src.split("generate_handler![").skip(1).enumerate() {
        for cmd in group
            .split(']')
            .next()
            .unwrap()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            assert!(names.insert(cmd));
            if i > 0 {
                assert!(
                    src.contains(&format!("\"{cmd}\"")),
                    "新增命令必须接入分派入口"
                );
            }
        }
    }
    for name in [
        "app_get_settings",
        "app_update_settings",
        "get_app_settings",
        "update_app_settings",
    ] {
        assert!(names.contains(name));
    }
    for cmd in [
        "app_scan_folder",
        "vault_export_pack",
        "vault_inspect_pack",
        "vault_import_pack",
        "doc_export_audit_report",
        "quick_export_audit_report",
    ] {
        assert!(names.contains(cmd));
    }
    assert!(names.contains("mask_plan_update"));
    assert_eq!(names.len(), 70);
}

#[test]
fn project_region_choice_does_not_persist() {
    let (_dir, s) = setup();
    let raw = "项目位于浙江省。";
    for included in [true, false] {
        let v = scan(&s, raw);
        assert_eq!(v["summary"]["regionCount"], 1);
        assert_eq!(v["candidates"][0]["defaultSelected"], false);
        let mut args = json!({"taskId":"导出","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":v["scanSessionId"]});
        if included {
            args["includedRegionOriginals"] = json!(["浙江省"]);
        }
        let out = doc::export_text(&s, req(args), None).unwrap();
        assert_eq!(
            out["maskedText"],
            if included {
                "项目位于[地区A]。"
            } else {
                raw
            }
        );
    }
}

#[test]
fn pack_session_auth_history_and_lock() {
    let (dir, s) = setup();
    let export = |password: &str| {
        project::export_pack(
            &s,
            req(
                json!({"taskId":"pack","passwordMode":"ReuseMasterPassword","password":password,"outputDir":dir.path()}),
            ),
            None,
        )
    };
    assert_eq!(export("错误").unwrap_err().code, Code::CryptoUnlockFailed);
    let packed = export("合成口令").unwrap();
    let path = &packed["outputPath"];
    let bytes = fs::read(path.as_str().unwrap()).unwrap();
    assert!(bytes.starts_with(b"age-encryption.org/v1"));
    assert!(!String::from_utf8_lossy(&bytes).contains("合成项目"));
    let inspect = |password: &str| {
        project::inspect_pack(
            &s,
            req(json!({"taskId":"verify","path":path,"password":password})),
            None,
        )
    };
    assert_eq!(inspect("错误").unwrap_err().code, Code::CryptoUnlockFailed);
    let v = inspect("合成口令").unwrap();
    assert_eq!(v["conflictKind"], "SameActiveProject");
    let apply = |r: Value| project::import_pack(&s, req(r));
    let mut r = json!({"packSessionId":v["packSessionId"],"targetDirName":"合成","conflictStrategy":"OverwriteExisting"});
    assert_eq!(apply(r.clone()).unwrap_err().code, Code::PackAuth);
    r["confirmOverwrite"] = json!(true);
    apply(r.clone()).unwrap();
    assert_eq!(revision(&s), 2);
    assert!(
        s.project_path("合成")
            .unwrap()
            .join("history-00000000000000000001.age")
            .exists()
    );
    assert_eq!(apply(r.clone()).unwrap_err().code, Code::Expired);
    r["packSessionId"] = inspect("合成口令").unwrap()["packSessionId"].clone();
    project::vault_lock(&s);
    assert_eq!(apply(r.clone()).unwrap_err().code, Code::Expired);
    r["packSessionId"] = inspect("合成口令").unwrap()["packSessionId"].clone();
    assert_eq!(apply(r.clone()).unwrap_err().code, Code::PackAuth);
    r["existingProjectPassword"] = json!("合成口令");
    apply(r).unwrap();
    let v = inspect("合成口令").unwrap();
    let new=apply(json!({"packSessionId":v["packSessionId"],"targetDirName":v["suggestedNewDirName"],"conflictStrategy":"CreateNew","localPasswordMode":"SetNewPassword","localPassword":"新口令"})).unwrap();
    assert!(
        new["recoveryCode"]
            .as_str()
            .unwrap()
            .starts_with("AGE-SECRET-KEY-")
    );
    assert_eq!(revision(&s), 1);
}

#[test]
fn folders_csv_reports_and_restore_both_modes() {
    let (dir, s) = setup();
    crate::settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let root = dir.path().join("合成材料");
    let sub = root.join("附件");
    fs::create_dir_all(&sub).unwrap();
    let file = sub.join("王总.csv");
    let second = root.join("说明.txt");
    let csv = "姓名,营业收入（元）,年份\r\n王总,12345.60,2025\r\n";
    fs::write(&file, csv).unwrap();
    fs::write(&second, "李律师确认。").unwrap();
    fs::write(root.join("旧版.ppt"), "旧版").unwrap();
    let found = doc::scan_folder(
        &s,
        req(json!({"mode":"Quick","paths":[root],"taskId":"find"})),
        None,
    )
    .unwrap();
    assert_eq!(found["formatCounts"]["csv"], 1);
    assert_eq!(found["skippedFiles"][0]["reason"], "LegacyFormat");
    for fast in [false, true] {
        let scan = if fast {
            quick::inspect(&s,req(json!({"source":{"kind":"Files","paths":[file,second],"folderRoot":root},"taskId":"read"})),None).unwrap()["mask"].clone()
        } else {
            json!(
                doc::doc_inspect_files(
                    &s,
                    req(json!({"taskId":"read","paths":[file,second],"folderRoot":root})),
                    None
                )
                .unwrap()
            )
        };
        assert_eq!(scan["files"][0]["relativePath"], "附件/王总.csv");
        assert_eq!(scan["files"][0]["csvInfo"]["columnCount"], 3);
        let mut args = json!({"scanSessionId":scan["scanSessionId"],"quickSessionId":scan["quickSessionId"],"taskId":"export","amountMode":"Mask","recipientNote":"王总核对","scaleRiskConfirmed":false,"autoSuffixOnExists":true,"preserveDirectoryStructure":true,"filePolicies":[{"fileId":"f0","selectedCsvColumns":["B"]}],"excludedOriginals":[],"includedPublicOriginals":[]});
        if !fast {
            args["targetFileId"] = json!("f0");
            let preview = json!(doc::doc_preview_mask(&s, req(args.clone())).unwrap());
            assert!(preview["pendingBlockers"].as_array().unwrap().is_empty())
        }
        let masked = if fast {
            quick::export(&s, req(args), None, None).unwrap()
        } else {
            json!(doc::doc_export_masked(&s, req(args), None).unwrap())
        };
        let files = &masked["exportedFiles"];
        assert_eq!(files[0]["encodingPreserved"], true);
        let masked_csv = fs::read_to_string(files[0]["outputPath"].as_str().unwrap()).unwrap();
        assert!(
            masked_csv.contains("2025")
                && !masked_csv.contains("12345.60")
                && !masked_csv.contains("王总")
        );
        let batch = &masked["batch"][if fast { "batchId" } else { "id" }];
        let audit=doc::audit(&s,req(json!({"batchId":batch,"format":if fast{"Text"}else{"Markdown"},"outputDir":dir.path()})),fast).unwrap();
        let report = fs::read_to_string(audit["outputPath"].as_str().unwrap()).unwrap();
        assert!(
            !report.contains("王总")
                && !report.contains("12345.60")
                && report.contains("附件/")
                && report.contains("[人员")
        );
        let mut args = json!({"taskId":"restore","source":{"kind":"Files","paths":[files[0]["outputPath"],files[1]["outputPath"]],"folderRoot":masked["outputRootDir"]}});
        let restored = if fast {
            args["batchId"] = batch.clone();
            quick::preview(&s, req(args), None).unwrap()
        } else {
            json!(doc::doc_preview_restore(&s, req(args), None).unwrap())
        };
        let args = json!({"quickRestoreSessionId":restored["quickRestoreSessionId"],"restoreSessionId":restored["restoreSessionId"],"preserveDirectoryStructure":true});
        let saved = if fast {
            quick::save(&s, req(args)).unwrap()
        } else {
            json!(doc::doc_save_restored(&s, req(args)).unwrap())
        };
        assert_eq!(saved["savedFiles"].as_array().unwrap().len(), 2);
        assert_eq!(
            fs::read_to_string(saved["outputPath"].as_str().unwrap()).unwrap(),
            csv
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), csv);
    }
}

#[test]
fn select_all_default_kept_and_export_project_text() {
    let (_dir, s) = setup();
    let original =
        "江苏省发展和改革委员会位于江苏省。星屿科技有限公司，星屿负责交付，星屿负责验收。";
    let v = scan(&s, original);
    let candidates = v["candidates"].as_array().unwrap();
    assert!(
        candidates
            .iter()
            .any(|c| c["original"] == "星屿" && c["defaultSelected"] == false)
    );
    let mut version = v["planVersion"].clone();
    for c in candidates {
        let plan = doc::mask_plan_update(
            &s,
            req(json!({
                "scanSessionId":v["scanSessionId"], "planVersion":version,
                "action":"toggle", "original":c["original"], "selected":true
            })),
        )
        .unwrap();
        version = plan["planVersion"].clone();
    }
    let out = doc::export_text(
        &s,
        req(json!({
            "scanSessionId":v["scanSessionId"], "planVersion":version,
            "taskId":"text", "amountMode":"Mask", "scaleRiskConfirmed":false
        })),
        None,
    )
    .unwrap();
    let masked = out["maskedText"].as_str().unwrap();
    assert!(
        !masked.contains("江苏") && !masked.contains("星屿"),
        "{masked}"
    );
    assert_eq!(restore(&s, masked)["restoredText"], original);
}

#[test]
fn rule_hint_is_opt_in_and_bound() {
    let (_dir, s) = setup();
    let text = "星屿科技有限公司，星屿负责交付，星屿负责验收。";
    let mut v = scan(&s, text);
    let alias = v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["original"] == "星屿")
        .unwrap();
    assert_eq!(alias["source"], "RuleAliasHint");
    assert_eq!(alias["reviewBadge"], "SuspectedAlias");
    assert_eq!(alias["defaultSelected"], false);
    assert_eq!(alias["linkedEntityOriginal"], "星屿科技有限公司");
    for select in [false, true] {
        let out=doc::export_text(&s,req(json!({"taskId":"text","amountMode":"Mask","scanSessionId":v["scanSessionId"],"includedLowConfidenceOriginals":if select{json!(["星屿"])}else{json!([])},"scaleRiskConfirmed":false})),None).unwrap();
        assert_eq!(
            out["maskedText"].as_str().unwrap().contains("[公司A简称]"),
            select
        );
        assert_eq!(
            out["maskedText"].as_str().unwrap().contains("星屿"),
            !select
        );
        if !select {
            v = scan(&s, text)
        }
    }
}

#[cfg(unix)]
#[test]
fn boundaries_reject_links_traversal_and_oversize() {
    use std::os::unix::fs::symlink;
    let (dir, s) = setup();
    let root = dir.path().join("目录");
    fs::create_dir(&root).unwrap();
    let nested = root.join("一层");
    fs::create_dir(&nested).unwrap();
    let real = nested.join("文件.txt");
    fs::write(&real, "合成").unwrap();
    let outside = dir.path().join("外部");
    fs::create_dir(&outside).unwrap();
    let foreign = outside.join("文件.txt");
    fs::write(&foreign, "合成").unwrap();
    symlink(&outside, root.join("链接")).unwrap();
    fs::File::create(root.join("超限.txt"))
        .unwrap()
        .set_len((128 << 20) + 1)
        .unwrap();
    fs::write(root.join("~$无效.docx"), "合成").unwrap();
    let v = doc::scan_folder(
        &s,
        req(json!({"taskId":"1","mode":"Project","paths":[root]})),
        None,
    )
    .unwrap();
    assert_eq!(v["files"].as_array().unwrap().len(), 1);
    assert_eq!(v["ignoredSystemFileCount"], 1);
    for key in ["SymbolicLink", "FileTooLarge"] {
        assert!(
            v["skippedFiles"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["reason"] == key)
        )
    }
    for bad in [
        foreign.clone(),
        root.join("链接/文件.txt"),
        root.join("../外部/文件.txt"),
    ] {
        let source = json!({"kind":"Files","paths":[bad],"folderRoot":root});
        assert!(quick::inspect(&s, req(json!({"taskId":"bad","source":source})), None).is_err());
        assert!(
            doc::doc_preview_restore(&s, req(json!({"taskId":"bad","source":source})), None)
                .is_err()
        );
    }
    let many = vec![real.clone(); 201];
    assert_eq!(
        doc::doc_inspect_files(
            &s,
            req(json!({"taskId":"many","paths":many,"folderRoot":root})),
            None
        )
        .err()
        .unwrap()
        .code,
        Code::FolderLimit
    );
    let dto = json!(
        doc::doc_inspect_files(
            &s,
            req(json!({"taskId":"select","paths":[real],"folderRoot":root})),
            None
        )
        .unwrap()
    );
    let dest = dir.path().join("输出");
    fs::create_dir(&dest).unwrap();
    symlink(&outside, dest.join("一层")).unwrap();
    for bad in [root, nested, dest] {
        assert!(doc::doc_export_masked(&s,req(json!({"taskId":"write","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":dto["scanSessionId"],"outputDir":bad,"preserveDirectoryStructure":true})),None).is_err());
    }
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
    let pack = dir.path().join("交接.veildraft-pack");
    symlink(&foreign, &pack).unwrap();
    assert_eq!(
        project::inspect_pack(
            &s,
            req(json!({"path":pack,"password":"合成口令","taskId":"test"})),
            None
        )
        .unwrap_err()
        .code,
        Code::PackInvalid
    );
}
#[test]
fn report_residue_never_writes_or_echoes() {
    let (dir, s) = setup();
    project::entity_add(&s, req(json!({"kind":"Sensitive","full":"核对单"}))).unwrap();
    let v = scan(&s, "核对单");
    let export=doc::export_text(&s,req(json!({"taskId":"write","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":v["scanSessionId"]})),None).unwrap();
    let before = fs::read_dir(dir.path()).unwrap().count();
    let err = doc::audit(
        &s,
        req(json!({"format":"Text","batchId":export["batch"]["id"],"outputDir":dir.path()})),
        false,
    )
    .unwrap_err();
    assert_eq!(err.code, Code::ReportLeak);
    assert!(err.detail.is_none());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), before);
}

#[test]
fn quick_alias_and_public_boundaries() {
    let (_dir, s) = setup();
    crate::settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    for (raw, word) in [
        ("星屿科技有限公司，星屿交付，星屿验收。", "星屿"),
        ("星屿科技有限公司\tXYZQ\nXYZQ 承担业务。", "XYZQ"),
    ] {
        for selected in [false, true] {
            let m = quick::inspect(
                &s,
                req(json!({"source":{"kind":"Text","text":raw},"taskId":"scan"})),
                None,
            )
            .unwrap();
            let hint = m["mask"]["lowConfidenceCandidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["original"] == word)
                .unwrap();
            assert_eq!(hint["defaultSelected"], false);
            let v=quick::export(&s,req(json!({"quickSessionId":m["mask"]["quickSessionId"],"includedPublicOriginals":[],"excludedOriginals":[],"filePolicies":[],"amountMode":"Mask","taskId":"write","includedLowConfidenceOriginals":if selected{json!([word])}else{json!([])}})),None,None).unwrap();
            assert_eq!(v["maskedText"].as_str().unwrap().contains(word), !selected);
        }
    }
    for raw in [
        "星屿科技有限公司，星屿。",
        "项目管理有限公司，项目已验收，项目完成。",
        "中国证监会，证监会，证监会。",
        "星屿科技有限公司，星屿实业有限公司，星屿负责，星屿验收。",
    ] {
        let v = scan(&s, raw);
        assert!(
            !v["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["source"] == "RuleAliasHint")
        );
    }
}

#[test]
fn pptx_both_readers_and_exporters() {
    let (dir, s) = setup();
    crate::settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let raw = include_bytes!("../../../../fixtures/ooxml/synthetic.pptx");
    let path = dir.path().join("汇报.pptx");
    fs::write(&path, raw).unwrap();
    for fast in [false, true] {
        let scan = if fast {
            quick::inspect(
                &s,
                req(json!({"taskId":"read","source":{"kind":"Files","paths":[path]}})),
                None,
            )
            .unwrap()["mask"]
                .clone()
        } else {
            json!(
                doc::doc_inspect_files(&s, req(json!({"taskId":"read","paths":[path]})), None)
                    .unwrap()
            )
        };
        let file = &scan["files"][0];
        assert_eq!(file["format"], "pptx");
        assert!(
            file["risks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["category"] == "PptNotesAndComments")
        );
        let view = req(
            json!({"fileId":"f0","scanSessionId":scan["scanSessionId"],"quickSessionId":scan["quickSessionId"]}),
        );
        let page = if fast {
            quick::quick_view(&s, view)
        } else {
            doc::project_view(&s, view)
        }
        .unwrap();
        assert!(page["totalBlocks"].as_u64().unwrap() > 0);
        let args = json!({"scanSessionId":scan["scanSessionId"],"quickSessionId":scan["quickSessionId"],"targetFileId":"f0","taskId":"export","amountMode":"Mask","scaleRiskConfirmed":false,"filePolicies":[{"fileId":"f0","imagePolicy":"RemoveAllImages"}],"excludedOriginals":[],"includedPublicOriginals":[]});
        if !fast {
            let v = json!(doc::doc_preview_mask(&s, req(args.clone())).unwrap());
            assert_eq!(v["pendingBlockers"], json!([]))
        }
        let masked = if fast {
            quick::export(&s, req(args), None, None).unwrap()
        } else {
            json!(doc::doc_export_masked(&s, req(args), None).unwrap())
        };
        let output = &masked["exportedFiles"][0]["outputPath"];
        let mut args = json!({"taskId":"restore","source":{"kind":"Files","paths":[output]}});
        let restored = if fast {
            args["batchId"] = masked["batch"]["batchId"].clone();
            quick::preview(&s, req(args), None).unwrap()
        } else {
            json!(doc::doc_preview_restore(&s, req(args), None).unwrap())
        };
        let args = json!({"quickRestoreSessionId":restored["quickRestoreSessionId"],"restoreSessionId":restored["restoreSessionId"]});
        let saved = if fast {
            quick::save(&s, req(args)).unwrap()
        } else {
            json!(doc::doc_save_restored(&s, req(args)).unwrap())
        };
        assert!(fs::read(saved["outputPath"].as_str().unwrap()).unwrap() == raw);
    }
}

#[test]
fn project_plan_edits_are_in_memory_until_export_and_failures_are_retriable() {
    let (_dir, s) = setup();
    let old = "预祝苏州相城星屿零号资本投资有限公司";
    let full = "苏州相城星屿零号资本投资有限公司";
    let v = scan(&s, &format!("{old}（以下简称“星屿资本”），星屿资本负责。"));
    let id = &v["scanSessionId"];
    let before = revision(&s);
    let dir = s.project_path("合成").unwrap();
    let disk = fs::read(dir.join("project.age")).unwrap();
    project::entity_register_detected(&s, req(json!({"scanSessionId":id}))).unwrap();
    let entity = &v["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["original"] == old)
        .unwrap()["suggestedTargetEntityId"];
    let change = |n: u64| {
        doc::mask_plan_update(
            &s,
            req(
                json!({"scanSessionId":id,"planVersion":n,"action":"rename_full","entityId":entity,"original":full}),
            ),
        )
    };
    let updated = change(1).unwrap();
    assert_eq!(updated["planVersion"], 2);
    assert_eq!(change(1).unwrap_err().code, Code::PlanStale);
    assert_eq!(revision(&s), before);
    assert_eq!(fs::read(dir.join("project.age")).unwrap(), disk);
    let preview=doc::doc_preview_mask(&s,req(json!({"scanSessionId":id,"targetFileId":"f0","planVersion":2,"filePolicies":[],"amountMode":"Mask"}))).unwrap();
    let after = json!(preview)["segments"][0]["after"].clone();
    assert_eq!(
        after,
        "预祝[公司A]（以下简称“[公司A简称]”），[公司A简称]负责。"
    );
    let save = |version| {
        doc::export_text(
            &s,
            req(
                json!({"scanSessionId":id,"taskId":"test","planVersion":version,"amountMode":"Mask","scaleRiskConfirmed":false}),
            ),
            None,
        )
    };
    assert_eq!(save(1).unwrap_err().code, Code::PlanStale);
    assert_eq!(save(2).unwrap()["maskedText"], after);
    assert_eq!(revision(&s), before + 1);
    let reopened = veildraft_core::vault::Vault::open(&dir, "合成口令".into()).unwrap();
    assert_eq!(reopened.project().entities()[0].aliases[0].original, full);
    assert_eq!(
        reopened.project().entities()[0].aliases[1].original,
        "星屿资本"
    );
}

#[test]
fn excel_amount_choices_require_numeric_constants() {
    let (dir, s) = setup();
    let path = dir.path().join("合成表.xlsx");
    fs::write(
        &path,
        include_bytes!("../../../../fixtures/ooxml/synthetic.xlsx"),
    )
    .unwrap();
    let v = json!(
        doc::doc_inspect_files(&s, req(json!({"taskId":"列核对","paths":[path]})), None).unwrap()
    );
    let sheets = v["files"][0]["excelSheets"].as_array().unwrap();
    let columns = sheets
        .iter()
        .find(|sheet| sheet["sheetName"] == "Sheet1")
        .unwrap()["candidateAmountColumns"]
        .as_array()
        .unwrap();
    assert!(columns.iter().any(|c| c["columnRef"] == "B"));
    assert!(!columns.iter().any(|c| c["columnRef"] == "A"));
    assert!(
        sheets
            .iter()
            .flat_map(|sheet| sheet["candidateAmountColumns"].as_array().unwrap())
            .all(|c| c["sampleCount"].as_u64().unwrap() > 0),
        "只能推荐存在数值常量的列"
    );
}

#[path = "office_cases_tests.rs"]
mod office_cases;

#[test]
fn correction_into_public_and_on_demand_context() {
    let (_dir, s) = setup();
    let org = "中国证监会";
    let v = scan(
        &s,
        &format!("合成星河科技有限公司。{}", format!("{org}。").repeat(207)),
    );
    let entities = v["plan"]["entities"].as_array().unwrap();
    let source = entities.iter().find(|e| e["kind"] == "Company").unwrap();
    let target = entities.iter().find(|e| e["full"] == org).unwrap();
    assert_eq!(target["terms"][0]["selected"], false);
    let id = &v["scanSessionId"];
    let plan=doc::mask_plan_update(&s,req(json!({"scanSessionId":id,"planVersion":1,"action":"rename_full","entityId":source["entityId"],"original":"中国 证监会"}))).unwrap();
    assert_eq!(
        plan["mergedInto"],
        json!({"entityId":target["entityId"],"original":org})
    );
    let term = &plan["entities"][0]["terms"][0];
    assert_eq!(term["selected"], true);
    assert_eq!(term["samples"].as_array().unwrap().len(), 3);
    assert_eq!(term["occurrenceCount"], 207);
    let page = doc::project_context(
        &s,
        req(json!({"scanSessionId":id,"original":org,"offset":200,"limit":200})),
    )
    .unwrap();
    assert_eq!(page["totalOccurrences"], 207);
    assert_eq!(page["samples"].as_array().unwrap().len(), 7);
}
#[test]
fn independent_numeric_modes_in_both_sessions() {
    let (_dir, s) = setup();
    let text = "合成数据 51.23% 和12万吨。";
    let v = scan(&s, text);
    assert_eq!(v["summary"]["ratioCount"], 1);
    assert_eq!(v["summary"]["quantityCount"], 1);
    let id = &v["scanSessionId"];
    let preview=doc::doc_preview_mask(&s,req(json!({"scanSessionId":id,"planVersion":1,"targetFileId":"f0","amountMode":"Mask","ratioMode":"Mask","filePolicies":[]}))).unwrap();
    assert_eq!(
        json!(preview)["segments"][0]["after"],
        "合成数据 [比率1] 和12万吨。"
    );
    let saved=doc::export_text(&s,req(json!({"scanSessionId":id,"planVersion":1,"taskId":"exp","amountMode":"Mask","quantityMode":"Mask","scaleRiskConfirmed":false})),None).unwrap();
    assert_eq!(saved["maskedText"], "合成数据 51.23% 和[数值1]。");
    crate::settings::update(&s, req(json!({"memoryOnlyMode":true,"ratioMode":"Mask"}))).unwrap();
    let v = quick::inspect(
        &s,
        req(json!({"source":{"kind":"Text","text":text},"taskId":"drop"})),
        None,
    )
    .unwrap();
    assert_eq!(v["mask"]["summary"]["ratioCount"], 1);
    let request = json!({"quickSessionId":v["mask"]["quickSessionId"],"taskId":"exp","amountMode":"Pass","ratioMode":"Mask","quantityMode":"Mask","filePolicies":[],"excludedOriginals":[],"includedPublicOriginals":[]});
    let out = quick::export(&s, req(request), None, None).unwrap();
    assert_eq!(out["maskedText"], "合成数据 [比率1] 和[数值1]。");
}

#[test]
fn thousand_paragraph_plan_is_bounded_and_mergeable() {
    use std::io::{Cursor, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let (dir, s) = setup();
    let mut z = ZipArchive::new(Cursor::new(include_bytes!(
        "../../../../fixtures/ooxml/synthetic.docx"
    )))
    .unwrap();
    let mut out = ZipWriter::new(Cursor::new(vec![]));
    for i in 0..z.len() {
        let entry = z.by_index(i).unwrap();
        if entry.name().unwrap() != "word/document.xml" {
            out.raw_copy_file(entry).unwrap();
            continue;
        }
        out.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        write!(out,r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#).unwrap();
        for n in 0..1200 {
            let page = if n > 0 && n % 12 == 0 {
                "<w:pPr><w:pageBreakBefore/></w:pPr>"
            } else {
                ""
            };
            write!(out,"<w:p>{page}<w:r><w:t>合成星河科技有限公司。合成远山材料有限公司。销售金额为9853.75元，比率为12.3%，产能8万吨。</w:t></w:r></w:p>").unwrap();
        }
        write!(out, "</w:body></w:document>").unwrap();
    }
    let path = dir.path().join("合成百页.docx");
    fs::write(&path, out.finish().unwrap().into_inner()).unwrap();
    let start = std::time::Instant::now();
    let v = json!(
        doc::doc_inspect_files(&s, req(json!({"paths":[path],"taskId":"big"})), None).unwrap()
    );
    let scan = start.elapsed();
    let plan = &v["plan"];
    assert_eq!(v["summary"]["ratioCount"], 1200);
    assert_eq!(v["summary"]["quantityCount"], 1200);
    assert_eq!(plan["entities"][0]["terms"][0]["occurrenceCount"], 1200);
    assert!(plan.to_string().len() < 10_000, "每个词只应携带前三条样例");
    let start = std::time::Instant::now();
    let merged=doc::mask_plan_update(&s,req(json!({"scanSessionId":v["scanSessionId"],"planVersion":1,"action":"rename_full","entityId":plan["entities"][0]["entityId"],"original":plan["entities"][1]["full"]}))).unwrap();
    assert_eq!(
        merged["mergedInto"]["entityId"],
        plan["entities"][1]["entityId"]
    );
    assert_eq!(merged["entities"][0]["terms"][0]["occurrenceCount"], 1200);
    let bytes = merged.to_string().len();
    println!(
        "合成百页扫描 {scan:?}，改词含序列化 {:?}，回包 {bytes} 字节",
        start.elapsed()
    );
}

#[test]
fn quick_current_output_choice_overrides_saved_directory() {
    let (dir, s) = setup();
    let custom = dir.path().join("默认输出");
    let docs = dir.path().join("文档");
    let source = dir.path().join("Downloads");
    for path in [&custom, &docs, &source] {
        fs::create_dir(path).unwrap();
    }
    crate::settings::update(
        &s,
        req(json!({
            "memoryOnlyMode":true,"defaultOutputMode":"CustomDir","customOutputDir":custom
        })),
    )
    .unwrap();
    let file = source.join("合成.txt");
    fs::write(&file, "合成测试货款 321.00 元。").unwrap();
    // 前端用默认目录初始化下拉框，切回「原文件夹」时省略 outputDir。
    for expected in [&custom, &source] {
        let scan = quick::inspect(
            &s,
            req(json!({"source":{"kind":"Files","paths":[file]},"taskId":"read"})),
            None,
        )
        .unwrap();
        let mut args = json!({
            "quickSessionId":scan["mask"]["quickSessionId"],"taskId":"write","amountMode":"Mask",
            "filePolicies":[],"excludedOriginals":[],"includedPublicOriginals":[]
        });
        if expected == &custom {
            args["outputDir"] = json!(custom);
        }
        let out = quick::export(&s, req(args), Some(docs.clone()), None).unwrap();
        let written = std::path::Path::new(out["exportedFiles"][0]["outputPath"].as_str().unwrap());
        assert_eq!(
            written.parent(),
            Some(expected.as_path()),
            "只按本次 outputDir 选目录，禁止重套设置默认值"
        );
        assert!(written.is_file());
        assert_eq!(out["usedFallbackOutputDir"], false);
    }
    assert_eq!(fs::read_dir(docs).unwrap().count(), 0);
    assert_eq!(fs::read_dir(custom).unwrap().count(), 1);
    assert_eq!(fs::read_dir(source).unwrap().count(), 2);
}

#[test]
fn quick_fallback_follows_actual_write_access_for_files_and_folders() {
    let (dir, s) = setup();
    crate::settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
    let downloads = dir.path().join("Downloads");
    let docs = dir.path().join("Documents");
    let root = downloads.join("合成材料");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(&docs).unwrap();
    let original = fs::metadata(&downloads).unwrap().permissions();
    let mut marked = original.clone();
    marked.set_readonly(true);
    for folder in [false, true] {
        let parent = if folder { &root } else { &downloads };
        let file = parent.join("合成.txt");
        fs::write(&file, "测试货款 456.00 元。").unwrap();
        let mut source = json!({"kind":"Files","paths":[file]});
        if folder {
            source["folderRoot"] = json!(root);
        }
        let scan = quick::inspect(&s, req(json!({"source":source,"taskId":"read"})), None).unwrap();
        let args = json!({
            "quickSessionId":scan["mask"]["quickSessionId"],"taskId":"write","amountMode":"Mask",
            "preserveDirectoryStructure":folder,"filePolicies":[],"excludedOriginals":[],"includedPublicOriginals":[]
        });
        // Windows 的只读标志不限制建文件，Unix 普通用户则会被权限位拦下。
        fs::set_permissions(&downloads, marked.clone()).unwrap();
        let can_write = tempfile::NamedTempFile::new_in(&downloads).is_ok();
        let result = quick::export(&s, req(args), Some(docs.clone()), None);
        fs::set_permissions(&downloads, original.clone()).unwrap();
        #[cfg(windows)]
        assert!(can_write, "合成目录须能实际写入以复现 Windows 特殊目录");
        let out = result.unwrap();
        assert_eq!(
            out["usedFallbackOutputDir"], !can_write,
            "按实际建文件结果判断，禁止用目录只读标志"
        );
        let mut expected = if can_write {
            downloads.clone()
        } else {
            docs.join("素稿输出")
        };
        if folder {
            expected.push("合成材料_脱敏");
        }
        let written = std::path::Path::new(out["exportedFiles"][0]["outputPath"].as_str().unwrap());
        assert!(written.is_file());
        assert_eq!(
            written.parent().unwrap().canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
    }
}

#[test]
fn rescreen_project_selection_is_batch_local() {
    struct Quiet;
    impl veildraft_core::ner::EntityModel for Quiet {
        fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<veildraft_core::ner::Suggestion>> {
            Ok(vec![])
        }
    }
    let (_dir, s) = setup();
    *lock(&s.ner_status) = crate::settings::Ner::Ready(
        crate::settings::RecognitionMode::LocalLarge,
        std::sync::Arc::new(Quiet),
    );
    for selected in [false, true] {
        let v = scan(&s, "霁屿幻舟有限公司。由余项负责。");
        let weak = v["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["original"] == "余项")
            .unwrap();
        assert_eq!(weak["confidence"], "Low");
        assert_eq!(weak["needsReview"], false);
        let approved = if selected { vec!["余项"] } else { vec![] };
        let out=doc::export_text(&s,req(json!({"taskId":"复筛","amountMode":"Mask","scaleRiskConfirmed":false,"scanSessionId":v["scanSessionId"],"planVersion":v["planVersion"],"includedLowConfidenceOriginals":approved})),None).unwrap();
        assert_eq!(
            out["maskedText"].as_str().unwrap().contains("余项"),
            !selected
        );
        let session = lock(&s.session);
        let project = session.as_ref().unwrap().vault.project();
        assert_eq!(
            project
                .entities()
                .iter()
                .any(|e| e.aliases.iter().any(|a| a.original == "余项")),
            selected,
            "只有勾选后才可进入映射本"
        );
    }
}
