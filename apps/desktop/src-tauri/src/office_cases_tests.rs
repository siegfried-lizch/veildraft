//! 合成语料经桌面命令层往返。Node 只计算生产界面默认策略，不加载 mock。
use super::*;
use crate::settings::Ner;
use std::{path::Path, process::Command, sync::Arc};
use veildraft_core::document;

#[path = "../../../../crates/veildraft-core/tests/office_cases/corpus.rs"]
#[allow(dead_code)] // 共用清单与独立探针，不在这里重复跑核心库的 run_with。
mod corpus;

fn policies(files: &Value) -> Value {
    let out = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["--input-type=module","-e",
            "import {defaultPolicies} from '../src/lib/risks.ts'; console.log(JSON.stringify(Object.values(defaultPolicies(JSON.parse(process.argv[1])))))"])
        .arg(files.to_string()).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn read_fragments(path: &str) -> Vec<document::Fragment> {
    let p = veildraft_core::model::Project::new("合成核对".into()).unwrap();
    p.doc_inspect_files(&[document::Input {
        format: document::Format::parse(path).unwrap(),
        data: &fs::read(path).unwrap(),
        policy: &Default::default(),
    }])
    .remove(0)
    .unwrap()
    .fragments
}

fn setup_mode(fast: bool) -> (tempfile::TempDir, AppState) {
    if fast {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let data = dir.path().join("data");
        fs::create_dir(&data).unwrap();
        let s = AppState::new(Boot {
            data: Ok(data),
            self_check: true,
            mode: StorageMode::Standard,
        });
        crate::settings::update(&s, req(json!({"memoryOnlyMode":true}))).unwrap();
        (dir, s)
    } else {
        setup()
    }
}

fn run_case(
    case: &corpus::Case,
    bytes: &[u8],
    fast: bool,
    model: Option<&crate::settings::LocalModel>,
    out: &Path,
) {
    let (dir, s) = setup_mode(fast);
    if let Some(m) = model {
        let mode = if std::env::var_os("VEILDRAFT_TEST_LARGE").is_some() {
            crate::settings::RecognitionMode::LocalLarge
        } else {
            crate::settings::RecognitionMode::LocalLite
        };
        *lock(&s.ner_status) = Ner::Ready(mode, m.clone());
    }
    let src = dir.path().join(&case.file);
    fs::write(&src, bytes).unwrap();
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
    assert_eq!(
        matches!(*lock(&s.ner_status), Ner::Ready(..)),
        model.is_some(),
        "禁止本地模型静默回退"
    );
    assert!(
        scan["files"][0]["blockingError"].is_null(),
        "{}",
        scan["files"][0]
    );
    let id = &scan[if fast {
        "quickSessionId"
    } else {
        "scanSessionId"
    }];
    let mut plan = scan["plan"].clone();
    if let Some([old, new]) = &case.correct_company {
        let e = plan["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["full"] == *old)
            .unwrap();
        plan=doc::mask_plan_update(&s,req(json!({"scanSessionId":id,"planVersion":plan["planVersion"],"action":"rename_full","entityId":e["entityId"],"original":new}))).unwrap();
        assert!(plan["entities"].as_array().unwrap().iter().any(|e| {
            e["full"] == *new
                && e["terms"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["original"] == case.terms[1] && t["selected"] == true)
        }));
    }
    let mut r = json!({"taskId":"export","filePolicies":policies(&scan["files"]),"amountMode":"Mask","planVersion":plan["planVersion"],"excludedOriginals":[],"includedPublicOriginals":[],"outputDir":dir.path()});
    let mut segments = vec![];
    let result = if fast {
        r["quickSessionId"] = id.clone();
        quick::export(&s, req(r), None, None).unwrap()
    } else {
        r["scanSessionId"] = id.clone();
        r["scaleRiskConfirmed"] = false.into();
        let mut preview = r.clone();
        preview["targetFileId"] = scan["files"][0]["fileId"].clone();
        let v = json!(doc::doc_preview_mask(&s, req(preview)).unwrap());
        assert_eq!(v["pendingBlockers"], json!([]));
        segments = v["segments"].as_array().unwrap().clone();
        assert!(!segments.is_empty());
        json!(doc::doc_export_masked(&s, req(r), None).unwrap())
    };
    let path = result["exportedFiles"][0]["outputPath"].as_str().unwrap();
    let data = fs::read(path).unwrap();
    let mut words: Vec<_> = case.terms.iter().chain(&case.remove).cloned().collect();
    for e in plan["entities"].as_array().unwrap() {
        for t in e["terms"].as_array().unwrap() {
            if t["selected"] == true {
                words.push(t["original"].as_str().unwrap().to_owned());
            }
        }
    }
    assert_eq!(corpus::matches(&data, &words), Default::default());
    let saved = if fast {
        let flow = inspect(Path::new(path));
        assert_eq!(flow["restore"]["resolution"], "UniqueHighConfidence");
        quick::save(&s,req(json!({"quickRestoreSessionId":flow["restore"]["restorePreview"]["quickRestoreSessionId"]}))).unwrap()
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
    let back = saved["outputPath"].as_str().unwrap();
    assert!(corpus::missing(&fs::read(back).unwrap(), &case.terms).is_empty());
    let restored = read_fragments(back);
    let masked = read_fragments(path);
    if fast {
        // 项目模式已按预览逐位置比对，极速还原正文与数值也必须相同。
        let project = out
            .with_file_name("project")
            .join("restored")
            .join(&case.file);
        let expected = read_fragments(project.to_str().unwrap());
        assert_eq!(expected.len(), restored.len());
        for (actual, original) in restored.iter().zip(expected) {
            assert_eq!(actual.location, original.location);
            assert_eq!(actual.text, original.text);
        }
    }
    for seg in segments {
        for (parts, key) in [(&masked, "after"), (&restored, "before")] {
            assert!(
                parts
                    .iter()
                    .any(|f| seg["location"] == f.location && seg[key] == f.text),
                "核对 {key} 失败 {seg}"
            );
        }
    }
    assert_eq!(fs::read(&src).unwrap(), bytes);
    for (kind, file) in [("masked", path), ("restored", back)] {
        let folder = out.join(kind);
        fs::create_dir_all(&folder).unwrap();
        fs::copy(
            file,
            folder.join(Path::new(&case.file).with_extension(Path::new(file).extension().unwrap())),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "需要 Node、PDFium 与双模型目录，产物仅限清单校验通过的合成样件"]
fn desktop_office_e2e() {
    document::bind_pdfium(Path::new(
        &std::env::var_os("VEILDRAFT_TEST_PDFIUM").unwrap(),
    ))
    .unwrap();
    let model: crate::settings::LocalModel = Arc::new(
        veildraft_ner::LocalModel::load(
            Path::new(&std::env::var_os("VEILDRAFT_TEST_NER").unwrap()),
            if std::env::var_os("VEILDRAFT_TEST_LARGE").is_some() {
                veildraft_ner::Variant::Large
            } else {
                veildraft_ner::Variant::Lite
            },
        )
        .unwrap(),
    );
    let cases = corpus::corpus();
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target");
    let root = tempfile::Builder::new()
        .prefix("desktop-e2e-")
        .tempdir_in(target)
        .unwrap()
        .keep();
    println!("合成文件目录 {}", root.display());
    for (label, m) in [("rules", None), ("model", Some(&model))] {
        for (mode, fast) in [("project", false), ("quick", true)] {
            for (case, data) in &cases {
                if fast && case.file.ends_with(".pdf") {
                    continue;
                }
                println!("{label} {mode} {}", case.file);
                run_case(case, data, fast, m, &root.join(label).join(mode));
            }
        }
    }
}

#[path = "plan_conflicts_tests.rs"]
mod plan_conflicts;
