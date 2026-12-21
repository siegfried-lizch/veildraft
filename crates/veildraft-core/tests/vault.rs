use std::{fs, path::Path};
use tempfile::tempdir;
use veildraft_core::{
    Error,
    model::{AmountMode, Form, GlobalRules, Kind, Project},
    remember::Remember,
    vault::{ExposeSecret, SecretString, Vault},
};

fn password() -> SecretString {
    SecretString::from("synthetic-v1-only")
}

#[test]
fn both_keys_history_integrity_and_stale_writers() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("project");
    let mut p = Project::new("合成金库".into()).unwrap();
    p.add(
        Kind::Company,
        "虚构蓝港公司".into(),
        vec![(Form::Short, "虚构蓝港".into())],
    )
    .unwrap();
    let mut rules = GlobalRules::default();
    rules.block.insert("合成密词".into());
    p.apply_rules(&rules).unwrap();
    let mut batch = p
        .begin_batch(AmountMode::Scale, "虚拟接收方".into())
        .unwrap();
    let k = batch.batch().factor;
    batch.add_file([12; 32]);
    p.export(batch).unwrap();
    let (mut v, code) = Vault::create(&dir, p, password()).unwrap();
    let master = fs::read(dir.join("master.age")).unwrap();
    assert!(master.starts_with(b"age-encryption.org/v1\n-> scrypt "));
    let identity: age::pq::Identity = code.expose_secret().parse().unwrap();
    let current = dir.join("project.age");
    let bytes = fs::read(&current).unwrap();
    let clear = age::decrypt(&identity, &bytes).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&clear).unwrap();
    assert_eq!(json["project"]["name"], "合成金库");
    assert!(
        !String::from_utf8(clear)
            .unwrap()
            .contains("AGE-SECRET-KEY-")
    );
    assert!(Vault::recover(&dir, age::pq::Identity::generate().to_string()).is_err());
    assert!(Vault::open(&dir, "wrong".into()).is_err());
    let mut stale = Vault::open(&dir, password()).unwrap();
    assert_eq!(stale.project().batches()[0].factor, k);
    let first = dir.join("history-00000000000000000001.age");
    fs::write(&first, b"unrelated").unwrap();
    assert!(v.save().is_err(), "备份冲突应保留当前版本");
    assert_eq!(fs::read(&current).unwrap(), bytes);
    fs::rename(&first, dir.join("other")).unwrap();
    for i in 1..=12 {
        v.project_mut()
            .add(Kind::Person, format!("虚构样例{i}"), vec![])
            .unwrap();
        v.save().unwrap();
    }
    assert!(matches!(stale.save(), Err(Error::Stale)));
    assert_eq!(v.revision(), 13);
    assert_eq!(fs::read(dir.join("other")).unwrap(), b"unrelated");
    let mut versions = vec![];
    for item in fs::read_dir(&dir).unwrap() {
        let item = item.unwrap();
        let data = fs::read(item.path()).unwrap();
        let raw = String::from_utf8_lossy(&data);
        for secret in [
            "合成金库",
            "虚构蓝港",
            "合成密词",
            "虚拟接收方",
            "Exported",
            password().expose_secret(),
            code.expose_secret(),
        ] {
            assert!(!raw.contains(secret), "主文件、备份和日志均不得漏出明文");
        }
        if item.file_name().to_string_lossy().starts_with("history-") {
            let clear = age::decrypt(&identity, &data).unwrap();
            let json: serde_json::Value = serde_json::from_slice(&clear).unwrap();
            versions.push(json["revision"].as_u64().unwrap());
        }
    }
    versions.sort();
    assert_eq!(versions, (3..=12).collect::<Vec<_>>());
    let mut recovered = Vault::recover(&dir, code.clone()).unwrap();
    let replaced = dir.join("history-00000000000000000003.age");
    fs::write(&replaced, b"unrelated").unwrap();
    recovered.save().unwrap();
    assert_eq!(
        fs::read(replaced).unwrap(),
        b"unrelated",
        "只清理摘要吻合的本项目备份"
    );
    *recovered.project_mut() = Project::new("无关项目".into()).unwrap();
    assert!(matches!(recovered.save(), Err(Error::Conflict { .. })));
    let primary = Vault::open(&dir, password()).unwrap();
    assert_eq!(primary.revision(), 14);
    assert_eq!(primary.project().events().len(), v.project().events().len());
    fs::rename(dir.join("master.age"), dir.join("unavailable")).unwrap();
    assert!(Vault::recover(&dir, code.clone()).is_ok());
    let mut damaged = fs::read(&current).unwrap();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&current, damaged).unwrap();
    assert!(Vault::recover(&dir, code).is_err());
}

#[test]
fn disabled_means_no_access_and_blank_password_cannot_create() {
    let missing = Path::new("no-such-vault");
    assert!(matches!(
        Remember::default().save(missing, password()),
        Err(Error::Credentials)
    ));
    assert!(matches!(
        Remember::default().open(missing),
        Err(Error::Credentials)
    ));
    let temp = tempdir().unwrap();
    let path = temp.path().join("blank");
    assert!(Vault::create(&path, Project::new("测试".into()).unwrap(), "  ".into()).is_err());
    assert!(!path.exists());
}

#[test]
fn concurrent_writers_commit_once_and_previous_snapshot_is_recoverable() {
    use std::sync::{Arc, Barrier};
    let root = tempdir().unwrap();
    let dir = root.path().join("writers");
    let (first, code) =
        Vault::create(&dir, Project::new("并发合成".into()).unwrap(), password()).unwrap();
    let second = Vault::recover(&dir, code.clone()).unwrap();
    let start = Arc::new(Barrier::new(2));
    let handles = [first, second]
        .into_iter()
        .enumerate()
        .map(|(i, mut session)| {
            let start = Arc::clone(&start);
            std::thread::spawn(move || {
                session
                    .project_mut()
                    .add(Kind::Person, format!("合成人员{i}"), vec![])
                    .unwrap();
                start.wait();
                session.save()
            })
        })
        .collect::<Vec<_>>();
    let outcomes: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        outcomes
            .iter()
            .filter(|r| matches!(r, Err(Error::Stale)))
            .count(),
        1
    );
    let live = Vault::recover(&dir, code.clone()).unwrap();
    assert_eq!(live.revision(), 2);
    assert_eq!(live.project().entities().len(), 1);
    let copy = root.path().join("snapshot");
    fs::create_dir(&copy).unwrap();
    fs::copy(
        dir.join("history-00000000000000000001.age"),
        copy.join("project.age"),
    )
    .unwrap();
    let prior = Vault::recover(&copy, code).unwrap();
    assert_eq!(prior.revision(), 1);
    assert_eq!(prior.project().id(), live.project().id());
    assert!(prior.project().entities().is_empty());
}

#[cfg(windows)]
#[test]
fn personal_device_dpapi_is_opt_in() {
    let root = tempdir().unwrap();
    let dir = root.path().join("personal");
    let (vault, _) =
        Vault::create(&dir, Project::new("合成记密".into()).unwrap(), password()).unwrap();
    let cache = dir.join("password.dpapi");
    assert!(!cache.exists());
    let opt = Remember::PersonalDevice;
    opt.save(&dir, password()).unwrap();
    let blob = fs::read(&cache).unwrap();
    assert!(!String::from_utf8_lossy(&blob).contains(password().expose_secret()));
    assert_eq!(opt.open(&dir).unwrap().project().id(), vault.project().id());
    Remember::forget(&dir).unwrap();
    assert!(!cache.exists());
    assert!(opt.open(&dir).is_err());
}

#[test]
fn failed_publication_rolls_back_under_vault_lock() {
    let root = tempdir().unwrap();
    let path = root.path().join("publish");
    let (mut v, _) =
        Vault::create(&path, Project::new("合成事务".into()).unwrap(), password()).unwrap();
    let old = fs::read(path.join("project.age")).unwrap();
    let revision = v.revision();
    v.project_mut()
        .add(Kind::Company, "合成观澜测试公司".into(), vec![])
        .unwrap();
    let err = v
        .save_and_publish(|| {
            assert_ne!(fs::read(path.join("project.age"))?, old);
            Err(std::io::ErrorKind::AlreadyExists.into())
        })
        .unwrap_err();
    assert!(matches!(err, Error::Io(_)));
    assert_eq!(v.revision(), revision);
    assert_eq!(fs::read(path.join("project.age")).unwrap(), old);
    assert!(
        Vault::open(&path, password())
            .unwrap()
            .project()
            .entities()
            .is_empty()
    );
    v.save().unwrap();
    assert_eq!(v.revision(), revision + 1);
}
