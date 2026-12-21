use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{Cursor, Read},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;
use veildraft_core::{
    Error,
    document::*,
    model::{Kind as EntityKind, Project},
};
use zip::ZipArchive;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub file: String,
    pub client: String,
    pub features: Vec<String>,
    pub sha256: String,
    // 正文预埋要求还原，清理掉的属性和隐藏数据只检查不泄露。
    pub terms: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
    #[serde(default)]
    pub keep_images: bool,
    #[serde(default)]
    pub correct_company: Option<[String; 2]>,
}

fn fold(s: &str) -> String {
    s.nfkc()
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}' | '\u{ad}'
                )
        })
        .collect()
}

// 独立于产品闸门检查容器、解压部件、可见文本跨 run 及内嵌表。
fn collect(data: &[u8], path: &str, words: &[String], hits: &mut BTreeSet<String>, depth: usize) {
    assert!(depth <= 4, "超出测试语料嵌套上限");
    let xml = path.ends_with(".xml") || path.ends_with(".rels") || path.ends_with(".vml");
    let text = if xml {
        let doc = roxmltree::Document::parse(std::str::from_utf8(data).unwrap()).unwrap();
        let mut visible = String::new();
        let mut attrs = String::new();
        for node in doc.descendants() {
            if node.is_text() {
                visible.push_str(node.text().unwrap_or_default());
            }
            for attr in node.attributes() {
                attrs.push('|');
                attrs.push_str(attr.value());
            }
        }
        fold(&format!("{visible}|{attrs}"))
    } else if path == "TXT" {
        fold(&String::from_utf8_lossy(data))
    } else {
        String::new()
    };
    for w in words {
        let wide: Vec<_> = w.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if text.contains(&fold(w))
            || data.windows(w.len()).any(|a| a == w.as_bytes())
            || data.windows(wide.len()).any(|a| a == wide)
            || {
                let be: Vec<_> = w.encode_utf16().flat_map(u16::to_be_bytes).collect();
                data.windows(be.len()).any(|a| a == be)
            }
        {
            hits.insert(format!("{path}={w}"));
        }
    }
    if path == "ZIP" || path.to_ascii_lowercase().ends_with(".xlsx") {
        let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            collect(
                &b,
                &format!("{path}/{}", f.name().unwrap()),
                words,
                hits,
                depth + 1,
            );
        }
    }
}
pub fn matches(data: &[u8], words: &[String]) -> BTreeSet<String> {
    let mut hits = BTreeSet::new();
    collect(
        data,
        if data.starts_with(b"PK") {
            "ZIP"
        } else {
            "TXT"
        },
        words,
        &mut hits,
        0,
    );
    hits
}
pub fn missing(data: &[u8], words: &[String]) -> Vec<String> {
    let hits = matches(data, words);
    words
        .iter()
        .filter(|w| !hits.iter().any(|s| s.ends_with(&format!("={w}"))))
        .cloned()
        .collect()
}
fn explain(stage: &str, e: Error) -> String {
    match e {
        Error::Leaks(leaks) => {
            let parts: BTreeSet<_> = leaks
                .iter()
                .map(|l| format!("{} {} ×{}", l.part, l.tag, l.count))
                .collect();
            format!(
                "{stage}拦截 {}",
                parts.into_iter().collect::<Vec<_>>().join("、")
            )
        }
        other => format!("{stage}失败 {other:?}"),
    }
}
pub fn run_with(
    case: &Case,
    data: &[u8],
    model: Option<&dyn veildraft_core::ner::EntityModel>,
) -> Result<(), String> {
    let format = Format::parse(&case.file).unwrap();
    let words: Vec<_> = case.terms.iter().chain(&case.remove).cloned().collect();
    assert!(!case.terms.is_empty() && words.iter().all(|w| !fold(w).is_empty()));
    let mut policy = Policy {
        images: Some(if case.keep_images {
            Images::KeepConfirmed
        } else {
            Images::Remove
        }),
        revisions: Some(Revisions::Mask),
        ..Default::default()
    };
    let mut p = Project::new("合成建库".into()).unwrap();
    let initial = Input {
        format,
        data,
        policy: &policy,
    };
    let mut scan = p
        .doc_inspect_files(&[initial])
        .remove(0)
        .map_err(|e| explain("扫描", e))?;
    let visible = scan
        .fragments
        .iter()
        .map(|f| f.text.as_str())
        .collect::<String>();
    let source = if format == Format::Pdf {
        visible.as_bytes()
    } else {
        data
    };
    let absent = missing(source, &words);
    assert!(absent.is_empty(), "{} 预埋词未核实 {absent:?}", case.file);
    for sheet in &scan.risks.sheets {
        for (col, c) in &sheet.columns {
            if c.suggested && c.count > 0 {
                policy
                    .columns
                    .entry(sheet.name.clone())
                    .or_default()
                    .insert(col.clone());
            }
        }
    }
    let mut plan = MaskPlan::new(&p).map_err(|e| explain("建计划", e))?;
    if let Some(model) = model {
        // 跟随桌面 append_hints，使用实际规则检测结果融合，未勾选的提示不得自动登记。
        let mut calls = 0;
        let mut hints = 0;
        for f in &mut scan.fragments {
            if f.text.chars().nth(1).is_none() || collision(&f.text) {
                continue;
            }
            let extra = model
                .predict(&f.text, &|| false)
                .map_err(|e| explain("本地模型推理", e))?;
            let reviewed = p
                .rescreen(&f.text, &mut f.candidates, model, extra)
                .map_err(|e| explain("本地模型融合", e))?;
            assert!(reviewed.iter().all(|h| h.hit.review));
            hints += reviewed.len();
            calls += 1;
        }
        veildraft_core::ner::prefer_strong_people(
            &mut scan
                .fragments
                .iter_mut()
                .map(|f| (f.text.as_str(), &mut f.candidates))
                .collect::<Vec<_>>(),
        );
        assert!(calls > 0, "{} 未实际运行本地模型", case.file);
        println!("{} 本地模型推理 {calls} 段，融合提示 {hints}", case.file);
    }
    plan.include(scan.file, &scan.fragments)
        .map_err(|e| explain("登记", e))?;
    if let Some([old, new]) = &case.correct_company
        && let Some((e, _)) = plan.find(old)
    {
        plan.edit(
            plan.version(),
            PlanEdit::RenameFull(e.id, new.clone(), EntityKind::Company),
        )
        .map_err(|e| explain("更正", e))?;
    }
    let input = Input {
        format,
        data,
        policy: &policy,
    };
    let out = plan
        .preview(&p, &[input], &Options::default())
        .and_then(|preview| preview.commit(&mut p))
        .map_err(|e| explain("导出", e))?
        .files
        .remove(0);
    let hits = matches(&out.data, &words);
    let restored = p.doc_preview_restore(
        Input {
            format: out.format,
            data: &out.data,
            policy: &Policy::default(),
        },
        Selection::default(),
    );
    let back = match restored {
        Err(e) => explain("还原", e),
        Ok(r) => {
            let lost = missing(&r.data, &case.terms);
            if lost.is_empty() {
                // 用回传字节重新读取正文，核对每个改写位置，含嵌套表格的每个数值。
                let back = p
                    .doc_inspect_files(&[Input {
                        format: out.format,
                        data: &r.data,
                        policy: &Policy::default(),
                    }])
                    .remove(0)
                    .map_err(|e| explain("还原复读", e))?;
                let mut bad = vec![];
                for diff in out.diff.iter().filter(|d| d.count > 0) {
                    if !back
                        .fragments
                        .iter()
                        .any(|b| b.location == diff.location && b.text == diff.before)
                    {
                        bad.push(diff.location.as_str());
                    }
                }
                if bad.is_empty() {
                    String::new()
                } else {
                    format!("还原片段不一致 {bad:?}")
                }
            } else {
                format!("还原缺词 {lost:?}")
            }
        }
    };
    if !hits.is_empty() {
        return Err(format!(
            "导出残留 {} {back}",
            hits.into_iter().collect::<Vec<_>>().join("、")
        ));
    }
    if !back.is_empty() {
        return Err(back);
    }
    Ok(())
}
pub fn corpus() -> Vec<(Case, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("fixtures/office-corpus").is_dir())
        .unwrap()
        .join("fixtures/office-corpus");
    let cases: Vec<Case> =
        serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(cases.len(), 47);

    let mut digests = BTreeSet::new();
    let mut samples = vec![];
    let names: BTreeSet<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".pdf") || Format::parse(f).is_ok())
        .collect();
    assert_eq!(names, cases.iter().map(|c| c.file.clone()).collect());
    for case in cases {
        assert_eq!(
            Path::new(&case.file).file_name().unwrap(),
            case.file.as_str()
        );
        assert!(!case.features.is_empty() && !case.client.is_empty());
        let data = std::fs::read(root.join(&case.file)).unwrap();
        assert_eq!(
            Sha256::digest(&data)
                .iter()
                .map(|x| format!("{x:02x}"))
                .collect::<String>(),
            case.sha256,
            "{}",
            case.file
        );
        assert!(digests.insert(case.sha256.clone()));
        samples.push((case, data));
    }
    samples
}
