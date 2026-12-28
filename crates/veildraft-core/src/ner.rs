//! 离线识别。对外区间均为输入 UTF-8 字节的左闭右开区间。
mod address;
mod definitions;
mod names;
pub use names::is_surname_title;
pub(crate) mod protect;
mod region;
mod rescreen;
pub use rescreen::{prefer_strong_people, refine_batch};
pub(crate) mod register;
pub(crate) mod security;
mod structured;

use crate::{
    Error, Result,
    model::{Form, GlobalRules, Kind, Project, normalized},
};
use aho_corasick::AhoCorasick;
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::LazyLock,
};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
    pub review: bool,
}

/// 原文字形边界，含末尾。模型只需校验回切端点，无需构造规范化字符串。
pub fn grapheme_boundaries(input: &str) -> impl Iterator<Item = usize> {
    input
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain(std::iter::once(input.len()))
}

/// L0 规范化与原文偏移表。只有完整字形的起止位置可回切。
pub fn normalize(input: &str) -> (String, Vec<Option<usize>>) {
    let mut original = Vec::with_capacity(input.len() + 1);
    let text = fold(input, |start, _, at| {
        original.resize(start, None);
        original.push(Some(at.start));
    });
    original.resize(text.len(), None);
    original.push(Some(input.len()));
    (text, original)
}

fn fold(input: &str, mut edge: impl FnMut(usize, &str, Range<usize>)) -> String {
    let mut text = String::with_capacity(input.len());
    for (at, cluster) in input.grapheme_indices(true) {
        let start = text.len();
        // 单个基本汉字和 ASCII 已是 NFKC。组合字形仍须整体归一化。
        if cluster.is_ascii()
            || (cluster.len() == 3 && ('一'..='鿿').contains(&cluster.chars().next().unwrap()))
        {
            text.push_str(cluster);
        } else {
            text.extend(cluster.nfkc());
        }
        edge(start, &text[start..], at..at + cluster.len());
    }
    text
}

// 识别仅查询命中端点。逐字等长时直接回切，其余只记录偏移变化和
// 规范化后仍含多个字符的字形，避免为普通长段落的每个字节分配 Option。
struct Projection {
    text: String,
    changes: Vec<(Range<usize>, usize)>,
}
impl Projection {
    fn new(input: &str) -> Self {
        let mut changes = vec![];
        let text = fold(input, |start, folded, source| {
            if folded.len() != source.len() || folded.chars().nth(1).is_some() {
                changes.push((start..start + folded.len(), source.end));
            }
        });
        Self { text, changes }
    }
    fn original(&self, pos: usize) -> Option<usize> {
        if !self.text.is_char_boundary(pos) {
            return None;
        }
        let i = self.changes.partition_point(|(r, _)| r.start < pos);
        if i == 0 {
            return Some(pos);
        }
        let (r, end) = &self.changes[i - 1];
        // 展开字形内部的端点没有唯一的原文字节位置。
        Some(end + pos.checked_sub(r.end)?)
    }
}

fn pattern(expr: &str) -> Regex {
    Regex::new(expr).expect("invalid static NER pattern")
}

impl Hit {
    fn new(r: Range<usize>, kind: &'static str) -> Self {
        Self {
            start: r.start,
            end: r.end,
            kind,
            review: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub full: Range<usize>,
    pub alias: Range<usize>,
    pub form: Form,
}

#[derive(Debug, Default, Clone)]
pub struct Detection {
    pub hits: Vec<Hit>,
    /// 仅列定义处，含不替换的角色关系。
    pub bindings: Vec<Binding>,
    // 只记录可复筛的原始规则位置。项目词典和强证据不参与。
    rule_orgs: BTreeSet<(usize, usize)>,
    weak_people: BTreeSet<(usize, usize)>,
}

impl Detection {
    fn filter_project(&mut self, input: &str, retired: &BTreeSet<String>) {
        self.hits.retain(|h| h.kind != "literal");
        if retired.is_empty() {
            return;
        }
        self.hits
            .retain(|h| !retired.contains(&normalized(&input[h.start..h.end])));
        self.bindings.retain(|b| {
            !retired.contains(&normalized(&input[b.full.clone()]))
                && !retired.contains(&normalized(&input[b.alias.clone()]))
        });
    }
}

/// 人名规则与本地提示共享。单独出现的业务常用词不足以证明人物身份。
pub fn ambiguous_field(word: &str) -> bool {
    matches!(
        word,
        "高管团"
            | "高管团队"
            | "高管层"
            | "高新区"
            | "高新园区"
            | "经开区"
            | "开发区"
            | "自贸区"
            | "管委会"
            | "高质量"
            | "高标准"
            | "高水平"
    )
}

pub fn common_term(word: &str) -> bool {
    static TERMS: LazyLock<BTreeSet<&str>> = LazyLock::new(|| {
        include_str!("ner/common_terms.txt")
            .split_whitespace()
            .collect()
    });
    ambiguous_field(word) || TERMS.contains(word)
}

pub const GLINER_MODEL: &str = "gliner_multi-v2.1";

/// 模型原始预测可按全文缓存，规则锚点必须按每个单元格重新匹配。
#[derive(Clone)]
pub struct Prediction {
    pub range: Range<usize>,
    pub label: &'static str,
    pub score: f32,
}

#[derive(Clone)]
pub struct ReviewHint {
    pub hit: Hit,
    pub conflict: bool,
}

/// 只在一次复筛中借用各段原文。释放后不在会话或下一批中保留预测。
pub type BatchPredictor<'a> =
    Box<dyn FnMut(&'a str, &dyn Fn() -> bool) -> Result<Vec<Prediction>> + 'a>;

pub trait EntityModel {
    fn batch_predictor(&self) -> BatchPredictor<'_> {
        Box::new(|input, cancelled| self.predict(input, cancelled))
    }
    fn suggest(&self, input: &str) -> Result<Vec<Suggestion>>;
    fn predict(&self, input: &str, cancelled: &dyn Fn() -> bool) -> Result<Vec<Prediction>> {
        Ok(self
            .suggest_cancellable(input, cancelled)?
            .into_iter()
            .map(|s| Prediction {
                range: s.range,
                label: category(s.kind),
                score: 1.,
            })
            .collect())
    }
    fn review(
        &self,
        input: &str,
        anchors: &[Hit],
        predictions: Vec<Prediction>,
    ) -> Result<Vec<ReviewHint>> {
        let mut extra = vec![];
        for p in predictions {
            let r = p.range;
            if input.get(r.clone()).is_none_or(|w| w.trim().is_empty()) {
                return Err(Error::Invalid);
            }
            if !anchors.iter().any(|h| h.start < r.end && r.start < h.end) {
                extra.push(Hit {
                    review: true,
                    ..Hit::new(r, p.label)
                });
            }
        }
        Ok(longest(extra, input)
            .into_iter()
            .map(|hit| ReviewHint {
                hit,
                conflict: false,
            })
            .collect())
    }
    /// 长文本模型在每窗之间响应取消，不向调用方交付部分结果。
    fn suggest_cancellable(
        &self,
        input: &str,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<Suggestion>> {
        self.suggest(input)
    }
}
pub use EntityModel as GlinerMultiV21;
#[derive(Clone)]
pub struct Suggestion {
    pub range: Range<usize>,
    pub kind: Kind,
}

fn category(kind: Kind) -> &'static str {
    match kind {
        Kind::Company | Kind::Organization => "org",
        Kind::Person => "person",
        Kind::Identifier => "identifier",
        Kind::Address => "address",
        Kind::Region => "region",
        Kind::Sensitive => "sensitive",
    }
}

fn longest(mut hits: Vec<Hit>, input: &str) -> Vec<Hit> {
    // 完整机构与确证简称优先，再取标识和地址，最后处理人名与独立地区。同级仍按长度、起点裁决。
    hits.sort_by_cached_key(|h| {
        (
            match h.kind {
                "literal" => 0,
                "org" | "public" => 1,
                "alias" => 2,
                "address" => 4,
                "person" => 5,
                "region" => 6,
                _ => 3,
            },
            std::cmp::Reverse(input[h.start..h.end].chars().count()),
            h.start,
        )
    });
    let mut used = vec![false; input.len()];
    hits.retain(|h| {
        let range = &mut used[h.start..h.end];
        if range.contains(&true) {
            return false;
        }
        range.fill(true);
        true
    });
    hits.sort_by_key(|h| h.start);
    hits
}

/// 规范化字节区间映回来源，两端分别取紧邻的实字符，避免吞掉词外空白。
pub(crate) struct Compact {
    pub text: String,
    // 每段被忽略字符之后的紧凑位置和累计删除字节数。
    gaps: Vec<(usize, usize)>,
}
pub fn matching_ranges(text: &str, word: &str) -> Vec<Range<usize>> {
    let key = normalized(word);
    if key.is_empty() {
        return vec![];
    }
    // 手动补词也可能扫描整个长段落，只在命中时回查两端的字形边界。
    let map = Projection::new(text);
    let view = Compact::new(&map.text);
    view.text
        .match_indices(&key)
        .filter_map(|(at, _)| {
            Some(
                map.original(view.original(at))?
                    ..map.original(view.original(at + key.len() - 1) + 1)?,
            )
        })
        .collect()
}
impl Compact {
    pub(crate) fn new(text: &str) -> Self {
        let mut out = Self {
            text: String::with_capacity(text.len()),
            gaps: vec![],
        };
        let mut start = 0;
        for (i, gap) in text.match_indices(crate::model::ignored) {
            if i > start {
                out.text.push_str(&text[start..i]);
            }
            start = i + gap.len();
            let at = out.text.len();
            if let Some((pos, skipped)) = out.gaps.last_mut()
                && *pos == at
            {
                *skipped = start - at;
            } else {
                out.gaps.push((at, start - at));
            }
        }
        out.text.push_str(&text[start..]);
        out
    }
    pub(crate) fn original(&self, byte: usize) -> usize {
        let i = self.gaps.partition_point(|&(at, _)| at <= byte);
        if i == 0 {
            byte
        } else {
            byte + self.gaps[i - 1].1
        }
    }
    fn project(&self, mut hits: Vec<Hit>) -> Vec<Hit> {
        for h in &mut hits {
            h.start = self.original(h.start);
            h.end = self.original(h.end - 1) + 1;
        }
        hits
    }
}
#[derive(Default)]
struct Dictionary {
    entries: Vec<(String, (&'static str, bool))>,
    matcher: Option<AhoCorasick>,
}

impl Dictionary {
    fn from_project(p: &Project) -> Self {
        let mut words = BTreeMap::new();
        for e in p.entities().iter().filter(|e| e.active) {
            // 初扫只按独立地名识别，本批选中的地区在替换时单独匹配。
            if e.kind == Kind::Region && e.batch_public {
                continue;
            }
            for a in &e.aliases {
                if a.tag.is_some() && !p.rules().allowed(&a.original) {
                    let kind = if a.form == Form::Full
                        || matches!(e.kind, Kind::Region | Kind::Sensitive)
                    {
                        category(e.kind)
                    } else {
                        "alias"
                    };
                    words.insert(normalized(&a.original), (kind, !a.confirmed));
                }
            }
        }
        Self::compile(words)
    }

    fn compile(words: BTreeMap<String, (&'static str, bool)>) -> Self {
        if words.is_empty() {
            return Self::default();
        }
        let matcher = AhoCorasick::new(words.keys()).ok();
        Self {
            matcher,
            entries: words.into_iter().collect(),
        }
    }

    fn search(&self, text: &str, compact: Option<&Compact>) -> Vec<Hit> {
        match compact {
            Some(view) => view.project(self.lookup(&view.text)),
            None => self.lookup(text),
        }
    }
    fn lookup(&self, text: &str) -> Vec<Hit> {
        if self.entries.is_empty() {
            return vec![];
        }
        let entries = &self.entries;
        let mut hits = vec![];
        // 极大词典超过自动机的状态上限时，仍要逐词查找，不能丢掉已确认的词。
        if let Some(ac) = &self.matcher {
            for m in ac.find_overlapping_iter(text) {
                let (kind, review) = entries[m.pattern().as_usize()].1;
                hits.push(Hit {
                    start: m.start(),
                    end: m.end(),
                    kind,
                    review,
                });
            }
        } else {
            for (word, (kind, review)) in entries {
                for (start, _) in text.match_indices(word) {
                    hits.push(Hit {
                        start,
                        end: start + word.len(),
                        kind,
                        review: *review,
                    });
                }
            }
        }
        hits
    }
}

/// 批量回查模型词，不按预测位置限缩。与词典使用相同的字形边界与空白投影。
pub(crate) fn model_matcher(
    keys: Vec<String>,
    kept: &BTreeSet<String>,
) -> impl Fn(&str) -> Vec<Hit> + use<> {
    let mut words: BTreeMap<_, _> = keys
        .into_iter()
        .map(|k| (k, ("confirmed", false)))
        .collect();
    for word in kept {
        words.insert(normalized(word), ("kept", false));
    }
    let dictionary = Dictionary::compile(words);
    move |input| {
        let map = Projection::new(input);
        let compact = map
            .text
            .contains(crate::model::ignored)
            .then(|| Compact::new(&map.text));
        let mut hits = dictionary.search(&map.text, compact.as_ref());
        // 不拆开被保留的完整名称。确认更长范围时，内部的短词不反向遮挡它。
        hits.sort_unstable_by_key(|h| (h.start, std::cmp::Reverse(h.end)));
        let mut kept_end = 0;
        hits.retain_mut(|h| {
            let (Some(start), Some(end)) = (map.original(h.start), map.original(h.end)) else {
                return false;
            };
            if h.kind == "kept" {
                kept_end = kept_end.max(end);
                return false;
            }
            h.start = start;
            h.end = end;
            end > kept_end
        });
        hits
    }
}

pub(crate) static LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\[(?:(?:公司|机构|人员|地址|地区|标识|敏感词)[A-Z]+(?:英文名|英文简称|简称|曾用名)?[0-9]*(?:异体[0-9]+)?|原文[0-9]+)\]",
    )
});

pub(crate) static NUMERIC_TAG: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\[(?:金额|比率|数值)[0-9]+\]"));

/// 已写出的全部代号。实体替换和金额批次的输入冲突检查仍各用自己的规则。
pub(crate) static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!("{}|{}", LITERAL.as_str(), NUMERIC_TAG.as_str())));

fn project_ranges(
    mut hits: Vec<Hit>,
    map: &Projection,
    input: &str,
    rules: &GlobalRules,
) -> Vec<Hit> {
    // 即使上层词条在白名单内，也不能把其内部区划重新提为独立候选。
    let mut protected = vec![];
    if hits.iter().any(|h| h.kind == "region") && !rules.allow.is_empty() {
        protected.resize(map.text.len() + 1, false);
        for h in hits.iter().filter(|h| h.kind != "region") {
            protected[h.start..h.end].fill(true);
        }
    }
    hits.retain_mut(|h| {
        if h.kind == "region" && !protected.is_empty() && protected[h.start..h.end].contains(&true)
        {
            return false;
        }
        let (Some(a), Some(b)) = (map.original(h.start), map.original(h.end)) else {
            return false;
        };
        h.start = a;
        h.end = b;
        h.kind == "literal" || !rules.allowed(&input[a..b])
    });
    longest(hits, input)
}

fn analyze(
    input: &str,
    rules: &GlobalRules,
    dictionary: &Dictionary,
    replacement_regions: Option<(&Dictionary, &[usize])>,
    column: Option<security::Column>,
) -> Detection {
    let map = Projection::new(input);
    let text = map.text.as_str();
    let detect = replacement_regions.is_none();
    let compact = ((detect
        || !dictionary.entries.is_empty()
        || replacement_regions.is_some_and(|(d, _)| !d.entries.is_empty()))
        && text.contains(crate::model::ignored))
    .then(|| Compact::new(text));
    let mut candidates = vec![];
    let mut bindings = vec![];
    let mut weak_people = BTreeSet::new();
    let mut words = BTreeMap::new();
    if detect {
        if let Some(column) = column {
            let value = text.trim();
            if let Some(kind) = security::cell(value, column) {
                let start = text.len() - text.trim_start().len();
                candidates.push(Hit::new(start..start + value.len(), kind));
            }
        }
        structured::scan(text, &mut candidates);
        address::scan(text, &mut candidates);
        let (public, orgs): (Vec<_>, Vec<_>) = names::organizations(text, compact.as_ref())
            .into_iter()
            .partition(|h| h.kind == "public");
        // 公共机构的定义简称也默认保留，不能经普通别称绑定自动登记。
        for b in definitions::parse(text, &public) {
            let term = &text[b.alias];
            if b.form != Form::Role && names::public_alias(term) {
                words.entry(normalized(term)).or_insert(("public", false));
            }
        }
        // 在案号中，“最高法”等法院代字不是独立机构。
        let cases: Vec<_> = candidates
            .iter()
            .filter(|h| h.kind == "case")
            .map(|h| h.start..h.end)
            .collect();
        candidates.extend(public.into_iter().filter(|h| {
            let i = cases.partition_point(|r| r.end <= h.start);
            !cases
                .get(i)
                .is_some_and(|r| r.start <= h.start && h.end <= r.end)
        }));
        for b in definitions::parse(text, &orgs) {
            let (Some(a), Some(z), Some(c), Some(d)) = (
                map.original(b.full.start),
                map.original(b.full.end),
                map.original(b.alias.start),
                map.original(b.alias.end),
            ) else {
                continue;
            };
            let term = &text[b.alias];
            if rules.allowed(&input[a..z]) || (b.form != Form::Role && rules.allowed(term)) {
                continue;
            }
            if b.form != Form::Role {
                if term.contains('\n') {
                    words
                        .entry(term.replace(['\r', '\n'], ""))
                        .or_insert(("alias", normalized(term).chars().count() <= 2));
                }
                words
                    .entry(normalized(term))
                    .or_insert(("alias", normalized(term).chars().count() <= 2));
            }
            bindings.push(Binding {
                full: a..z,
                alias: c..d,
                form: b.form,
            });
        }
        candidates.extend(orgs);
        let weak = names::people(text, &mut candidates);
        if !weak.is_empty() {
            let strong: BTreeSet<_> = candidates
                .iter()
                .filter(|h| h.kind == "person")
                .map(|h| (h.start, h.end))
                .collect();
            for h in weak {
                if !strong.contains(&(h.start, h.end)) {
                    weak_people.insert((h.start, h.end));
                    candidates.push(h);
                }
            }
        }
        let mut regions = vec![];
        region::scan(text, &mut regions);
        // 并列区划也符合名单句式（如“江苏省、广东省”）。仅消除同跨度的名单推断。
        let listed: BTreeSet<_> = regions
            .iter()
            .filter(|h| text[..h.start].ends_with('、') || text[h.end..].starts_with('、'))
            .map(|h| (h.start, h.end))
            .collect();
        candidates.retain(|h| {
            h.kind != "person"
                || (!common_term(&text[h.start..h.end]) && !listed.contains(&(h.start, h.end)))
        });
        candidates.extend(regions);
    }
    let mut hits: Vec<_> = LITERAL
        .find_iter(text)
        .map(|m| Hit::new(m.range(), "literal"))
        .collect();
    hits.extend(dictionary.search(text, compact.as_ref()));
    if let Some((regions, breaks)) = replacement_regions {
        hits.retain(|h| h.kind != "region");
        let mut matches = regions.search(text, compact.as_ref());
        if matches.iter().any(|h| h.kind == "region") {
            // 地区由用户明确选定后按字面匹配。保留项只保护区间，不参与替换；
            // 其他已登记的实体仍由 longest 优先裁决。
            let mut protected = vec![false; text.len()];
            let guards = protect::region_guards(&map, compact.as_ref(), breaks);
            for h in guards
                .iter()
                .chain(matches.iter().filter(|h| h.kind == "kept"))
            {
                protected[h.start..h.end].fill(true);
            }
            matches.retain(|h| {
                h.kind == "region"
                    && (!protected[h.start..h.end].contains(&true)
                        || rules.blocked(&text[h.start..h.end]))
            });
            hits.extend(matches);
        }
    }
    // 本段定义仅在本段生效，已登记词的类型和确认状态始终优先。
    if !words.is_empty() {
        words.retain(|word, _| {
            dictionary
                .entries
                .binary_search_by(|(key, _)| key.cmp(word))
                .is_err()
        });
        hits.extend(Dictionary::compile(words).search(text, compact.as_ref()));
    }
    // 直接按原文判定，绝不把去空白后的字段拼接当作完整公共名称。
    if hits
        .iter()
        .any(|h| matches!(h.kind, "org" | "alias" | "identifier"))
    {
        let breaks = replacement_regions.map_or(&[][..], |(_, breaks)| breaks);
        let prefixes: BTreeSet<_> = protect::prefixes(input, breaks)
            .map(|r| (r.start, r.end))
            .collect();
        if !prefixes.is_empty() {
            hits.retain(|h| {
                let position = map.original(h.start).zip(map.original(h.end));
                !matches!(h.kind, "org" | "alias" | "identifier")
                    || position.is_none_or(|key| !prefixes.contains(&key))
                    || rules.blocked(&text[h.start..h.end])
            });
        }
    }
    let mut rule_orgs = BTreeSet::new();
    let mut projected_weak = BTreeSet::new();
    let fixed: BTreeSet<_> = hits.iter().map(|h| (h.start, h.end)).collect();
    for h in &candidates {
        let key = (h.start, h.end);
        if (h.kind == "org" || weak_people.contains(&key))
            && !fixed.contains(&key)
            && let (Some(a), Some(b)) = (map.original(h.start), map.original(h.end))
            && !rules.blocked(&input[a..b])
        {
            if h.kind == "org" {
                rule_orgs.insert((a, b));
            } else {
                projected_weak.insert((a, b));
            }
        }
    }
    hits.extend(candidates);
    Detection {
        rule_orgs,
        weak_people: projected_weak,
        hits: project_ranges(hits, &map, input, rules),
        bindings,
    }
}

// 只在词条、规则不变的单次批处理中复用。原文异体登记不改变匹配词表。
pub(crate) struct DetectionIndex {
    dictionary: Dictionary,
    rules: GlobalRules,
    pub(crate) retired: BTreeSet<String>,
    regions: Dictionary,
}

impl DetectionIndex {
    pub(crate) fn new(project: &Project) -> Self {
        Self::for_regions(project, |_| true)
    }
    pub(crate) fn for_regions(project: &Project, selected: impl Fn(&str) -> bool) -> Self {
        let mut regions = BTreeMap::new();
        let mut kept_regions = BTreeSet::new();
        for alias in project
            .entities()
            .iter()
            .filter(|e| e.active && e.kind == Kind::Region)
            .flat_map(|e| &e.aliases)
            .filter(|a| a.tag.is_some())
        {
            let key = normalized(&alias.original);
            if project.rules().allowed(&alias.original)
                || !selected(&key) && !project.rules().blocked(&key)
            {
                kept_regions.insert(key);
            } else {
                regions.insert(key, ("region", false));
            }
        }
        if !regions.is_empty() {
            // 未选的短地区名不能遮住已选的长地区名（如江苏、江苏省）。
            for word in &project.rules().allow {
                let key = normalized(word);
                if !kept_regions.contains(&key) {
                    regions.insert(key, ("kept", false));
                }
            }
        }
        Self {
            dictionary: Dictionary::from_project(project),
            rules: project.rules().clone(),
            retired: project.retired_words(),
            regions: Dictionary::compile(regions),
        }
    }
    // 模型词另取全部交叉命中，不能先被 longest 丢掉一端。
    pub(crate) fn separate_model_words(&mut self, keys: &BTreeSet<String>) -> Vec<String> {
        let mut selected = vec![];
        let mut entries = std::mem::take(&mut self.dictionary.entries);
        entries.retain(|(key, (_, review))| {
            if !review && keys.contains(key) {
                selected.push(key.clone());
                return false;
            }
            true
        });
        self.dictionary = Dictionary::compile(entries.into_iter().collect());
        selected
    }
    pub(crate) fn detect_cell(&self, input: &str, column: Option<security::Column>) -> Detection {
        let mut result = analyze(input, &self.rules, &self.dictionary, None, column);
        result.filter_project(input, &self.retired);
        result
    }
    pub(crate) fn registered_hits(&self, input: &str) -> Vec<Hit> {
        self.registered_in(input, &[])
    }
    pub(crate) fn registered_in(&self, input: &str, breaks: &[usize]) -> Vec<Hit> {
        analyze(
            input,
            &self.rules,
            &self.dictionary,
            Some((&self.regions, breaks)),
            None,
        )
        .hits
    }
}

pub fn recognize(input: &str) -> Vec<Hit> {
    let mut result = analyze(
        input,
        &GlobalRules::default(),
        &Dictionary::default(),
        None,
        None,
    );
    refine_batch(&mut [(input, &mut result)]);
    result.hits.retain(|h| h.kind != "literal");
    result.hits
}

impl Project {
    /// 停用只保留旧代号供还原。合并或重新手动添加后，同名的活跃词条优先。
    pub(crate) fn retired_words(&self) -> BTreeSet<String> {
        let words = |active| {
            self.entities()
                .iter()
                .filter(move |e| e.active == active && !e.from_blocklist() && !e.batch_public)
                .flat_map(|e| &e.aliases)
                .filter(|a| a.tag.is_some())
                .map(|a| normalized(&a.original))
        };
        let mut retired: BTreeSet<_> = words(false).collect();
        for w in words(true).chain(self.rules().block.iter().map(|s| normalized(s))) {
            retired.remove(&w);
        }
        retired
    }

    pub fn detect(&self, input: &str) -> Detection {
        let mut result = self.detect_cell(input, None);
        refine_batch(&mut [(input, &mut result)]);
        result
    }

    pub(crate) fn detect_cell(&self, input: &str, column: Option<security::Column>) -> Detection {
        DetectionIndex::new(self).detect_cell(input, column)
    }

    #[cfg(feature = "ner-eval")]
    pub(crate) fn registered_hits(&self, input: &str) -> Vec<Hit> {
        DetectionIndex::new(self).registered_hits(input)
    }

    /// 只在评测构建中返回实际替换区间和篇内实体序号，不输出原文或映射本。
    #[cfg(feature = "ner-eval")]
    pub fn evaluation_replacements(input: &str) -> Result<Vec<(usize, usize, usize)>> {
        let mut project = Self::new("离线评测".into())?;
        project.mask_detected(input.as_bytes())?;
        project.evaluation_positions(input)
    }

    /// 调用方须先在相同输入上成功执行 mask。仅供离线评测核对实际登记区间。
    #[cfg(feature = "ner-eval")]
    pub fn evaluation_positions(&self, input: &str) -> Result<Vec<(usize, usize, usize)>> {
        let project = self;
        let mut indices = BTreeMap::new();
        for (index, entity) in project.entities().iter().enumerate() {
            for alias in &entity.aliases {
                if alias.tag.is_some() {
                    indices.insert(normalized(&alias.original), index);
                }
            }
        }
        project
            .registered_hits(input)
            .into_iter()
            .filter(|h| h.kind != "literal")
            .map(|h| {
                let key = normalized(&input[h.start..h.end]);
                Ok((h.start, h.end, *indices.get(&key).ok_or(Error::Invalid)?))
            })
            .collect()
    }

    /// 插件仅补充不重叠的待复核候选，绝不写入项目或自动替换。
    pub fn detect_with_gliner(
        &self,
        input: &str,
        plugin: &dyn GlinerMultiV21,
    ) -> Result<Detection> {
        self.detect_with_model(input, plugin)
    }

    /// 复筛规则后，只追加不重叠的待确认提示。
    pub fn detect_with_model(&self, input: &str, plugin: &dyn EntityModel) -> Result<Detection> {
        let mut result = self.detect(input);
        let extra = self.rescreen(
            input,
            &mut result,
            plugin,
            plugin.predict(input, &|| false)?,
        )?;
        prefer_strong_people(&mut [(input, &mut result)]);
        result
            .hits
            .extend(extra.into_iter().filter(|h| !h.conflict).map(|i| i.hit));
        result.hits.sort_by_key(|h| h.start);
        Ok(result)
    }

    /// 备选独立于 Detection，不能打破规则区间不重叠的约束。
    pub fn model_hints(
        &self,
        input: &str,
        result: &Detection,
        model: &dyn EntityModel,
        predictions: Vec<Prediction>,
    ) -> Result<Vec<ReviewHint>> {
        let retired = self.retired_words();
        let mut hints = model.review(input, &result.hits, predictions)?;
        let (_, map) = normalize(input);
        let edges: Vec<_> = map.into_iter().flatten().collect();
        for item in &hints {
            let h = &item.hit;
            if !h.review
                || input
                    .get(h.start..h.end)
                    .is_none_or(|s| s.trim().is_empty())
                || edges.binary_search(&h.start).is_err()
                || edges.binary_search(&h.end).is_err()
            {
                return Err(Error::Invalid);
            }
        }
        hints.retain(|item| {
            let h = &item.hit;
            let word = &input[h.start..h.end];
            !retired.contains(&normalized(word)) && !self.rules().allowed(word)
        });
        Ok(hints)
    }

    /// 保持规则结果只读。模型区间单独返回，不能进入自动登记。
    pub fn review_hints(
        &self,
        input: &str,
        result: &Detection,
        suggestions: Vec<Suggestion>,
    ) -> Result<Vec<Hit>> {
        let retired = self.retired_words();
        let mut extra = vec![];
        let mut boundaries = vec![false; input.len() + 1];
        for (start, _) in input.grapheme_indices(true) {
            boundaries[start] = true;
        }
        boundaries[input.len()] = true;
        for item in suggestions {
            let r = item.range;
            let word = input.get(r.clone()).ok_or(Error::Invalid)?;
            if word.trim().is_empty() || !boundaries[r.start] || !boundaries[r.end] {
                return Err(Error::Invalid);
            }
            let i = result.hits.partition_point(|h| h.end <= r.start);
            if retired.contains(&normalized(word))
                || self.rules().allowed(word)
                || result.hits.get(i).is_some_and(|h| h.start < r.end)
            {
                continue;
            }
            let mut h = Hit::new(r, category(item.kind));
            h.review = true;
            extra.push(h);
        }
        Ok(longest(extra, input))
    }
}
mod natural;
pub use natural::NaturalHint;
#[cfg(test)]
mod tests {
    use super::structured::{luhn, valid_date, valid_id, valid_uscc};
    use super::*;
    use std::collections::BTreeSet;

    #[cfg(feature = "ner-eval")]
    #[test]
    fn eval_reports_real_replacements_and_alias_identity() {
        let text = "甲方：幻屿霁珀智造有限公司（以下简称“霁珀智造”）。霁珀智造签收。";
        let spans = Project::evaluation_replacements(text).unwrap();
        let words: Vec<_> = spans.iter().map(|&(a, b, id)| (&text[a..b], id)).collect();
        assert_eq!(
            words,
            [
                ("幻屿霁珀智造有限公司", 0),
                ("霁珀智造", 0),
                ("霁珀智造", 0)
            ],
            "请按登记后的篇内实体编号统计全称和简称"
        );
        let pending = text.replace("霁珀智造", "霁珀");
        assert!(matches!(
            Project::evaluation_replacements(&pending),
            Err(Error::Review)
        ));
    }

    #[test]
    fn checksums_and_context() {
        for (s, check) in [
            ("990000196301010015", valid_id as fn(&[u8]) -> bool),
            ("91990000700000001P", valid_uscc),
            ("9909000000000003", luhn),
        ] {
            assert!(check(s.as_bytes()));
            let mut changed = s.as_bytes().to_vec();
            *changed.last_mut().unwrap() = b'0';
            assert!(!check(&changed));
        }
        assert!(valid_date(b"20000229"));
        assert!(!valid_date(b"19000229"));
        assert!(!valid_date(b"20250431"));
        assert!(!valid_uscc(b"91990000I00000001P"));
        assert!(recognize("流水号 9909000000000003，条款编号 110012，联系人：待指定。").is_empty());
        assert_eq!(recognize("对公账号 9909000000000003")[0].kind, "account");
    }

    fn check_projection(s: &str) {
        let (text, expected) = normalize(s);
        let reference: String = s.graphemes(true).flat_map(|g| g.nfkc()).collect();
        assert_eq!(text, reference);
        assert!(grapheme_boundaries(s).eq(expected.iter().flatten().copied()));
        let compact = Compact::new(s);
        let bytes = s
            .char_indices()
            .filter(|(_, c)| !crate::model::ignored(*c))
            .flat_map(|(i, c)| i..i + c.len_utf8());
        assert!(
            (0..compact.text.len())
                .map(|i| compact.original(i))
                .eq(bytes)
        );
        let map = Projection::new(s);
        assert_eq!(map.text, text);
        for (i, at) in expected.iter().enumerate() {
            assert_eq!(map.original(i), *at, "{s} {i}");
        }
    }

    #[test]
    fn manual_matches_preserve_grapheme_edges_and_skip_only_inner_spaces() {
        let text = "  ㍿ Ａ\u{200b}Ｂ  株式会社AB  ";
        let matches: Vec<_> = matching_ranges(text, "株式会社AB")
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(matches, ["㍿ Ａ\u{200b}Ｂ", "株式会社AB"]);
        assert!(matching_ranges("㍿", "会社").is_empty());
        assert!(matching_ranges("㍿", "株式").is_empty());
        let body = format!("{}沈虚甲", "合成材料。".repeat(65536));
        let tail = matching_ranges(&body, "沈虚甲");
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0], body.len() - "沈虚甲".len()..body.len());
    }

    #[test]
    fn sparse_projection_matches_complete_grapheme_map() {
        for s in [
            "",
            "标准段落。",
            " 甲 \t 乙\u{200b}\u{200c}丙 \r\n  ",
            "  \u{200b}\t ",
            "甲㍿乙ＡＢＣa\u{301}👩‍👧\r\n㌀丁",
            "⒈㏎℉🧑🏽‍💻半角ｶﾞ",
        ] {
            check_projection(s);
        }
    }

    proptest::proptest! {
        #[test]
        fn arbitrary_grapheme_offsets(s in "(?s).{0,160}") {
            check_projection(&s);
        }
    }

    #[test]
    fn exact_original_offsets() {
        let text = "📎e\u{301}㍿：证券代码：６８０００１。邮箱 a@x.invalid";
        let hits = recognize(text);
        let slices: Vec<_> = hits.iter().map(|h| &text[h.start..h.end]).collect();
        assert_eq!(slices, ["６８０００１", "a@x.invalid"]);
        assert!(recognize("").is_empty());
    }

    #[test]
    fn definitions_and_exclusions() {
        for text in [
            "桐梦有限公司（以下简称“桐梦”）。桐梦。",
            "桐梦有限公司（下称「桐梦」）。桐梦。",
            "桐梦｜指｜桐梦有限公司\n桐梦。",
            "桐梦\t指\t桐梦有限公司\n桐梦。",
        ] {
            let hits = recognize(text);
            assert_eq!(hits.iter().filter(|h| h.kind == "org").count(), 1);
            assert_eq!(
                hits.iter()
                    .filter(|h| h.kind == "alias" && h.review)
                    .count(),
                2
            );
        }
        assert_eq!(
            recognize("桐梦有限公司 (hereinafter \"Dream Co\")。Dream Co。").len(),
            3
        );
        for suffix in [
            "以下统称“共同方”",
            "以下合称“共同方”",
            "下称“甲方”",
            "以下简称“托管人”",
        ] {
            assert_eq!(recognize(&format!("桐梦有限公司（{suffix}）")).len(), 1);
        }
        assert!(recognize("甲方 | 指 | 仅为说明").is_empty());
    }

    #[test]
    fn synthetic_corpus_integrity() {
        let mut ids = BTreeSet::new();
        let mut docs = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        for line in include_str!("../../../fixtures/eval/synthetic.jsonl").lines() {
            let row: serde_json::Value = serde_json::from_str(line).unwrap();
            let text = row["text"].as_str().unwrap();
            assert!(ids.insert(row["id"].to_string()));
            assert!(docs.insert(text.to_owned()));
            kinds.insert(row["kind"].to_string());
            let mut cursor = 0;
            let hits = recognize(text);
            assert!(hits.windows(2).all(|pair| pair[0].end <= pair[1].start));
            for span in row["gold"].as_array().unwrap() {
                let a = span[0].as_u64().unwrap() as usize;
                let b = span[1].as_u64().unwrap() as usize;
                let kind = span[2].as_str().unwrap();
                assert!(cursor <= a && a < b);
                cursor = b;
                let value: String = text[a..b].nfkc().collect();
                match kind {
                    "id" => assert!(valid_id(value.as_bytes())),
                    "uscc" => assert!(valid_uscc(value.as_bytes())),
                    "card" => assert!(luhn(value.as_bytes())),
                    _ => {}
                }
                if !matches!(kind, "org" | "person") {
                    assert!(
                        hits.iter()
                            .any(|h| (h.start, h.end, h.kind) == (a, b, kind)),
                        "检查规范化、校验位、上下文或简称规则：{} {kind} {a}..{b}",
                        row["id"]
                    );
                }
            }
        }
        assert_eq!((ids.len(), docs.len(), kinds.len()), (200, 200, 6));
    }
}
