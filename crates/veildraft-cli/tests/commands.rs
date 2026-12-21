use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use veildraft_core::{
    model::{Form, GlobalRules, Kind, Project},
    vault::{ExposeSecret, Vault},
};

fn run(cmd: &str, args: &[&Path], secret: &str) -> bool {
    let mut child = Command::new(env!("CARGO_BIN_EXE_veildraft-cli"))
        .arg(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !secret.is_empty() {
        writeln!(child.stdin.take().unwrap(), "{secret}").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    for bytes in [out.stdout, out.stderr] {
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains("星屿零号")
                && !text.contains("AGE-SECRET-KEY-")
                && !text.contains("synthetic-password")
        );
    }
    out.status.success()
}

#[test]
fn encrypted_project_cli_roundtrip_and_failure_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("synthetic");
    let mut p = Project::new("合成回归项目".into()).unwrap();
    p.add(
        Kind::Company,
        "星屿零号示例公司".into(),
        vec![
            (Form::Short, "星屿零号".into()),
            (Form::English, "Fictional Isle Zero".into()),
        ],
    )
    .unwrap();
    p.add(Kind::Person, "虚拟人甲".into(), vec![]).unwrap();
    let mut rules = GlobalRules::default();
    rules.block.insert("合成密词".into());
    rules.allow.insert("公开示例".into());
    p.apply_rules(&rules).unwrap();
    let pass = "synthetic-password";
    let (_, code) = Vault::create(&dir, p, pass.into()).unwrap();
    let key = code.expose_secret();
    let input = Path::new("../../fixtures/v1.txt");
    let expected = Path::new("../../fixtures/v1.masked.txt");
    let masked = tmp.path().join("masked");
    let restored = tmp.path().join("restored");
    assert!(run("mask", &[&dir, input, &masked], pass));
    assert!(run("compare", &[expected, &masked], ""));
    assert!(run("scan", &[&dir, &masked], key));
    assert!(!run("scan", &[&dir, input], key));
    assert!(run("restore", &[&dir, &masked, &restored], key));
    assert!(run("compare", &[input, &restored], ""));
    assert!(!run("compare", &[&masked, &restored], ""));
    assert!(!run("mask", &[&dir, input, &restored], ""));
    assert_eq!(fs::read(&restored).unwrap(), fs::read(input).unwrap());
    let leaked = tmp.path().join("leaked");
    fs::write(&leaked, "星 屿 零号").unwrap();
    let folded = tmp.path().join("folded");
    let folded_back = tmp.path().join("folded-back");
    assert!(run("mask", &[&dir, &leaked, &folded], key));
    assert!(!fs::read_to_string(&folded).unwrap().contains("星"));
    assert!(run("restore", &[&dir, &folded, &folded_back], key));
    assert_eq!(fs::read(&folded_back).unwrap(), fs::read(&leaked).unwrap());
    assert_eq!(Vault::recover(&dir, code.clone()).unwrap().revision(), 5);
    let doc = tmp.path().join("v1_脱敏.txt");
    let original = tmp.path().join("v1_还原.txt");
    assert!(run("doc-mask", &[&dir, input, &doc], key));
    assert!(run("doc-scan", &[&dir, &doc], key));
    assert!(run("doc-restore", &[&dir, &doc, &original], key));
    assert!(run("compare", &[input, &original], ""));
}

#[test]
fn document_commands_persist_before_publication_and_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("vault");
    let mut p = Project::new("合成项目".into()).unwrap();
    p.add(Kind::Company, "虚构Q7样本".into(), vec![]).unwrap();
    let (_, code) = Vault::create(&dir, p, "synthetic-password".into()).unwrap();
    let key = code.expose_secret();
    for ext in ["docx", "xlsx", "txt"] {
        let source = tmp.path().join(format!("原件.{ext}"));
        let masked = tmp.path().join(format!("原件_脱敏.{ext}"));
        let restored = tmp.path().join(format!("原件_还原.{ext}"));
        let report = tmp.path().join(format!("核验-{ext}.json"));
        let flag = format!("--report={}", report.display());
        if ext == "txt" {
            fs::write(&source, "虚构Q7样本，货款120元\r\n").unwrap();
        } else {
            fs::copy(format!("../../fixtures/ooxml/synthetic.{ext}"), &source).unwrap();
        }
        let original = fs::read(&source).unwrap();
        assert!(run("doc-inspect", &[&dir, &source], key));
        assert!(run(
            "doc-mask",
            &[&dir, &source, &masked, Path::new("--mask-revisions")],
            key
        ));
        assert!(!run("doc-mask", &[&dir, &source, &masked], key));
        assert!(run("doc-scan", &[&dir, &masked], key));
        assert!(run(
            "doc-restore",
            &[&dir, &masked, &restored, Path::new(&flag)],
            key
        ));
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert_eq!(summary["totalSuspectCount"], 0);
        assert!(summary["totalExactCount"].as_u64().unwrap() > 0);
        assert_eq!(fs::read(&source).unwrap(), original);
        if ext == "txt" {
            assert_eq!(fs::read(&restored).unwrap(), original)
        }
        if let Some(path) = std::env::var_os("VEILDRAFT_SYNTHETIC_OUTPUT") {
            for f in [masked, restored] {
                let dest = Path::new(&path).join(f.file_name().unwrap());
                veildraft_core::storage::write_new(&dest, &fs::read(f).unwrap()).unwrap();
            }
        }
    }
    assert_eq!(
        Vault::recover(&dir, code)
            .unwrap()
            .project()
            .batches()
            .len(),
        3
    );
}
