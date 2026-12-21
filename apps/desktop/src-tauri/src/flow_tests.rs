//! 壳层端到端回归：全部使用人工合成文本与临时目录，不启动窗口。
use crate::{
    doc,
    dto::ModeDto,
    error::Code,
    project::{self, *},
    state::{AppState, Boot, StorageMode, lock},
};
use std::{fs, path::PathBuf};
use veildraft_core::vault::ExposeSecret;

const SAMPLE: &str = "甲方星屿零号示例公司（以下简称“星屿零号”）与虚拟人甲签订本合成协议。\n星屿零号应于十日内付款。\n";

fn temp() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "veildraft-desktop-flow-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&d).unwrap();
    d
}

fn state(dir: &std::path::Path) -> AppState {
    AppState::new(Boot {
        self_check: true,
        mode: StorageMode::Standard,
        data: Ok(dir.join("data")),
    })
}

fn create(s: &AppState) -> String {
    fs::create_dir_all(s.data_dir().unwrap()).unwrap();
    let r = vault_create(
        s,
        serde_json::from_value(serde_json::json!({
            "dirName": "合成项目", "name": "合成回归项目", "password": "合成口令-123456",
            "rememberMode": "Disabled", "applyGlobalRules": false
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(
        r.recovery_code
            .0
            .expose_secret()
            .starts_with("AGE-SECRET-KEY-")
    );
    r.recovery_code.0.expose_secret().to_owned()
}

fn confirm_all(s: &AppState) {
    let snap = vault_get_snapshot(s).unwrap();
    for e in snap.entities.iter().filter(|e| e.active) {
        for a in e.aliases.iter().filter(|a| !a.confirmed && a.tag.is_some()) {
            entity_confirm_alias(
                s,
                serde_json::from_value(
                    serde_json::json!({"entityId": e.id, "original": a.original}),
                )
                .unwrap(),
            )
            .unwrap();
        }
    }
}

fn json<T: serde::Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap()
}

#[test]
fn project_word_drop_survives_create_lock_and_unlock() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    let path = dir.path().join("合成协议.docx");
    fs::write(
        &path,
        include_bytes!("../../../../fixtures/ooxml/synthetic.docx"),
    )
    .unwrap();
    // 与窗口根组件一致，只在打开项目之前订阅一次。
    let (tx, rx) = std::sync::mpsc::channel();
    *lock(&s.drops) = Some(crate::sink(tauri::ipc::Channel::new(move |body| {
        tx.send(body.deserialize::<serde_json::Value>().unwrap())
            .unwrap();
        Ok(())
    })));
    let inspect_drop = || {
        crate::forward_file_drop(
            &s,
            &tauri::DragDropEvent::Drop {
                paths: vec![path.clone()],
                position: Default::default(),
            },
        );
        let event = rx
            .try_recv()
            .expect("拖放事件丢失，请勿在清空项目会话时移除窗口拖放通道");
        assert_eq!(event, serde_json::json!({"kind":"Drop", "paths":[path]}));
        assert!(rx.try_recv().is_err());
        doc::doc_inspect_files(
            &s,
            serde_json::from_value(serde_json::json!({
                "paths":event["paths"], "taskId":"word-drop"
            }))
            .unwrap(),
            None,
        )
    };

    create(&s);
    let scan = json(&inspect_drop().unwrap());
    assert!(scan["files"][0].get("blockingError").is_none(), "{scan}");
    assert!(!lock(&s.scans).is_empty());
    vault_lock(&s);
    assert!(lock(&s.scans).is_empty());
    assert_eq!(inspect_drop().err().unwrap().code, Code::ProjectLocked);
    vault_unlock(
        &s,
        serde_json::from_value(serde_json::json!({
            "method":"Password", "dirName":"合成项目", "password":"合成口令-123456"
        }))
        .unwrap(),
    )
    .unwrap();
    let scan = json(&inspect_drop().unwrap());
    assert_eq!(scan["files"][0]["path"], serde_json::json!(path));
    assert!(scan["files"][0].get("blockingError").is_none(), "{scan}");
}

#[test]
fn mask_export_restore_roundtrip_through_shell() {
    let dir = temp();
    let s = state(&dir);
    let recovery = create(&s);
    let src = dir.join("合成协议.txt");
    fs::write(&src, SAMPLE).unwrap();

    let ins = doc::doc_inspect_files(
        &s,
        serde_json::from_value(serde_json::json!({"paths": [src.display().to_string(), dir.join("旧表.xls").display().to_string()], "taskId": "t1"})).unwrap(),
        None,
    )
    .unwrap();
    let v = json(&ins);
    assert!(v["files"][0].get("blockingError").is_none(), "{v}");
    assert_eq!(
        v["files"][1]["blockingError"]["code"],
        "ERR_UNSUPPORTED_FORMAT"
    );
    assert!(
        v["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["original"] == "星屿零号示例公司")
    );
    let scan = v["scanSessionId"].as_str().unwrap().to_owned();

    let reg = entity_register_detected(
        &s,
        serde_json::from_value(serde_json::json!({"scanSessionId": scan})).unwrap(),
    )
    .unwrap();
    assert!(!reg.new_entity_ids.is_empty());
    // 短简称待确认时预览必须给出阻断项，而不是可发布结果。
    let preview_req = serde_json::json!({
        "scanSessionId": scan, "amountMode": "Mask", "filePolicies": [], "targetFileId": "f0"
    });
    let pv = json(
        &doc::doc_preview_mask(&s, serde_json::from_value(preview_req.clone()).unwrap()).unwrap(),
    );
    let has_review = vault_get_snapshot(&s)
        .unwrap()
        .entities
        .iter()
        .flat_map(|e| &e.aliases)
        .any(|a| !a.confirmed);
    if has_review {
        assert_eq!(
            pv["pendingBlockers"][0]["code"],
            "ERR_SHORT_ALIAS_UNCONFIRMED"
        );
    }
    confirm_all(&s);
    let pv =
        json(&doc::doc_preview_mask(&s, serde_json::from_value(preview_req).unwrap()).unwrap());
    assert_eq!(pv["pendingBlockers"].as_array().unwrap().len(), 0, "{pv}");
    let after = pv["segments"][0]["after"].as_str().unwrap();
    assert!(after.contains("[公司A]") && !after.contains("星屿零号示例公司"));

    // 缩放未确认时后端拒绝导出。
    let scale = doc::doc_export_masked(
        &s,
        serde_json::from_value(serde_json::json!({
            "scanSessionId": scan, "taskId": "t2", "amountMode": "Scale", "scaleRiskConfirmed": false, "filePolicies": []
        }))
        .unwrap(),
        None,
    );
    assert_eq!(scale.err().unwrap().code, Code::InvalidInput);

    let export_req = serde_json::json!({
        "scanSessionId": scan, "taskId": "t3", "amountMode": "Mask", "scaleRiskConfirmed": false,
        "recipientNote": "合成外发备注", "filePolicies": []
    });
    let out = json(
        &doc::doc_export_masked(
            &s,
            serde_json::from_value(export_req.clone()).unwrap(),
            None,
        )
        .unwrap(),
    );
    let path = PathBuf::from(out["exportedFiles"][0]["outputPath"].as_str().unwrap());
    assert_eq!(path.file_name().unwrap(), "合成协议_脱敏.txt");
    let masked = fs::read_to_string(&path).unwrap();
    assert!(!masked.contains("星屿零号示例公司") && masked.contains("[公司A]"));
    assert!(out["batch"].get("factor").is_none());
    assert_eq!(out["batch"]["hasFactor"], false);
    let batches = out["snapshot"]["batches"].as_array().unwrap().len();

    // 同名目标存在：先拒绝且不记账，再自动加序号。
    let again = doc::doc_export_masked(
        &s,
        serde_json::from_value(export_req.clone()).unwrap(),
        None,
    );
    assert_eq!(again.err().unwrap().code, Code::OutputExists);
    assert_eq!(vault_get_snapshot(&s).unwrap().batches.len(), batches);
    let mut suffixed = export_req.clone();
    suffixed["autoSuffixOnExists"] = true.into();
    let out2 =
        json(&doc::doc_export_masked(&s, serde_json::from_value(suffixed).unwrap(), None).unwrap());
    assert!(
        out2["exportedFiles"][0]["outputFileName"]
            .as_str()
            .unwrap()
            .ends_with("_脱敏_2.txt")
    );

    let scanned = doc::doc_scan_residue(
        &s,
        serde_json::from_value(serde_json::json!({"path": path.display().to_string()})).unwrap(),
    )
    .unwrap();
    assert_eq!(scanned["passed"], true);

    let rp = json(
        &doc::doc_preview_restore(
            &s,
            serde_json::from_value(serde_json::json!({"source": {"kind": "File", "path": path.display().to_string()}, "taskId": "t4"})).unwrap(),
            None,
        )
        .unwrap(),
    );
    assert!(
        rp["report"]["totalExactCount"].as_u64().unwrap() > 0,
        "{rp}"
    );
    let saved = json(
        &doc::doc_save_restored(
            &s,
            serde_json::from_value(serde_json::json!({"restoreSessionId": rp["restoreSessionId"]}))
                .unwrap(),
        )
        .unwrap(),
    );
    let restored = fs::read(saved["outputPath"].as_str().unwrap()).unwrap();
    assert_eq!(restored, SAMPLE.as_bytes());
    assert_eq!(fs::read(&src).unwrap(), SAMPLE.as_bytes(), "原件不得改动");

    // 文本通道：预览不记账，提交才保存。
    let rev = vault_get_snapshot(&s).unwrap().revision;
    let t = json(
        &doc::text_mask_inline(
            &s,
            serde_json::from_value(serde_json::json!({"text": SAMPLE, "amountMode": "Mask", "scaleRiskConfirmed": false, "commitBatch": false})).unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(vault_get_snapshot(&s).unwrap().revision, rev);
    let masked_text = t["maskedText"].as_str().unwrap().to_owned();
    assert!(!masked_text.contains("星屿零号示例公司"));
    let back = json(
        &doc::text_restore_inline(
            &s,
            serde_json::from_value(serde_json::json!({"text": masked_text.replace("[公司A]", "【公司A】"), "recordEvent": true})).unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(back["restoredText"], SAMPLE);
    assert!(back["report"]["totalVariantCount"].as_u64().unwrap() >= 1);
    assert!(vault_get_snapshot(&s).unwrap().revision > rev);

    // 锁定清空所有含原文的缓存；之后需要会话的命令一律提示先解锁。
    project::vault_lock(&s);
    assert!(
        lock(&s.scans).is_empty() && lock(&s.restores).is_empty() && lock(&s.previews).is_empty()
    );
    assert_eq!(
        vault_get_snapshot(&s).err().unwrap().code,
        Code::ProjectLocked
    );

    // 错口令、恢复码与主口令三条路径。
    let bad = vault_unlock(
        &s,
        serde_json::from_value(
            serde_json::json!({"method": "Password", "dirName": "合成项目", "password": "错的"}),
        )
        .unwrap(),
    );
    assert_eq!(bad.err().unwrap().code, Code::CryptoUnlockFailed);
    let r = vault_unlock(&s, serde_json::from_value(serde_json::json!({"method": "RecoveryCode", "dirName": "合成项目", "recoveryCode": recovery})).unwrap()).unwrap();
    assert_eq!(r.unlocked_by, "RecoveryCode");
    assert!(r.snapshot.batches.len() >= 2);
    let r = vault_unlock(&s, serde_json::from_value(serde_json::json!({"method": "Password", "dirName": "合成项目", "password": "合成口令-123456"})).unwrap()).unwrap();
    assert_eq!(r.unlocked_by, "Password");

    let list = vault_list_projects(&s).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].is_active && list[0].has_master_key && list[0].has_project_file);
    let history = vault_list_history(&s, None).unwrap();
    assert!(!history.backups.is_empty() && history.backups.len() <= 11);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn entity_rules_and_merge_go_through_core() {
    let dir = temp();
    let s = state(&dir);
    create(&s);
    let add = |full: &str| {
        entity_add(
            &s,
            serde_json::from_value(
                serde_json::json!({"kind": "Company", "full": full, "aliases": []}),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let a = add("星屿零号示例公司");
    let b = add("星屿零号旧称示例公司");
    let dup = entity_add(
        &s,
        serde_json::from_value(serde_json::json!({"kind": "Company", "full": "星屿零号示例公司"}))
            .unwrap(),
    );
    assert_eq!(dup.err().unwrap().code, Code::Conflict);
    let merged = entity_merge(
        &s,
        serde_json::from_value(serde_json::json!({"sourceEntityId": b.entity_id, "targetEntityId": a.entity_id, "targetForm": "Former"})).unwrap(),
    )
    .unwrap();
    let target = merged
        .snapshot
        .entities
        .iter()
        .find(|e| e.id == a.entity_id)
        .unwrap();
    assert!(
        target
            .aliases
            .iter()
            .any(|x| x.tag.as_deref() == Some("[公司A曾用名]"))
    );
    assert!(
        !merged
            .snapshot
            .entities
            .iter()
            .find(|e| e.id == b.entity_id)
            .unwrap()
            .active
    );

    // 黑白名单冲突在落盘前被核心拦截，本机模板不被改写。
    let bad = rules_save_and_apply(
        &s,
        serde_json::from_value(serde_json::json!({"rules": {"allow": ["合成密词"], "block": ["合成密词"]}, "applyToActiveProject": true})).unwrap(),
    );
    assert_eq!(bad.err().unwrap().code, Code::Conflict);
    assert!(read_global_rules(&s).unwrap().block.is_empty());
    let role = rules_save_and_apply(
        &s,
        serde_json::from_value(serde_json::json!({"rules": {"allow": [], "block": ["甲方"]}, "applyToActiveProject": false})).unwrap(),
    );
    assert_eq!(role.err().unwrap().code, Code::Conflict);
    let ok = rules_save_and_apply(
        &s,
        serde_json::from_value(serde_json::json!({"rules": {"allow": ["公开示例"], "block": ["合成密词"]}, "applyToActiveProject": true})).unwrap(),
    )
    .unwrap();
    let snap = ok.snapshot.unwrap();
    let blocked = snap.entities.iter().find(|e| e.from_blocklist).unwrap();
    let retire = entity_retire(&s, &blocked.id);
    assert_eq!(retire.err().unwrap().code, Code::Mandatory);
    assert_eq!(
        read_global_rules(&s).unwrap().block,
        vec!["合成密词".to_string()]
    );

    // 恢复码不能当主口令，目录名不能越界。
    let recovery_marker = "AGE-SECRET-KEY-1ABC";
    let bad_pass = vault_create(
        &s,
        serde_json::from_value(serde_json::json!({"dirName": "另一项目", "name": "合成", "password": recovery_marker, "rememberMode": "Disabled", "applyGlobalRules": false})).unwrap(),
    );
    assert_eq!(
        bad_pass.err().unwrap().message,
        "这里请设置日常使用的主口令，不要把恢复码填作主口令。"
    );
    let bad_dir = vault_create(
        &s,
        serde_json::from_value(serde_json::json!({"dirName": "../逃逸", "name": "合成", "password": "合成口令", "rememberMode": "Disabled", "applyGlobalRules": false})).unwrap(),
    );
    assert_eq!(bad_dir.err().unwrap().code, Code::InvalidInput);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn broken_portable_dir_blocks_every_data_command() {
    let s = AppState::new(Boot {
        self_check: true,
        mode: StorageMode::Portable,
        data: Err(crate::error::CommandError::new(Code::PortableDirBroken)),
    });
    let boot = json(&app_get_bootstrap(&s, None));
    assert_eq!(boot["portableError"]["code"], "ERR_PORTABLE_DIR_BROKEN");
    assert!(boot["dataDirDisplay"].is_null());
    assert_eq!(
        vault_list_projects(&s).err().unwrap().code,
        Code::PortableDirBroken
    );
    let failed = AppState::new(Boot {
        self_check: false,
        mode: StorageMode::Standard,
        data: Ok(temp()),
    });
    assert_eq!(
        vault_list_projects(&failed).err().unwrap().title,
        "本地自检未通过，已暂停使用"
    );
}

#[test]
fn mode_dto_is_contract_spelling() {
    assert_eq!(serde_json::to_value(ModeDto::Scale).unwrap(), "Scale");
}

#[test]
fn failed_export_releases_session_and_all_caches_without_writing() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let dir = temp();
        let s = state(&dir);
        create(&s);
        let src = dir.join("合成协议.txt");
        fs::write(&src, "应付货款120元").unwrap();
        let inspect = || {
            json(
                &doc::doc_inspect_files(
                    &s,
                    serde_json::from_value(serde_json::json!({"paths":[src],"taskId":"scan"}))
                        .unwrap(),
                    None,
                )
                .unwrap(),
            )
        };
        let scan = inspect();
        let id = &scan["scanSessionId"];
        doc::doc_preview_mask(&s, serde_json::from_value(serde_json::json!({"scanSessionId":id,"targetFileId":"f0","amountMode":"Mask","filePolicies":[]})).unwrap()).unwrap();
        s.remember_output(&src);
        let path = s.project_path("合成项目").unwrap();
        let mut other =
            veildraft_core::vault::Vault::open(&path, "合成口令-123456".into()).unwrap();
        other.save().unwrap();
        let res = doc::doc_export_masked(&s,serde_json::from_value(serde_json::json!({"scanSessionId":id,"taskId":"exp","amountMode":"Mask","filePolicies":[],"scaleRiskConfirmed":false})).unwrap(),None);
        assert_eq!(res.err().unwrap().code, Code::VaultStale);
        assert!(!dir.join("合成协议_脱敏.txt").exists());
        assert!(lock(&s.session).is_none());
        assert!(
            lock(&s.scans).is_empty()
                && lock(&s.previews).is_empty()
                && lock(&s.restores).is_empty()
                && lock(&s.outputs).is_empty()
                && lock(&s.tasks).is_empty()
        );
        fs::remove_dir_all(dir).unwrap();
        tx.send(()).unwrap();
    });
    rx.recv_timeout(std::time::Duration::from_secs(30))
        .expect("保存失败前须先释放扫描锁，锁定项目时清空全部缓存");
}

#[test]
fn failed_restore_retains_no_task() {
    let s = state(&temp());
    let req = serde_json::from_value(
        serde_json::json!({"source":{"kind":"File","path":"合成.xls"},"taskId":"bad"}),
    )
    .unwrap();
    assert!(doc::doc_preview_restore(&s, req, None).is_err());
    assert!(lock(&s.tasks).is_empty(), "还原提前退出也须释放任务");
}

#[test]
fn scoped_rules_and_multi_file_scale_do_not_cross_projects_or_sources() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    create(&s);
    let r = rules_save_and_apply(&s, serde_json::from_value(serde_json::json!({
        "rules":{"allow":["合成公开示例"],"block":[]},"applyToActiveProject":true,"projectOnly":true
    })).unwrap()).unwrap();
    assert!(read_global_rules(&s).unwrap().allow.is_empty());
    assert_eq!(r.snapshot.unwrap().rules.allow, ["合成公开示例"]);
    let a = dir.path().join("甲.txt");
    let b = dir.path().join("乙.txt");
    fs::write(&a, "货款120元").unwrap();
    fs::write(&b, "货款620元").unwrap();
    let scan = json(
        &doc::doc_inspect_files(
            &s,
            serde_json::from_value(serde_json::json!({
                "paths":[a,b,a],"taskId":"scan"
            }))
            .unwrap(),
            None,
        )
        .unwrap(),
    );
    assert_eq!(scan["skippedDuplicates"][0], "甲.txt");
    let mut export = serde_json::json!({
        "scanSessionId":scan["scanSessionId"],"taskId":"export","amountMode":"Scale",
        "scaleRiskConfirmed":true,"filePolicies":[],"previewRevision":0
    });
    assert!(
        doc::doc_export_masked(&s, serde_json::from_value(export.clone()).unwrap(), None).is_err()
    );
    assert!(!dir.path().join("甲_脱敏.txt").exists());
    export["previewRevision"] = vault_get_snapshot(&s).unwrap().revision.into();
    let out =
        json(&doc::doc_export_masked(&s, serde_json::from_value(export).unwrap(), None).unwrap());
    assert_eq!(out["batch"]["hasFactor"], true);
    assert!(!out.to_string().contains("\"factor\""));
    let mut req = serde_json::json!({
        "source":{"kind":"Text","text":"新增货款830元"},"taskId":"restore","batchId":out["batch"]["id"]
    });
    let preview =
        |r| json(&doc::doc_preview_restore(&s, serde_json::from_value(r).unwrap(), None).unwrap());
    assert_eq!(
        preview(req.clone())["report"]["requiresBatchSelection"],
        true
    );
    req["sourcePath"] = serde_json::json!(a);
    assert_eq!(preview(req)["report"]["totalSuspectCount"], 1);
    assert_eq!(lock(&s.restores).len(), 1);
}

#[test]
fn absent_or_mismatched_pdfium_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    assert!(crate::packaged_library(dir.path()).is_none());
    for name in ["libpdfium.dylib", "pdfium.dll"] {
        fs::write(dir.path().join(name), b"synthetic").unwrap();
    }
    assert!(crate::packaged_library(dir.path()).is_none());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "本机合成项目钥匙串读写与清理，需显式执行"]
fn synthetic_remember_and_forget() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    create(&s);
    vault_lock(&s);
    let unlock = |req| vault_unlock(&s, serde_json::from_value(req).unwrap());
    let r = unlock(serde_json::json!({"method":"Password","dirName":"合成项目","password":"合成口令-123456","rememberOnPersonalDevice":true})).unwrap();
    assert!(r.remember_warning.is_none());
    vault_lock(&s);
    let req = serde_json::json!({"method":"Remembered","dirName":"合成项目"});
    let result = unlock(req.clone());
    vault_lock(&s);
    vault_forget_remembered(&s, "合成项目").unwrap();
    assert_eq!(result.unwrap().unlocked_by, "Remembered");
    assert!(unlock(req).is_err());
}

#[test]
fn unreadable_template_cannot_overwrite_project_rules() {
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    create(&s);
    let save = |block: Vec<&str>| {
        rules_save_and_apply(
            &s,
            serde_json::from_value(serde_json::json!({
                "rules":{"allow":[],"block":block},"applyToActiveProject":true
            }))
            .unwrap(),
        )
    };
    save(vec!["合成强制词"]).unwrap();
    let path = s.data_dir().unwrap().join("global-rules.json");
    fs::write(&path, b"{").unwrap();
    assert!(
        save(vec![]).is_err(),
        "请先核实全局模板可读，再修改项目规则"
    );
    assert_eq!(fs::read(path).unwrap(), b"{");
    assert_eq!(vault_get_snapshot(&s).unwrap().rules.block, ["合成强制词"]);
}

#[test]
fn review_choices_survive_pre_registration_preview_and_disk_export() {
    let dir = temp();
    let s = state(&dir);
    create(&s);
    let src = dir.join("本批核对.txt");
    let original = "桐梦有限公司，王总，雾笺市国资委。";
    fs::write(&src, original).unwrap();
    let inspection = json(
        &doc::doc_inspect_files(
            &s,
            serde_json::from_value(serde_json::json!({"paths":[src],"taskId":"inspect"})).unwrap(),
            None,
        )
        .unwrap(),
    );
    let id = &inspection["scanSessionId"];
    assert_eq!(inspection["summary"]["publicInstitutionCount"], 1);
    let institution = inspection["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["isPublicInstitution"] == true)
        .unwrap();
    assert_eq!(institution["defaultSelected"], false);
    entity_register_detected(
        &s,
        serde_json::from_value(serde_json::json!({"scanSessionId":id})).unwrap(),
    )
    .unwrap();
    let mut req = serde_json::json!({"scanSessionId":id,"targetFileId":"f0","amountMode":"Mask","filePolicies":[]});
    let preview =
        |value| json(&doc::doc_preview_mask(&s, serde_json::from_value(value).unwrap()).unwrap());
    assert_eq!(
        preview(req.clone())["segments"][0]["after"],
        "[公司A]，[人员A]，雾笺市国资委。"
    );
    req["excludedOriginals"] = serde_json::json!(["桐梦有限公司"]);
    req["includedPublicOriginals"] = serde_json::json!(["雾笺市国资委"]);
    let expected = "桐梦有限公司，[人员A]，[机构A]。";
    assert_eq!(
        preview(req.clone())["segments"][0]["after"],
        expected,
        "勾选变化必须使旧预览失效"
    );
    req["taskId"] = serde_json::json!("export");
    req["scaleRiskConfirmed"] = serde_json::json!(false);
    let out =
        json(&doc::doc_export_masked(&s, serde_json::from_value(req).unwrap(), None).unwrap());
    let path = out["exportedFiles"][0]["outputPath"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        expected,
        "写盘必须使用本批已核对选择"
    );
    assert_eq!(fs::read_to_string(src).unwrap(), original);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn project_person_hints_bound_to_scan_and_preview() {
    use serde_json::{from_value, json as request};
    use veildraft_core::{
        model::Kind,
        ner::{EntityModel, Suggestion},
    };
    struct Person;
    impl EntityModel for Person {
        fn suggest(&self, text: &str) -> veildraft_core::Result<Vec<Suggestion>> {
            Ok(text
                .match_indices("幻星舟")
                .map(|(p, s)| Suggestion {
                    range: p..p + s.len(),
                    kind: Kind::Person,
                })
                .collect())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    create(&s);
    *lock(&s.ner_status) = crate::settings::Ner::Ready(
        crate::settings::RecognitionMode::LocalLite,
        std::sync::Arc::new(Person),
    );
    let src = dir.path().join("合成提示.txt");
    fs::write(&src, "王总说幻星舟已到。").unwrap();
    let inspected = json(
        &doc::doc_inspect_files(
            &s,
            from_value(request!({"paths":[src],"taskId":"inspect"})).unwrap(),
            None,
        )
        .unwrap(),
    );
    let id = &inspected["scanSessionId"];
    let hint = inspected["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["source"] == "ModelFusion")
        .unwrap();
    assert_eq!(hint["defaultSelected"], false);
    entity_register_detected(&s, from_value(request!({"scanSessionId":id})).unwrap()).unwrap();
    let preview = |names: Vec<&str>| {
        doc::doc_preview_mask(
            &s,
            from_value(request!({
                "scanSessionId":id,"amountMode":"Mask","filePolicies":[],"targetFileId":"f0",
                "includedLowConfidenceOriginals":names
            }))
            .unwrap(),
        )
    };
    assert!(preview(vec!["非候选"]).is_err());
    for names in [vec![], vec!["幻星舟"], vec![]] {
        let saved = names.is_empty();
        let result = json(&preview(names).unwrap());
        assert_eq!(
            result["segments"][0]["after"]
                .as_str()
                .unwrap()
                .contains("幻星舟"),
            saved
        );
    }
    let out = json(
        &doc::doc_export_masked(
            &s,
            from_value(request!({
                "scanSessionId":id,"taskId":"export","amountMode":"Mask","filePolicies":[],
                "scaleRiskConfirmed":false,"includedLowConfidenceOriginals":["幻星舟"]
            }))
            .unwrap(),
            None,
        )
        .unwrap(),
    );
    let masked =
        fs::read_to_string(out["exportedFiles"][0]["outputPath"].as_str().unwrap()).unwrap();
    assert!(!masked.contains("幻星舟") && !masked.contains("王总"));
}

#[test]
fn correct_term_in_same_scan_preserves_prior_batch() {
    use serde_json::{from_value, json};
    let dir = tempfile::tempdir().unwrap();
    let s = state(dir.path());
    create(&s);
    let path = dir.path().join("合成纠偏.txt");
    let source = "😀幻星舟签收，幻星舟复核。";
    fs::write(&path, source).unwrap();
    let add = |word: &str| {
        entity_add(
            &s,
            from_value(json!({"kind":"Person","full":word,"aliases":[]})).unwrap(),
        )
        .unwrap()
    };
    let old = add("幻星舟签收");
    let scan = json(
        &doc::doc_inspect_files(
            &s,
            from_value(json!({"paths":[path],"taskId":"scan"})).unwrap(),
            None,
        )
        .unwrap(),
    );
    let id = &scan["scanSessionId"];
    let context = |word: &str| {
        doc::project_context(
            &s,
            from_value(json!({"scanSessionId":id,"original":word,"limit":1})).unwrap(),
        )
    };
    let sample = context("幻星舟").unwrap();
    assert_eq!(sample["totalOccurrences"], 2);
    assert_eq!(sample["samples"].as_array().unwrap().len(), 1);
    let first = &sample["samples"][0];
    assert_eq!(first["fileName"], "合成纠偏.txt");
    assert_eq!(first["highlightStart"], 2);
    assert_eq!(first["highlightEnd"], 5);
    assert!(
        first["afterSnippet"]
            .as_str()
            .unwrap()
            .contains("自动分配代号")
    );
    assert_eq!(context("幻星州").unwrap()["totalOccurrences"], 0);
    assert_eq!(context(" ").unwrap_err().code, Code::InvalidInput);
    let export = |excluded: &[&str]| {
        let out = json(&doc::doc_export_masked(&s, from_value(json!({
            "scanSessionId":id,"taskId":"mask","amountMode":"Mask","scaleRiskConfirmed":false,
            "filePolicies":[],"excludedOriginals":excluded,"autoSuffixOnExists":true
        })).unwrap(),None).unwrap());
        out["exportedFiles"][0]["outputPath"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let prior = export(&[]);
    let new = add("幻星舟");
    entity_retire(&s, &old.entity_id).unwrap();
    let tag = context("幻星舟").unwrap()["previewTag"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        new.result
            .snapshot
            .entities
            .iter()
            .any(|e| e.id == new.entity_id)
    );
    assert_eq!(
        fs::read_to_string(export(&["幻星舟签收"])).unwrap(),
        source.replace("幻星舟", &tag)
    );
    let preview = json(
        &doc::doc_preview_restore(
            &s,
            from_value(json!({"source":{"kind":"File","path":prior},"taskId":"restore"})).unwrap(),
            None,
        )
        .unwrap(),
    );
    let saved = json(
        &doc::doc_save_restored(
            &s,
            from_value(json!({"restoreSessionId":preview["restoreSessionId"]})).unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(
        fs::read_to_string(saved["outputPath"].as_str().unwrap()).unwrap(),
        source
    );
    vault_lock(&s);
    assert_eq!(context("幻星舟").unwrap_err().code, Code::ProjectLocked);
}

#[test]
fn security_context_survives_desktop_registration() {
    use serde_json::{from_value, json};
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let s = state(dir.path());
    create(&s);
    let path = dir.path().join("合成证券.docx");
    let mut input = ZipArchive::new(Cursor::new(include_bytes!(
        "../../../../fixtures/ooxml/synthetic.docx"
    )))
    .unwrap();
    let mut output = ZipWriter::new(fs::File::create(&path).unwrap());
    let part = "word/document.xml";
    for i in 0..input.len() {
        let mut file = input.by_index(i).unwrap();
        if file.name().unwrap() != part {
            output.raw_copy_file(file).unwrap();
            continue;
        }
        let mut xml = String::new();
        file.read_to_string(&mut xml).unwrap();
        output
            .start_file(part, SimpleFileOptions::default())
            .unwrap();
        let extra = concat!(
            "<w:body><w:p><w:r><w:t>证券简称：云舟科技。</w:t></w:r></w:p>",
            "<w:p><w:r><w:t>云舟科技股份有限公司（以下简称“云舟科技”）。</w:t></w:r></w:p>",
            "<w:tbl><w:tblGrid><w:gridCol/></w:tblGrid>",
            "<w:tr><w:tc><w:p><w:r><w:t>股票代码</w:t></w:r></w:p></w:tc></w:tr>",
            "<w:tr><w:tc><w:p><w:r><w:t>688991</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"
        );
        output
            .write_all(xml.replacen("<w:body>", extra, 1).as_bytes())
            .unwrap();
    }
    drop(output.finish().unwrap());
    let inspection = json!(
        doc::doc_inspect_files(
            &s,
            from_value(json!({"paths":[path],"taskId":"scan"})).unwrap(),
            None
        )
        .unwrap()
    );
    let reg = entity_register_detected(
        &s,
        from_value(json!({"scanSessionId":inspection["scanSessionId"]})).unwrap(),
    )
    .unwrap();
    assert_eq!(reg.conflicts, 0, "不要在公司释义之前把证券简称抢登记为标识");
    let snapshot = vault_get_snapshot(&s).unwrap();
    for (word, tag) in [("云舟科技", "[公司A简称]"), ("688991", "[标识A]")] {
        assert!(
            snapshot
                .entities
                .iter()
                .flat_map(|e| &e.aliases)
                .any(|a| a.original == word && a.tag.as_deref() == Some(tag)),
            "项目登记请保留扫描片段的表头和同文件绑定 {word}"
        );
    }
    crate::settings::update(&s, from_value(json!({"memoryOnlyMode":true})).unwrap()).unwrap();
    let quick = doc::quick::inspect(
        &s,
        from_value(json!({"source":{"kind":"Files","paths":[path]},"taskId":"quick"})).unwrap(),
        None,
    )
    .unwrap();
    let mask = &quick["mask"];
    let request = json!({
        "quickSessionId":mask["quickSessionId"],"taskId":"export","filePolicies":[],
        "amountMode":"Mask","excludedOriginals":[],"includedPublicOriginals":[]
    });
    let result = doc::quick::export(&s, from_value(request).unwrap(), None, None).unwrap();
    let mut masked = ZipArchive::new(
        fs::File::open(result["exportedFiles"][0]["outputPath"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let mut xml = String::new();
    masked
        .by_name(part)
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(
        xml.contains("证券简称：[公司A简称]")
            && xml.contains("[标识A]")
            && !xml.contains("688991")
            && !xml.contains("云舟科技"),
        "极速导出应复用公司简称并替换表格代码"
    );
}
