use super::*;
use crate::{
    document::{Options, Selection},
    model::{Form, Kind},
};
fn payload() -> QuickBatchPayload {
    let mut p = Project::new("合成项目".into()).unwrap();
    p.add(
        Kind::Company,
        "虚构Q7样本".into(),
        vec![(Form::Short, "合成简称".into())],
    )
    .unwrap();
    let e = p
        .doc_export_masked(
            &[Input {
                format: Format::Txt,
                data: "虚构Q7样本与合成简称共计12345元。".as_bytes(),
                policy: &Default::default(),
            }],
            &Options::default(),
        )
        .unwrap();
    QuickBatchPayload::new(
        p,
        &e,
        InputKind::Text,
        "合成隐私标题".into(),
        Retention::default(),
    )
    .unwrap()
}
#[test]
fn codes_thresholds_and_conversion() {
    for _ in 0..128 {
        let code = short_code().unwrap();
        assert_eq!(
            parse_code(Path::new(&format!("合成_脱敏_{code}_2.docx"))),
            Some(code)
        );
    }
    assert!(parse_code(Path::new("样例_脱敏_L0IO.xlsx")).is_none());
    assert!(quick_format("示例.PDF").is_err());
    let mut a = payload();
    let mut b = payload();
    a.meta.short_code = "K7Q2".into();
    b.meta.short_code = "K7Q3".into();
    let returned = a.masked[0].replace('[', "【").replace(']', "】");
    let batches = [a, b];
    let query = [(None, returned.clone())];
    assert!(locate(&query, true, &batches).0 == Resolution::AmbiguousNeedPick);
    let (resolution, hits) = locate(&[(Some("K7Q3".into()), returned)], false, &batches);
    assert!(
        resolution == Resolution::UniqueHighConfidence
            && hits[0].index == 1
            && hits[0].percent == 100
    );
    let p = &batches[0];
    let copy = p.convert("新合成项目".into()).unwrap();
    assert_ne!(copy.id(), p.project().id());
    assert_eq!(
        serde_json::to_value(copy.entities()).unwrap(),
        serde_json::to_value(p.project().entities()).unwrap()
    );
    let restored = copy
        .doc_preview_restore(
            Input {
                format: Format::Txt,
                data: p.masked[0].as_bytes(),
                policy: &Default::default(),
            },
            Selection::default(),
        )
        .unwrap();
    assert_eq!(
        restored.data,
        "虚构Q7样本与合成简称共计12345元。".as_bytes()
    );
    assert_eq!(p.meta.expires_at, Some(p.meta.created_at + 604800));
}
#[cfg(any(target_os = "macos", windows))]
#[test]
fn disk_private_foreign_expiry_and_erasure_order() {
    use crate::remember::{Scope, system};
    use std::fs;
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let data = dir.path();
    let mut a = payload();
    let mut b = payload();
    save_batch(data, &mut a).unwrap();
    save_batch(data, &mut b).unwrap();
    let folder = data.join("quick").join(&a.meta.batch_id);
    let bytes = fs::read(folder.join("meta.json")).unwrap();
    let json: serde_json::Value = decode(&bytes).unwrap();
    assert_eq!(json.as_object().unwrap().len(), 8);
    assert!(!String::from_utf8(bytes).unwrap().contains("合成"));
    assert!(
        fs::read(folder.join("payload.age"))
            .unwrap()
            .starts_with(b"age-encryption.org/v1")
    );
    let key = system::load(Scope::Batch, &folder, &a.meta.batch_id).unwrap();
    let other = system::load(
        Scope::Batch,
        &data.join("quick").join(&b.meta.batch_id),
        &b.meta.batch_id,
    )
    .unwrap();
    assert!(*key != *other);
    let host = data.join("host-id.json");
    let original = fs::read(&host).unwrap();
    fs::write(
        &host,
        format!(r#"{{"hostId":"{}"}}"#, hex(model::random_id().unwrap())),
    )
    .unwrap();
    assert!(load_batch(data, &a.meta).is_err());
    assert_eq!(purge(data, u64::MAX, Retention::Days7, false).unwrap(), 0);
    fs::write(host, original).unwrap();
    assert_eq!(
        purge(data, a.meta.created_at + 604799, Retention::Days7, false).unwrap(),
        0
    );
    fs::write(folder.join("占用"), b"").unwrap();
    assert!(matches!(shred(data, &a.meta), Err(Error::Cleanup)));
    assert!(system::load(Scope::Batch, &folder, &a.meta.batch_id).is_err());
    assert_eq!(
        purge(data, b.meta.created_at + 604800, Retention::Days7, false).unwrap(),
        1
    );
    assert!(list(data).unwrap().is_empty());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn encrypted_rules_migrate_without_plaintext_fallback() {
    use crate::remember::{Scope, system};
    use std::fs;
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let data = root.path();
    let old = data.join("global-rules.json");
    fs::write(&old, r#"{"allow":["合成公开词"],"block":["合成密词"]}"#).unwrap();
    let rules = load_rules(data, true).unwrap();
    assert!(rules.block.contains("合成密词") && !old.exists());
    let encrypted = fs::read(data.join("global-rules.age")).unwrap();
    assert!(encrypted.starts_with(b"age-encryption.org/v1"));
    assert!(!String::from_utf8_lossy(&encrypted).contains("合成密词"));
    let host: serde_json::Value = decode(&fs::read(data.join("host-id.json")).unwrap()).unwrap();
    system::forget(Scope::Rules, data, host["hostId"].as_str().unwrap()).unwrap();
    assert!(matches!(save_rules(data, &rules), Err(Error::Credentials)));
    assert_eq!(encrypted, fs::read(data.join("global-rules.age")).unwrap());
    assert!(!old.exists());
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn on_exit_and_shortening_are_scoped() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let data = root.path();
    let mut p = payload();
    p.retention = Retention::Manual;
    p.meta.expires_at = None;
    save_batch(data, &mut p).unwrap();
    let mut q = payload();
    q.retention = Retention::OnExit;
    q.meta.expires_at = None;
    save_batch(data, &mut q).unwrap();
    assert_eq!(purge(data, now(), Retention::Manual, true).unwrap(), 1);
    assert!(load_batch(data, &p.meta).is_ok());
    assert_eq!(
        purge(data, p.meta.created_at + 604800, Retention::Days7, false).unwrap(),
        1
    );
    assert!(check_destination(&std::env::temp_dir()).is_err());
}

#[test]
fn matching_does_not_guess_across_conflicting_tags() {
    let p = payload();
    let query = [(None, "【公司A】与【公司Z】重新商定授权范围".into())];
    let (result, _) = locate(&query, true, std::slice::from_ref(&p));
    assert!(
        result == Resolution::AmbiguousNeedPick,
        "只有部分代号重合时禁止按唯一文本批次自动还原"
    );
    let (result, hits) = locate(&[(None, "【公司A】确认".into())], true, &[p]);
    assert!(
        result == Resolution::UniqueHighConfidence && hits[0].basis == Basis::LatestTextFallback
    );
    assert_eq!(
        detect_flow(0, 0, true, Some(Direction::Restore)),
        "UnsupportedOnly"
    );
    assert_eq!(
        detect_flow(1, 1, false, Some(Direction::Restore)),
        "Restore"
    );
}
