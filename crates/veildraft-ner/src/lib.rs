//! 离线六类提示。仅返回原文位置，不参与词表登记和替换。
#![forbid(unsafe_code)]
mod filter;

use ort::{session::Session, value::Tensor};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::{Mutex, OnceLock},
};
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer};
use veildraft_core::{
    Error, Result,
    model::Kind,
    ner::{EntityModel, Hit, Prediction, ReviewHint, Suggestion, grapheme_boundaries},
};

#[cfg(not(target_os = "ios"))]
const LIB: &str = if cfg!(windows) {
    "onnxruntime.dll"
} else if cfg!(target_os = "android") {
    "libonnxruntime.so"
} else {
    "libonnxruntime.1.23.2.dylib"
};
const WINDOW: usize = 124;
const STEP: usize = WINDOW - 24;

fn checked(dir: &Path, file: &str, read: bool) -> Result<Vec<u8>> {
    use std::io::{BufReader, Read};
    let path = dir.join(file);
    let meta = fs::symlink_metadata(&path).map_err(|_| Error::Invalid)?;
    if !meta.is_file()
        || meta.len()
            > if file.ends_with(".onnx") {
                400_000_000
            } else {
                32_000_000
            }
    {
        return Err(Error::Invalid);
    }
    let mut stream = BufReader::new(fs::File::open(path).map_err(|_| Error::Invalid)?);
    let mut digest = Sha256::new();
    let mut bytes = vec![];
    // Only the tokenizer needs bytes in Rust. Never buffer weights, even
    // while opening a session. Keep the read buffer off small mobile stacks.
    let keep = read && file.ends_with("/tokenizer.json");
    let mut buf = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let n = stream.read(&mut buf).map_err(|_| Error::Invalid)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > meta.len() {
            return Err(Error::Invalid);
        }
        digest.update(&buf[..n]);
        if keep {
            bytes.extend_from_slice(&buf[..n]);
        }
    }
    if total != meta.len() {
        return Err(Error::Invalid);
    }
    let mut row = String::new();
    use std::fmt::Write;
    for byte in digest.finalize() {
        write!(row, "{byte:02x}").unwrap();
    }
    // macOS 硬运行时要求同团队签名。签名构建只认编译时嵌入的签后指纹。
    #[cfg(target_os = "macos")]
    if file == LIB
        && let Some(pin) = option_env!("VEILDRAFT_SIGNED_ORT_SHA256")
    {
        return (row == pin).then_some(bytes).ok_or(Error::Invalid);
    }
    write!(row, "  {file}").unwrap();
    if !include_str!("../SHA256SUMS")
        .lines()
        .any(|line| line == row)
    {
        return Err(Error::Invalid);
    }
    Ok(bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Lite,
    Large,
}
impl Variant {
    pub fn review(
        self,
        text: &str,
        anchors: &[Hit],
        predictions: Vec<Prediction>,
    ) -> Result<Vec<ReviewHint>> {
        filter::review(text, anchors, predictions, self)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Lite => "base-int8",
            Self::Large => "large-int8",
        }
    }
    fn files(self, dir: &Path, read: bool) -> Result<(Vec<u8>, std::path::PathBuf)> {
        if cfg!(any(target_os = "ios", target_os = "android")) && self != Self::Lite {
            return Err(Error::Invalid);
        }
        let folder = self.name();
        if !fs::symlink_metadata(dir.join(folder)).is_ok_and(|m| m.is_dir()) {
            return Err(Error::Invalid);
        }
        let check = |name: &str, load| checked(dir, &format!("{folder}/{name}"), load);
        check("manifest.json", false)?;
        let tokenizer = check("tokenizer.json", read)?;
        check("int8.onnx", false)?;
        Ok((tokenizer, dir.join(folder).join("int8.onnx")))
    }
}
pub fn available(dir: &Path) -> Vec<Variant> {
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    if checked(dir, LIB, false).is_err() {
        return vec![];
    }
    [Variant::Lite, Variant::Large]
        .into_iter()
        .filter(|v| v.files(dir, false).is_ok())
        .collect()
}

// 最后一个 Arc 释放且 Session 析构完毕后，才能开始下次加载。
use std::sync::atomic::{AtomicBool, Ordering};
static IN_USE: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        IN_USE.store(false, Ordering::Release);
    }
}
pub struct LocalModel {
    variant: Variant,
    session: Mutex<Session>,
    tokenizer: Tokenizer,
    _permit: Permit,
}

// 固定 [1,128] 的量化图逐窗执行。只在实测的多核 Apple 桌面提高精细档
// 算子内并行度，至少留三分之一逻辑核给系统。显式限额始终优先。
fn intra_threads(variant: Variant, cores: usize, limit: usize) -> usize {
    let budget = if cfg!(any(target_os = "ios", target_os = "android")) {
        (cores / 2).min(2)
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && variant == Variant::Large
        && cores >= 10
    {
        (cores.min(12) * 2) / 3
    } else {
        (cores / 2).min(4)
    };
    budget.min(limit).max(1)
}

impl LocalModel {
    pub fn load(directory: &Path, variant: Variant) -> Result<Self> {
        if IN_USE.swap(true, Ordering::Acquire) {
            return Err(Error::Invalid);
        }
        Self::open(directory, variant, Permit, usize::MAX)
    }
    pub fn load_until(
        directory: &Path,
        variant: Variant,
        current: &dyn Fn() -> bool,
    ) -> Result<Self> {
        Self::load_limited(directory, variant, usize::MAX, current)
    }
    pub fn load_limited(
        directory: &Path,
        variant: Variant,
        limit: usize,
        current: &dyn Fn() -> bool,
    ) -> Result<Self> {
        while current() {
            if !IN_USE.swap(true, Ordering::Acquire) {
                return Self::open(directory, variant, Permit, limit);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(Error::Invalid)
    }
    fn open(directory: &Path, variant: Variant, permit: Permit, limit: usize) -> Result<Self> {
        let dir = directory.canonicalize().map_err(|_| Error::Invalid)?;
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        checked(&dir, LIB, false)?;
        let (json, model) = variant.files(&dir, true)?;
        let mut tokenizer = Tokenizer::from_bytes(json).map_err(|_| Error::Invalid)?;
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::Fixed(128),
            ..Default::default()
        }));

        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let path = dir.join(LIB);
        // Android resolves this fixed soname in the app native library namespace.
        #[cfg(target_os = "android")]
        let library = LIB;
        #[cfg(target_os = "ios")]
        let library = "embedded";
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        let library = path.to_str().ok_or(Error::Invalid)?;

        // ort 是进程级单例。拒绝复用来源未知的已初始化环境。
        static RUNTIME: OnceLock<Option<String>> = OnceLock::new();
        let loaded = RUNTIME.get_or_init(|| {
            std::panic::catch_unwind(|| {
                #[cfg(target_os = "ios")]
                let init = ort::init();
                #[cfg(not(target_os = "ios"))]
                let init = ort::init_from(library);
                init.commit()
            })
            .ok()?
            .ok()?
            .then(|| library.to_owned())
        });
        if loaded.as_deref() != Some(library) {
            return Err(Error::Invalid);
        }
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let session = Session::builder()
            .and_then(|b| b.with_intra_threads(intra_threads(variant, cores, limit)))
            .and_then(|b| b.with_inter_threads(1))
            // 只在 Apple Silicon 桌面均衡档减少小算子唤醒。
            // 精细档长文在高负载下自旋会争用 CPU，和移动端一样休眠等待。
            .and_then(|b| {
                b.with_intra_op_spinning(
                    variant == Variant::Lite
                        && cfg!(all(target_os = "macos", target_arch = "aarch64")),
                )
            })
            .and_then(|b| b.with_inter_op_spinning(false))
            .and_then(|b| b.commit_from_file(model))
            .map_err(|_| Error::Invalid)?;
        Ok(Self {
            session: Mutex::new(session),
            tokenizer,
            variant,
            _permit: permit,
        })
    }

    fn infer(&self, text: &str) -> Result<Vec<Prediction>> {
        let enc = self
            .tokenizer
            .encode(text, true)
            .map_err(|_| Error::Invalid)?;
        if enc.len() != 128 {
            return Err(Error::Invalid);
        }
        let tensor = |v: &[u32]| {
            Tensor::from_array((
                [1, 128],
                v.iter().map(|&i| i64::from(i)).collect::<Vec<_>>(),
            ))
            .map_err(|_| Error::Invalid)
        };
        let mut session = self.session.lock().map_err(|_| Error::Invalid)?;
        let output = session
            .run(ort::inputs![
                tensor(enc.get_ids())?,
                tensor(enc.get_attention_mask())?
            ])
            .map_err(|_| Error::Invalid)?;
        let (_, scores) = output[0]
            .try_extract_tensor::<f32>()
            .map_err(|_| Error::Invalid)?;
        decode(enc.get_offsets(), scores)
    }
}

const LABELS: [&str; 6] = [
    "org",
    "person",
    "public",
    "alias",
    "address",
    "security_name",
];
const N: usize = 13;

fn best(row: &[f32; N]) -> usize {
    (1..N).fold(0, |i, j| if row[j] > row[i] { j } else { i })
}

// O、B 可接任意标签。I 只能接同头的 B 或 I。特殊符与补齐位不参加路径评分。
fn decode(offsets: &[(usize, usize)], scores: &[f32]) -> Result<Vec<Prediction>> {
    if scores.len() != offsets.len() * N || !scores.iter().all(|v| v.is_finite()) {
        return Err(Error::Invalid);
    }
    let tokens: Vec<_> = offsets
        .iter()
        .copied()
        .zip(scores.as_chunks::<N>().0)
        .filter(|((a, b), _)| a < b)
        .collect();
    let Some(first) = tokens.first() else {
        return Ok(vec![]);
    };
    let mut prev = *first.1;
    for k in (2..N).step_by(2) {
        prev[k] = f32::NEG_INFINITY;
    }
    let mut back = Vec::with_capacity(tokens.len() - 1);
    for (_, row) in &tokens[1..] {
        let mut from = [best(&prev); N];
        for k in (2..N).step_by(2) {
            from[k] = if prev[k - 1] > prev[k] { k - 1 } else { k };
        }
        prev = std::array::from_fn(|k| prev[from[k]] + row[k]);
        back.push(from);
    }
    let mut tag = best(&prev);
    let mut path = Vec::with_capacity(tokens.len());
    path.push(tag);
    for from in back.iter().rev() {
        tag = from[tag];
        path.push(tag);
    }
    let mut out = Vec::<Prediction>::new();
    for (((a, b), row), t) in tokens.into_iter().zip(path.into_iter().rev()) {
        if t == 0 {
            continue;
        }
        let peak = row[best(row)];
        let score = (row[t] - peak).exp() / row.iter().map(|x| (x - peak).exp()).sum::<f32>();
        if t % 2 == 1 {
            out.push(Prediction {
                range: a..b,
                label: LABELS[t / 2],
                score,
            })
        } else {
            let p = out.last_mut().ok_or(Error::Invalid)?;
            p.range.end = b;
            p.score = p.score.min(score);
        }
    }
    Ok(out)
}

impl EntityModel for LocalModel {
    fn suggest(&self, input: &str) -> Result<Vec<Suggestion>> {
        self.suggest_cancellable(input, &|| false)
    }
    fn suggest_cancellable(
        &self,
        input: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Suggestion>> {
        let spans = self.predict(input, cancelled)?;
        let rules = veildraft_core::ner::recognize(input);
        Ok(self
            .review(input, &rules, spans)?
            .into_iter()
            .filter(|h| !h.conflict)
            .map(|item| {
                let h = item.hit;
                Suggestion {
                    range: h.start..h.end,
                    kind: match h.kind {
                        "person" => Kind::Person,
                        "address" => Kind::Address,
                        "security_name" => Kind::Identifier,
                        _ => Kind::Organization,
                    },
                }
            })
            .collect())
    }
    fn predict(&self, input: &str, cancelled: &dyn Fn() -> bool) -> Result<Vec<Prediction>> {
        self.batch_predictor()(input, cancelled)
    }
    fn batch_predictor(&self) -> veildraft_core::ner::BatchPredictor<'_> {
        let mut cache = HashMap::new();
        Box::new(move |input, cancelled| {
            predict_windows(input, self.variant, cancelled, &mut cache, |part| {
                self.infer(part)
            })
        })
    }
    fn review(
        &self,
        input: &str,
        anchors: &[Hit],
        predictions: Vec<Prediction>,
    ) -> Result<Vec<ReviewHint>> {
        self.variant.review(input, anchors, predictions)
    }
}

// 仅在一次复筛内借用原文。键是完整 UTF-8 窗口，缓存相对坐标，
// 复用后仍按当前位置做边缘裁决、字形检查、跨窗合并。空结果也可复用。
const MAX_WINDOWS: usize = 512;
fn predict_windows<'a>(
    input: &'a str,
    variant: Variant,
    cancelled: &dyn Fn() -> bool,
    cache: &mut HashMap<&'a str, Vec<Prediction>>,
    mut infer: impl FnMut(&str) -> Result<Vec<Prediction>>,
) -> Result<Vec<Prediction>> {
    scan(input, |part| {
        if cancelled() {
            return Err(Error::Invalid);
        }
        if variant != Variant::Large || part.len() == input.len() {
            return infer(part);
        }
        if let Some(saved) = cache.get(part) {
            return Ok(saved.clone());
        }
        let result = infer(part)?;
        if cache.len() == MAX_WINDOWS {
            cache.clear();
        }
        cache.insert(part, result.clone());
        Ok(result)
    })
}

fn scan<'a>(
    input: &'a str,
    mut infer: impl FnMut(&'a str) -> Result<Vec<Prediction>>,
) -> Result<Vec<Prediction>> {
    // 窗口按字符移动，预测端点按全文字形校验。跨窗的组合字形不能在窗口内重新分段。
    let mut edges = grapheme_boundaries(input).peekable();
    let mut boundaries = Vec::with_capacity(WINDOW + 1);
    let mut found = BTreeMap::<_, f32>::new();
    for (index, (pos, _)) in input.char_indices().step_by(STEP).enumerate() {
        if index > 0 && index.is_multiple_of(8) {
            std::thread::yield_now();
        }
        let rest = &input[pos..];
        let len = rest
            .char_indices()
            .nth(WINDOW)
            .map_or(rest.len(), |(i, _)| i);
        let part = &rest[..len];
        boundaries.retain(|&at| at >= pos);
        while let Some(at) = edges.next_if(|&at| at <= pos + len) {
            boundaries.push(at);
        }
        for p in infer(part)? {
            let (a, b) = (p.range.start, p.range.end);
            let word = part.get(a..b).ok_or(Error::Invalid)?;
            if word.trim().is_empty()
                || (a == 0 && pos != 0)
                || (b == part.len() && pos + len != input.len())
                || boundaries.binary_search(&(pos + a)).is_err()
                || boundaries.binary_search(&(pos + b)).is_err()
            {
                continue;
            }
            found
                .entry((pos + a, pos + b, p.label))
                .and_modify(|v| *v = v.max(p.score))
                .or_insert(p.score);
        }
        if pos + len == input.len() {
            break;
        }
    }
    Ok(found
        .into_iter()
        .map(|((a, b, label), score)| Prediction {
            range: a..b,
            label,
            score,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    #[test]
    fn legal_path_overrides_orphan_inside_and_ignores_padding() {
        let mut scores = vec![0.; N * 5];
        scores[1] = 100.;
        scores[N + 4] = 11.;
        scores[N + 3] = 9.;
        scores[2 * N + 4] = 10.;
        scores[3 * N + 12] = 14.;
        scores[3 * N] = 5.;
        let offsets = [(0, 0), (0, 3), (3, 6), (6, 9), (0, 0)];
        let out = decode(&offsets, &scores).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].label, out[0].range.clone()), ("person", 0..6));
        assert!(out[0].score < 0.2);
        scores[0] = f32::NAN;
        assert!(decode(&offsets, &scores).is_err());
        assert!(decode(&offsets, &scores[1..]).is_err());
    }
    #[test]
    fn frozen_floors_and_filters() {
        for (variant, manifest) in [
            (Variant::Lite, include_str!("../base-int8/manifest.json")),
            (Variant::Large, include_str!("../large-int8/manifest.json")),
        ] {
            let config: serde_json::Value = serde_json::from_str(manifest).unwrap();
            for (label, text) in LABELS.into_iter().zip([
                "星棠智造",
                "郜岚",
                "星棠局",
                "星棠",
                "星棠路甲号",
                "星棠债",
            ]) {
                let floor = config["floors"][label].as_f64().unwrap() as f32;
                for score in [floor, floor - 0.001] {
                    let p = Prediction {
                        label,
                        score,
                        range: 0..text.len(),
                    };
                    let items = filter::review(text, &[], vec![p], variant).unwrap();
                    assert_eq!(items.len(), usize::from(score >= floor), "{label}");
                }
            }
        }
        for (label, text) in [
            ("alias", "发行人"),
            ("person", "待核实"),
            ("person", "尚待指定"),
            ("person", "张某甲"),
            ("org", "股份公司"),
            ("address", "合成示例市"),
        ] {
            assert!(
                filter::review(
                    text,
                    &[],
                    vec![Prediction {
                        label,
                        score: 1.,
                        range: 0..text.len()
                    }],
                    Variant::Lite
                )
                .unwrap()
                .is_empty()
            );
        }
    }
    #[test]
    fn only_high_confidence_unique_person_or_public_anchor() {
        for (text, word) in [("郜岚市财政局", "郜岚"), ("联系人：林星\n舟。", "林星\n舟")]
        {
            let mut anchors = veildraft_core::ner::recognize(text);
            let a = text.find(word).unwrap();
            let hints = |score, h: &[Hit]| {
                filter::review(
                    text,
                    h,
                    vec![Prediction {
                        range: a..a + word.len(),
                        label: "person",
                        score,
                    }],
                    Variant::Lite,
                )
                .unwrap()
            };
            assert!(hints(0.89, &anchors).is_empty());
            assert!(hints(0.99, &anchors)[0].conflict);
            anchors.push(anchors[0].clone());
            assert!(hints(1., &anchors).is_empty());
        }
    }
    #[test]
    fn ordinary_quality_phrases_are_not_person_hints() {
        for variant in [Variant::Lite, Variant::Large] {
            for word in [
                "高质量",
                "高标准",
                "高水平",
                "高管团",
                "高管团队",
                "高新区",
                "高 新区",
                "经开区",
            ] {
                let raw = Prediction {
                    range: 0..word.len(),
                    label: "person",
                    score: 1.0,
                };
                assert!(variant.review(word, &[], vec![raw]).unwrap().is_empty());
            }
        }
    }

    #[test]
    fn window_edges_preserve_whole_clusters_and_cancellation() {
        for n in [0, 1, 99, 100, 123, 124, 125, 224, 225, 1024] {
            let text = "甲".repeat(n);
            let mut seen = vec![];
            scan(&text, |part| {
                seen.push(part.chars().count());
                Ok(vec![])
            })
            .unwrap();
            let mut want = vec![];
            for start in (0..n).step_by(STEP) {
                want.push((n - start).min(WINDOW));
                if start + WINDOW >= n {
                    break;
                }
            }
            assert_eq!(seen, want);
        }
        let input = format!("{}a\u{301}{}", "甲".repeat(99), "乙".repeat(150));
        let found = scan(&input, |part| {
            Ok(part
                .match_indices('a')
                .map(|(i, _)| Prediction {
                    range: i..i + 1,
                    label: "person",
                    score: 1.0,
                })
                .collect())
        })
        .unwrap();
        assert!(found.is_empty());
        let mut calls = 0;
        assert!(
            scan(&input, |_| {
                calls += 1;
                if calls == 2 {
                    return Err(Error::Invalid);
                }
                Ok(vec![Prediction {
                    range: 0..3,
                    label: "org",
                    score: 1.0,
                }])
            })
            .is_err()
        );
        assert_eq!(calls, 2);
    }

    #[test]
    fn explicit_limits_and_mobile_budgets_win() {
        for n in [1, 2, 4, 8, 10, 12, 24] {
            for variant in [Variant::Lite, Variant::Large] {
                assert_eq!(intra_threads(variant, n, 1), 1);
                assert!((1..=2).contains(&intra_threads(variant, n, 2)));
                assert!(intra_threads(variant, n, 4) <= 4);
            }
            assert!(intra_threads(Variant::Lite, n, usize::MAX) <= 4);
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert_eq!(intra_threads(Variant::Large, 12, usize::MAX), 8);
    }

    #[test]
    fn exact_window_reuse_rechecks_edges_and_cancellation() {
        use std::cell::Cell;
        let text = "甲".repeat(324);
        let raw = |w: &str| {
            Ok(vec![
                Prediction {
                    range: 0..3,
                    label: "person",
                    score: 0.98,
                },
                Prediction {
                    range: 6..9,
                    label: "org",
                    score: 0.85,
                },
                Prediction {
                    range: w.len() - 3..w.len(),
                    label: "org",
                    score: 0.99,
                },
            ])
        };
        let spans = |v: Vec<Prediction>| {
            v.into_iter()
                .map(|p| (p.range, p.label, p.score.to_bits()))
                .collect::<Vec<_>>()
        };
        let count = Cell::new(0);
        let run = |w: &str| {
            count.set(count.get() + 1);
            raw(w)
        };
        let actual =
            predict_windows(&text, Variant::Large, &|| false, &mut HashMap::new(), run).unwrap();
        assert_eq!(count.get(), 1);
        assert_eq!(spans(actual), spans(scan(&text, raw).unwrap()));
        let checks = Cell::new(0);
        assert!(
            predict_windows(
                &text,
                Variant::Large,
                &|| {
                    checks.set(checks.get() + 1);
                    checks.get() == 2
                },
                &mut HashMap::new(),
                run
            )
            .is_err()
        );
        assert_eq!(count.get(), 2);
        assert_eq!(checks.get(), 2);
        let mixed = format!("{}乙{}", "甲".repeat(124), "甲".repeat(199));
        count.set(0);
        let actual =
            predict_windows(&mixed, Variant::Large, &|| false, &mut HashMap::new(), run).unwrap();
        assert_eq!(count.get(), 2);
        assert_eq!(spans(actual), spans(scan(&mixed, raw).unwrap()));
    }

    #[test]
    fn shared_clauses_only_reuse_complete_windows_within_the_batch() {
        let a = format!("{}甲", "内".repeat(WINDOW));
        let b = format!("{}乙", "内".repeat(WINDOW));
        let mut calls = 0;
        let mut run = |_: &str| {
            calls += 1;
            Ok(vec![])
        };
        for _ in 0..2 {
            let mut cache = HashMap::new();
            for text in [&a, &b] {
                predict_windows(text, Variant::Large, &|| false, &mut cache, &mut run).unwrap();
            }
            assert_eq!(cache.len(), 3);
        }
        assert_eq!(calls, 6);
    }

    proptest! {
        #[test]
        fn overlapping_windows_original_offsets(n in 0..360usize, lead in "[ＡＺ１２😀𠀀]{0,18}"){
            let prefix=format!("{}{}👩‍💻", "甲".repeat(n),lead);
            let input=format!("{prefix}李星舟{}","乙".repeat(132));
            let found=scan(&input, |w| Ok(w.match_indices("李星舟").map(|(a,s)|Prediction{range:a..a+s.len(),score:0.91,label:"person"}).collect())).unwrap();
            prop_assert_eq!(found.len(),1);
            prop_assert_eq!(found[0].range.clone(),prefix.len()..prefix.len()+9);
        }
    }
}
