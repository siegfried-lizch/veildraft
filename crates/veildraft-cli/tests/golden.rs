use std::process::Command;

#[test]
fn cli_verifies_golden_roundtrip() {
    let output = Command::new(env!("CARGO_BIN_EXE_veildraft-cli"))
        .arg("self-check")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, "合成样例往返通过\n".as_bytes());
}

#[test]
fn refuses_file_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_veildraft-cli"))
        .args(["self-check", "example.txt"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn regions_require_explicit_selection_across_vault_reopens() {
    use std::{fs, io::Write, process::Stdio};
    use veildraft_core::{model::Project, vault::Vault};
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let vault = dir.join("vault");
    Vault::create(
        &vault,
        Project::new("合成".into()).unwrap(),
        "合成口令".to_string().into(),
    )
    .unwrap();
    let run = |cmd: &str, src: &str, dst: &str, flags: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_veildraft-cli"))
            .arg(cmd)
            .arg(&vault)
            .arg(dir.join(src))
            .arg(dir.join(dst))
            .args(flags)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all("合成口令\n".as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        fs::read(dir.join(dst)).unwrap()
    };
    let raw = "合成项目位于浙江省，江苏省。\r\n".as_bytes();
    fs::write(dir.join("in.txt"), raw).unwrap();
    assert_eq!(
        run("doc-mask", "in.txt", "out.txt", &["--region=浙江省"]),
        "合成项目位于[地区A]，江苏省。\r\n".as_bytes()
    );
    assert_eq!(run("doc-restore", "out.txt", "back.txt", &[]), raw);
    assert_eq!(run("doc-mask", "in.txt", "kept.txt", &[]), raw);
}

#[test]
fn pptx_csv_vault_roundtrip_and_leak_gate() {
    use std::{fs, io::Write, process::Stdio};
    use veildraft_core::{
        model::{Kind, Project},
        vault::Vault,
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let vault = root.join("vault");
    let mut project = Project::new("合成".into()).unwrap();
    project
        .add(Kind::Company, "虚构Q7样本".into(), vec![])
        .unwrap();
    Vault::create(&vault, project, "合成口令".to_string().into()).unwrap();
    let run = |cmd: &str, src: &str, dest: Option<&str>, flags: &[&str], ok: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_veildraft-cli"))
            .arg(cmd)
            .arg(&vault)
            .arg(root.join(src))
            .args(dest.map(|path| root.join(path)))
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all("合成口令\n".as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.success(),
            ok,
            "{cmd} {src} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if !ok {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("文档中仍有未替换的敏感原文"),
                "{src} {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    };
    for (ext, data, flag) in [
        (
            "pptx",
            include_bytes!("../../../fixtures/ooxml/synthetic.pptx").as_slice(),
            "--keep-images-confirmed",
        ),
        (
            "csv",
            include_bytes!("../../../fixtures/ooxml/synthetic.csv").as_slice(),
            "--column=CSV!B",
        ),
    ] {
        let original = format!("original.{ext}");
        let masked = format!("masked.{ext}");
        let restored = format!("restored.{ext}");
        fs::write(root.join(&original), data).unwrap();
        run("doc-mask", &original, Some(&masked), &[flag], true);
        assert_ne!(fs::read(root.join(&masked)).unwrap(), data);
        run("doc-scan", &masked, None, &[], true);
        run("doc-restore", &masked, Some(&restored), &[], true);
        assert_eq!(fs::read(root.join(&restored)).unwrap(), data);
        // 对已通过结构检查的外发件追加原文，覆盖 CSV 字段、ZIP 尾部注释两条路径。
        let mut leaked = fs::read(root.join(&masked)).unwrap();
        let word = "虚构Q7样本".as_bytes();
        if ext == "pptx" {
            let end = leaked.len();
            assert_eq!(&leaked[end - 22..end - 18], b"PK\x05\x06");
            leaked[end - 2..].copy_from_slice(&(word.len() as u16).to_le_bytes());
        } else {
            leaked.extend_from_slice(b",,,,");
        }
        leaked.extend_from_slice(word);
        fs::write(root.join(&masked), leaked).unwrap();
        run("doc-scan", &masked, None, &[], false);
    }
}
