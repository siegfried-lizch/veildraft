//! 只读全文视图。所有返回给 WebView 的区间都是 UTF-16 半开区间。
use super::*;
use aho_corasick::{AhoCorasick, MatchKind};
use zeroize::Zeroize;
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
pub enum State {
    WillMask,
    NeedsReview,
    Excluded,
    PublicKept,
}
use State::*;
pub struct Term {
    pub original: String,
    pub tag: Option<String>,
    pub state: State,
}
impl Drop for Term {
    fn drop(&mut self) {
        self.original.zeroize();
        self.tag.zeroize();
    }
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Overlay {
    pub excluded_originals: Vec<String>,
    pub included_public_originals: Vec<String>,
    pub included_region_originals: Vec<String>,
    pub included_low_confidence_originals: Vec<String>,
    pub extra_originals: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Request {
    pub query: Option<String>,
    pub offset: usize,
    pub limit: Option<usize>,
    pub overlay: Overlay,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<'a> {
    pub total_blocks: usize,
    pub query: Option<String>,
    pub total_matches: usize,
    pub matched_block_count: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub blocks: Vec<Section<'a>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Section<'a> {
    pub block_index: usize,
    pub location: &'a str,
    pub text: &'a str,
    pub highlights: Vec<Highlight<'a>>,
    pub search_matches: Vec<Range<usize>>,
}
#[derive(Serialize)]
pub struct Highlight<'a> {
    pub start: usize,
    pub end: usize,
    pub original: &'a str,
    pub tag: Option<String>,
    pub state: State,
}
pub fn valid_term(word: &str) -> bool {
    !word.trim().is_empty()
        && word.chars().count() <= 120
        && !word.chars().any(char::is_control)
        && word.chars().any(char::is_alphanumeric)
        && !collision(word)
}
pub fn check_selection(text: &str, range: Range<usize>, word: &str) -> Result<()> {
    let slice = |offset| {
        let mut units = 0;
        for (i, c) in text.char_indices() {
            if units == offset {
                return Some(i);
            }
            units += c.len_utf16();
        }
        (units == offset).then_some(text.len())
    };
    if !valid_term(word)
        || text.get(
            slice(range.start).ok_or(Error::Invalid)?..slice(range.end).ok_or(Error::Invalid)?,
        ) != Some(word)
    {
        return Err(Error::Invalid);
    }
    Ok(())
}
#[derive(Default)]
struct Cursor {
    byte: usize,
    units: usize,
}
impl Cursor {
    fn range(&mut self, text: &str, span: Range<usize>) -> Range<usize> {
        let start = self.units + text[self.byte..span.start].encode_utf16().count();
        self.byte = span.end;
        self.units = start + text[span].encode_utf16().count();
        start..self.units
    }
}
pub fn sections<'a>(location: &'a str, text: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.split('\n')
        .map(move |line| (location, line.trim_end_matches('\r')))
}
pub fn page<'a>(
    blocks: impl Iterator<Item = (&'a str, &'a str)>,
    terms: &[Term],
    project: Option<&Project>,
    request: Request,
) -> Result<Page<'a>> {
    render(blocks, terms, project, request, None)
}

struct Mark<'a> {
    span: Range<usize>,
    tag: Option<&'a String>,
    state: State,
}

// 在原文坐标里处理重叠，最后一次性转为 UTF-16，避免逐条重扫长段落。
fn combine_marks(mut marks: Vec<Mark<'_>>) -> Vec<Mark<'_>> {
    marks.sort_by_key(|m| (m.span.start, std::cmp::Reverse(m.span.end)));
    let mut out = Vec::<Mark>::with_capacity(marks.len());
    for mark in marks {
        if let Some(prev) = out.last_mut()
            && mark.span.start < prev.span.end
        {
            if mark.state == WillMask {
                if prev.state == WillMask && mark.span.end > prev.span.end {
                    // 交叉区间合并后会分配新代号，不能显示任一短词的代号。
                    prev.span.end = mark.span.end;
                    prev.tag = None;
                } else if prev.state == NeedsReview {
                    *prev = mark;
                }
            }
        } else {
            out.push(mark);
        }
    }
    out
}

struct Positions<'a> {
    plan: &'a MaskPlan,
    lines: BTreeMap<usize, Vec<(&'a str, Range<usize>)>>,
}

/// 全文匹配已提示的词，再把跨行命中切回各行的字节范围。
pub fn scan_page<'a>(
    fragments: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    file: Fingerprint,
    plan: &MaskPlan,
    terms: &[Term],
    project: Option<&Project>,
    request: Request,
) -> Result<Page<'a>> {
    let blocks = fragments
        .clone()
        .flat_map(|(loc, text)| sections(loc, text));
    if plan.model_sites.is_empty() {
        return render(
            blocks,
            terms,
            project,
            request,
            Some(Positions {
                plan,
                lines: BTreeMap::new(),
            }),
        );
    }
    if !plan.contains_file(file) {
        return Err(Error::Stale);
    }
    let matcher = plan.model_matcher();
    let mut positions = Positions {
        plan,
        lines: BTreeMap::new(),
    };
    let mut line = 0;
    for (_, text) in fragments {
        let sites = matcher(text);
        if !sites.is_empty() {
            let starts: Vec<_> = std::iter::once(0)
                .chain(text.match_indices('\n').map(|(i, _)| i + 1))
                .collect();
            for hit in sites {
                let range = hit.start..hit.end;
                let Some((key, _)) = plan
                    .model_sites
                    .get_key_value(&normalized(&text[range.clone()]))
                else {
                    continue;
                };
                let idx = starts.partition_point(|&start| start <= range.start) - 1;
                for (i, &start) in starts
                    .iter()
                    .enumerate()
                    .skip(idx)
                    .take_while(|(_, start)| **start < range.end)
                {
                    let end = starts.get(i + 1).map_or(text.len(), |n| n - 1);
                    let range = range.start.max(start) - start..range.end.min(end) - start;
                    if !range.is_empty() {
                        positions
                            .lines
                            .entry(line + i)
                            .or_default()
                            .push((key, range));
                    }
                }
            }
            line += starts.len();
        } else {
            line += text.split('\n').count();
        }
    }
    render(blocks, terms, project, request, Some(positions))
}

fn render<'a>(
    blocks: impl Iterator<Item = (&'a str, &'a str)>,
    terms: &[Term],
    project: Option<&Project>,
    request: Request,
    positions: Option<Positions<'_>>,
) -> Result<Page<'a>> {
    let Request {
        query,
        offset,
        limit,
        overlay: o,
    } = request;
    let query = query
        .map(|q| q.trim_matches(char::is_control).to_owned())
        .filter(|s| !s.is_empty());
    if query
        .as_ref()
        .is_some_and(|q| q.chars().count() > 120 || q.chars().any(char::is_control))
        || o.excluded_originals.len() > 1000
        || o.included_region_originals.len() > 10000
        || o.included_public_originals.len() > 500
        || o.included_low_confidence_originals.len() > 500
        || o.extra_originals.len() > 500
        || o.extra_originals.iter().any(|s| !valid_term(s))
    {
        return Err(Error::Invalid);
    }
    let key = normalized;
    let mut words = BTreeMap::new();
    let retired = project.map(Project::retired_words).unwrap_or_default();
    for t in terms {
        if !retired.contains(&normalized(&t.original)) {
            words.insert(key(&t.original), (t.tag.as_ref(), t.state));
        }
    }
    if let Some(p) = project {
        for a in p
            .entities()
            .iter()
            .filter(|e| e.active && e.kind != crate::model::Kind::Region)
            .flat_map(|e| &e.aliases)
            .filter(|a| a.tag.is_some())
        {
            words.entry(key(&a.original)).or_insert((
                a.tag.as_ref(),
                if p.rules().allowed(&a.original) {
                    Excluded
                } else if a.confirmed {
                    WillMask
                } else {
                    NeedsReview
                },
            ));
        }
    }
    for word in o
        .extra_originals
        .iter()
        .chain(&o.included_low_confidence_originals)
        .chain(&o.included_public_originals)
        .chain(&o.included_region_originals)
    {
        if !valid_term(word) {
            return Err(Error::Invalid);
        }
        words.entry(key(word)).or_insert((None, WillMask)).1 = WillMask;
    }
    for word in &o.excluded_originals {
        if let Some(t) = words.get_mut(&key(word)) {
            t.1 = Excluded
        }
    }
    let mut scoped = BTreeMap::new();
    if let Some(plan) = positions.as_ref().map(|p| p.plan) {
        for key in plan.model_sites.keys() {
            if let Some(style) = words.remove(key) {
                scoped.insert(key.as_str(), style);
            }
        }
    }
    // 已选地名从替换索引取实际位置。普通最长词着色会让保留的「江苏省」
    // 挡住已选的「江苏」，也会把机构内部误画成待替换。
    let mut regions = BTreeMap::new();
    let mut prefixes = BTreeSet::new();
    let plan = positions.as_ref().map(|pos| pos.plan);
    let lookup = plan.map(MaskPlan::project).or(project);
    let index = lookup.and_then(|p| {
        for e in p.entities().iter().filter(|e| e.active) {
            for a in &e.aliases {
                let k = key(&a.original);
                if e.kind == crate::model::Kind::Region
                    && words.get(&k).is_some_and(|(_, state)| *state == WillMask)
                {
                    if let Some(style) = words.remove(&k) {
                        regions.insert(k, style);
                    }
                } else if crate::ner::protect::eligible(e, a, p.rules()) {
                    prefixes.insert(k);
                }
            }
        }
        (!regions.is_empty()).then(|| {
            let selected = |k: &str| regions.contains_key(k);
            match plan {
                Some(plan) => plan.term_index(selected),
                None => crate::ner::DetectionIndex::for_regions(p, selected),
            }
        })
    });
    let matcher = AhoCorasick::builder()
        .match_kind(MatchKind::LeftmostLongest)
        .build(words.keys())
        .map_err(|_| Error::Invalid)?;
    let styles: Vec<_> = words.into_values().collect();
    let limit = limit.unwrap_or(80).clamp(1, 200);
    let mut page = Page {
        query,
        offset,
        limit,
        blocks: vec![],
        total_matches: 0,
        total_blocks: 0,
        matched_block_count: 0,
        has_more: false,
    };
    for (block_index, (location, text)) in blocks.enumerate() {
        page.total_blocks += 1;
        let visible = page.matched_block_count >= offset && page.blocks.len() < limit;
        let mut search_matches = vec![];
        if let Some(q) = &page.query {
            let mut cur = Cursor::default();
            let before = page.total_matches;
            for (start, m) in text.match_indices(q) {
                page.total_matches += 1;
                if visible {
                    search_matches.push(cur.range(text, start..start + m.len()));
                }
            }
            if before == page.total_matches {
                continue;
            }
        }
        page.matched_block_count += 1;
        if !visible {
            continue;
        }
        let mut cur = Cursor::default();
        // 与识别管线使用同一字形边界表，NFKC 展开后不能只高亮半个字形。
        let (folded, map) = crate::ner::normalize(text);
        let compact = crate::ner::Compact::new(&folded);
        let protected: BTreeSet<_> = if prefixes.is_empty() {
            BTreeSet::new()
        } else {
            crate::ner::protect::prefixes(text, &[])
                .map(|r| (r.start, r.end))
                .collect()
        };
        let mut marks: Vec<_> = matcher
            .find_iter(&compact.text)
            .filter_map(|m| {
                let span =
                    map[compact.original(m.start())]?..map[compact.original(m.end() - 1) + 1]?;
                if protected.contains(&(span.start, span.end))
                    && prefixes.contains(&compact.text[m.range()])
                {
                    return None;
                }
                let (tag, state) = styles[m.pattern().as_usize()];
                Some(Mark { span, tag, state })
            })
            .collect();
        if let Some(index) = &index {
            let mut selected = Vec::new();
            for hit in index
                .registered_hits(text)
                .into_iter()
                .filter(|h| h.kind == "region")
            {
                let span = hit.start..hit.end;
                if let Some(&(tag, state)) = regions.get(&key(&text[span.clone()])) {
                    selected.push(Mark { span, tag, state });
                }
            }
            marks.retain(|m| {
                !selected
                    .get(selected.partition_point(|r| r.span.end <= m.span.start))
                    .is_some_and(|r| r.span.start < m.span.end)
            });
            marks.extend(selected);
            marks.sort_by_key(|m| m.span.start);
        }
        if let Some(sites) = positions.as_ref().and_then(|p| p.lines.get(&block_index)) {
            for (key, span) in sites {
                if let Some(&(tag, state)) = scoped.get(key)
                    && text.get(span.clone()).is_some()
                {
                    marks.push(Mark {
                        span: span.clone(),
                        tag,
                        state,
                    });
                }
            }
            marks = combine_marks(marks);
        }
        let highlights = marks
            .into_iter()
            .map(|Mark { span, tag, state }| {
                let Range { start, end } = cur.range(text, span.clone());
                Highlight {
                    start,
                    end,
                    original: &text[span],
                    tag: tag.cloned(),
                    state,
                }
            })
            .collect();
        page.blocks.push(Section {
            block_index,
            location,
            text,
            highlights,
            search_matches,
        });
    }
    page.has_more = page.matched_block_count > offset.saturating_add(limit);
    Ok(page)
}
