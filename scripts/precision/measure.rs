// 由 precision-bench.py 在两份临时源码快照中用相同的 release 参数构建。
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, env, fs, path::PathBuf, time::Instant};
use veildraft_core::{
    document::{self, Format, Images, Input, MaskPlan, Options, Policy, Revisions, Selection},
    model::{Kind, Project},
    ner::{EntityModel, Prediction, prefer_strong_people},
};
use veildraft_ner::{LocalModel, Variant};

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn digest(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args().nth(1).unwrap();
    let expected: usize = env::args().nth(2).unwrap().parse()?;
    let format = Format::parse(&path)?;
    let policy = Policy {
        images: Some(Images::KeepConfirmed),
        revisions: Some(Revisions::Mask),
        ..Default::default()
    };
    let start = Instant::now();
    if format == Format::Pdf {
        document::bind_pdfium(&PathBuf::from(
            env::var_os("VEILDRAFT_TEST_PDFIUM").unwrap(),
        ))?;
    }
    let dir = PathBuf::from(env::var_os("VEILDRAFT_TEST_NER").unwrap());
    let model = LocalModel::load(&dir, Variant::Large)?;
    let init = ms(start);
    for cold in [true, false] {
        let total = if cold { start } else { Instant::now() };
        let t = Instant::now();
        let data = fs::read(&path)?;
        let src = Input {
            data: &data,
            format,
            policy: &policy,
        };
        let mut project = Project::new("合成评测".into())?;
        project.add(Kind::Company, "虚构Q7样本".into(), vec![])?;
        let mut report = project.doc_inspect_files(&[src]).pop().unwrap()?;
        let inspect = ms(t);
        let t = Instant::now();
        let mut cache = BTreeMap::<&str, Vec<Prediction>>::new();
        let mut predict_batch = model.batch_predictor();
        let mut fingerprint = Vec::new();
        let mut windows = 0;
        let mut unique_fragments = 0;
        let mut predict = 0.0;
        let mut chars = 0;
        let mut tp = 0;
        let mut fp = 0;
        let mut gold = 0;
        // 与桌面核对入口一样，相同片段只推理一次。复筛始终逐片段执行。
        for (i, f) in report.fragments.iter_mut().enumerate() {
            let text = f.text.as_str();
            chars += text.chars().count();
            if text.chars().nth(1).is_none() || document::collision(text) {
                continue;
            }
            let mut predictions = vec![];
            if !text
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'+' | b'-' | b'%' | b' '))
            {
                if let std::collections::btree_map::Entry::Vacant(e) = cache.entry(text) {
                    unique_fragments += 1;
                    windows += 1 + text.chars().count().saturating_sub(124).div_ceil(100);
                    let tick = Instant::now();
                    e.insert(predict_batch(text, &|| false)?);
                    predict += ms(tick);
                }
                predictions = cache[text].clone();
            }
            for p in &predictions {
                fingerprint.push(json!([
                    i,
                    "raw",
                    p.range.start,
                    p.range.end,
                    p.label,
                    p.score.to_bits()
                ]));
            }
            for h in project.rescreen(text, &mut f.candidates, &model, predictions)? {
                fingerprint.push(json!([
                    i,
                    "hint",
                    h.hit.start,
                    h.hit.end,
                    h.hit.kind,
                    h.conflict
                ]));
            }
        }
        drop(predict_batch);
        drop(cache);
        prefer_strong_people(
            &mut report
                .fragments
                .iter_mut()
                .map(|f| (f.text.as_str(), &mut f.candidates))
                .collect::<Vec<_>>(),
        );
        // 只给合成正文打分。沿用的 Office 载体仍进入全量摘要、替换与还原校验。
        for (i, f) in report.fragments.iter().enumerate() {
            let mut labels = vec![];
            for (word, kind) in [
                ("星涧制造有限公司", "org"),
                ("林若弦", "person"),
                ("中国人民银行", "public"),
            ] {
                labels.extend(
                    f.text
                        .match_indices(word)
                        .map(|(a, w)| (a, a + w.len(), kind)),
                );
            }
            let labelled = !labels.is_empty();
            gold += labels.len();
            for h in &f.candidates.hits {
                fingerprint.push(json!([i, "hit", h.start, h.end, h.kind, h.review]));
                if labelled {
                    if let Some(j) = labels.iter().position(|x| *x == (h.start, h.end, h.kind)) {
                        labels.swap_remove(j);
                        tp += 1;
                    } else {
                        fp += 1;
                    }
                }
            }
        }
        let review = ms(t);
        assert_eq!(gold, 3 * expected, "正文标注丢失");
        assert_eq!(tp, gold, "正文漏报");
        assert_eq!(fp, 0, "正文误报");
        let t = Instant::now();
        let mut plan = MaskPlan::new(&project)?;
        plan.include(report.file, &report.fragments)?;
        let out = plan
            .preview(&project, &[src], &Options::default())?
            .commit(&mut project)?
            .files
            .remove(0);
        let export = ms(t);
        let t = Instant::now();
        assert!(project.doc_scan_residue(out.format, &out.data)?.is_empty());
        let masked = out
            .diff
            .iter()
            .map(|d| (d.location.as_str(), d.after.as_str(), d.count))
            .collect::<Vec<_>>();
        let visible: String = out.diff.iter().map(|d| d.after.as_str()).collect();
        assert_eq!(visible.matches("中国人民银行").count(), expected);
        assert!(!visible.contains("星涧制造有限公司") && !visible.contains("林若弦"));
        let check = ms(t);
        let t = Instant::now();
        let back = project.doc_save_restored(
            Input {
                data: &out.data,
                format: out.format,
                policy: &policy,
            },
            Selection::default(),
        )?;
        let restore = ms(t);
        let elapsed = ms(total);
        // 在计时之外逐位置比较所有可读内容。PDF 的可逆对象是抽取文本。
        if format == Format::Pdf {
            assert_eq!(back.data, report.fragments[0].text.as_bytes());
        } else {
            let actual = project
                .doc_inspect_files(&[Input {
                    data: &back.data,
                    ..src
                }])
                .pop()
                .unwrap()?;
            assert!(
                actual
                    .fragments
                    .iter()
                    .map(|f| (&f.location, &f.text))
                    .eq(report.fragments.iter().map(|f| (&f.location, &f.text))),
                "可读片段或位置改变"
            );
            if matches!(format, Format::Txt | Format::Pptx) {
                assert!(back.data == data);
            }
        }
        let (calls, ort_ns) = veildraft_ner::bench_counters();
        assert!(calls > 0 && calls <= windows as u64);
        println!(
            "{}",
            json!({
                "cold":cold,"ms":elapsed,"init":if cold {init} else {0.0},"read_rules":inspect,
                "predict":predict,"review_rest":review-predict,"export":export,"check":check,
                "restore":restore,"windows":windows,"ort_calls":calls,"ort_ms":ort_ns as f64 / 1e6,
                "chars":chars,"fragments":unique_fragments,"tp":tp,"fp":fp,"fn":gold-tp,
                "recognition":digest(&serde_json::to_vec(&fingerprint)?),
                "masked":digest(&serde_json::to_vec(&masked)?),
                "source":digest(&data)
            })
        );
    }
    Ok(())
}
