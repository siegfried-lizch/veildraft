use super::*;
use crate::model::Batch;
use aho_corasick::AhoCorasick;

#[derive(Debug, Clone)]
pub struct Leak {
    pub file: Fingerprint,
    pub part: String,
    pub tag: String,
    pub entity: Option<Id>,
    pub count: usize,
    pub original: String,
    pub snippet: String,
    pub candidate: Option<crate::model::Kind>,
}
/// 地区只豁免实际公共机构内部的区间。其他相同词及隐藏部件仍逐条查。
fn public_spans(s: &str) -> Vec<Range<usize>> {
    crate::ner::recognize(s)
        .into_iter()
        .filter(|h| h.kind == "public")
        .map(|h| h.start..h.end)
        .collect()
}
fn context(s: &str, r: Range<usize>) -> String {
    let a = s[..r.start]
        .char_indices()
        .rev()
        .nth(23)
        .map_or(0, |(i, _)| i);
    let z = s[r.end..]
        .char_indices()
        .nth(24)
        .map_or(s.len(), |(i, _)| r.end + i);
    s[a..z].to_owned()
}
struct Gate {
    raw: AhoCorasick,
    words: AhoCorasick,
    raw_ids: Vec<usize>,
    items: Vec<(String, Option<Id>, String)>,
    regions: BTreeSet<usize>,
    public_aliases: BTreeSet<usize>,
    numbers: BTreeSet<usize>,
    bare: BTreeSet<usize>,
    hits: Vec<Leak>,
    file: Fingerprint,
}
enum NumberContext<'a> {
    Normal,
    Part {
        text_nodes: &'a [TextNode],
        excluded: Option<&'a BTreeSet<usize>>,
        scaled: Option<&'a BTreeMap<usize, &'a [Range<usize>]>>,
    },
    WordXml(&'a [TextNode]),
    Block {
        bare: bool,
        breaks: &'a [usize],
    },
}
fn numeric_substring(s: &str, r: Range<usize>) -> bool {
    let raw = &s[r.clone()];
    let digit = |c: char| c.is_ascii_digit();
    let left = &s[..r.start];
    let right = &s[r.end..];
    // 千分位两边都要有数字。句间逗号、公式参数分隔符不能遮住真正残留。
    (raw.starts_with(digit)
        && (left.ends_with(digit)
            || left.ends_with('.')
            || left.strip_suffix(',').is_some_and(|p| {
                p.ends_with(digit) && raw.bytes().take_while(u8::is_ascii_digit).count() == 3
            })))
        || (raw.ends_with(digit)
            && (right.starts_with(digit)
                || right
                    .strip_prefix('.')
                    .is_some_and(|v| v.starts_with(digit))
                || right
                    .strip_prefix(',')
                    .is_some_and(|v| v.bytes().take_while(u8::is_ascii_digit).count() == 3)))
}

// 正文简称按原段落或单元格核对。只跳过完全落在已解析文本节点内的命中。
struct TextNode {
    bytes: Range<usize>,
    block: usize,
}
fn containing(nodes: &[TextNode], r: Range<usize>) -> Option<usize> {
    nodes
        .get(nodes.partition_point(|v| v.bytes.end <= r.start))
        .filter(|v| v.bytes.start <= r.start && r.end <= v.bytes.end)
        .map(|v| v.block)
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Plain,
    Xml(&'a [TextNode]),
    Joined(&'a [TextNode]),
    Run,
    Block(&'a [usize]),
}

impl Gate {
    fn build(
        project: &Project,
        batches: &[Batch],
        public: &BTreeSet<String>,
        file: Fingerprint,
    ) -> Result<Option<Self>> {
        let mut items = vec![];
        let mut patterns = vec![];
        let mut raw = vec![];
        let mut raw_ids = vec![];
        let mut regions = BTreeSet::new();
        let mut public_aliases = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        let mut bare = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut add = |word: &str, tag: String, id: Option<Id>, region: bool, short: bool| {
            let value = normalized(word);
            if value.is_empty() || !seen.insert((value.clone(), id)) {
                return;
            }
            let i = items.len();
            items.push((tag, id, word.to_owned()));
            if short {
                let suffixes = crate::ner::public_suffixes(&value);
                if !suffixes.is_empty() {
                    public_aliases.insert(i);
                }
            }
            if region {
                regions.insert(i);
            }
            // 数值按可读内容核对，压缩流与字号、宽度等属性不携带业务数值。
            if id.is_none() {
                if numeric::plain(&value) {
                    bare.insert(i);
                }
                numbers.insert(i);
            }
            patterns.push(value);
            if numbers.contains(&i) {
                return;
            }
            let variants: BTreeSet<Vec<u8>> = [
                word.as_bytes().to_vec(),
                word.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                word.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                encoding_rs::GB18030.encode(word).0.into_owned(),
            ]
            .into_iter()
            .collect();
            for data in variants {
                raw_ids.push(i);
                raw.push(data);
            }
        };
        for e in project.entities().iter().filter(|e| e.active) {
            for a in &e.aliases {
                if let Some(tag) = &a.tag
                    && !project.rules().allowed(&a.original)
                    && (e.from_blocklist()
                        || !a.confirmed
                        || !public.contains(&normalized(&a.original)))
                {
                    add(
                        &a.original,
                        tag.clone(),
                        Some(e.id),
                        e.kind == crate::model::Kind::Region
                            && !project.rules().blocked(&a.original),
                        a.form == crate::model::Form::Short
                            && matches!(
                                e.kind,
                                crate::model::Kind::Company | crate::model::Kind::Organization
                            )
                            && !e.from_blocklist()
                            && !project.rules().blocked(&a.original),
                    );
                }
            }
        }
        for n in batches.iter().flat_map(|b| &b.indicators) {
            add(&n.original, n.exported.clone(), None, false, false);
        }
        for a in batches.iter().flat_map(|b| &b.amounts) {
            if a.mode != AmountMode::Pass && a.original != a.exported {
                add(
                    &a.original,
                    if a.mode == AmountMode::Mask {
                        a.exported.clone()
                    } else {
                        "[缩放金额]".into()
                    },
                    None,
                    false,
                    false,
                );
            }
        }
        if items.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            raw: AhoCorasick::new(raw).map_err(|_| Error::Document)?,
            words: AhoCorasick::new(patterns).map_err(|_| Error::Document)?,
            raw_ids,
            regions,
            public_aliases,
            items,
            numbers,
            bare,
            hits: vec![],
            file,
        }))
    }
    fn part(&mut self, path: &str, data: &[u8], decoded: Option<&str>) -> Result<()> {
        self.part_numbers(path, data, decoded, NumberContext::Normal, &[])
    }
    fn part_numbers(
        &mut self,
        path: &str,
        data: &[u8],
        decoded: Option<&str>,
        numbers: NumberContext<'_>,
        ranges: &[Range<usize>],
    ) -> Result<()> {
        let mut counts = BTreeMap::<usize, usize>::new();
        let mut snippets = BTreeMap::new();
        let nodes = match numbers {
            NumberContext::WordXml(nodes)
            | NumberContext::Part {
                text_nodes: nodes, ..
            } => nodes,
            _ => &[][..],
        };
        let readable = decoded.is_some() || office::xml_part(path);
        let utf8 = if readable && !self.public_aliases.is_empty() {
            std::str::from_utf8(data).ok()
        } else {
            None
        };
        for m in self.raw.find_overlapping_iter(data) {
            let id = self.raw_ids[m.pattern().as_usize()];
            if self.public_aliases.contains(&id)
                && &data[m.range()] == self.items[id].2.as_bytes()
                && let Some(text) = utf8
                && (containing(nodes, m.range()).is_some()
                    || crate::ner::public_name_at(text, m.range(), &[]))
            {
                continue;
            }
            // 可读 XML 和正文中的地区用解码后的区间核对。二进制内的命中仍拦截。
            if self.regions.contains(&id)
                && (office::xml_part(path) || decoded.is_some() || path == "ZIP")
            {
                continue;
            }
            *counts.entry(id).or_default() += 1;
        }
        let mut search = |source: Source,
                          raw: &str,
                          values: bool,
                          region_text: bool,
                          bare: bool,
                          spans: &[Range<usize>]| {
            let s = normalized(raw);
            let scaled = normalized_ranges(raw, &s, spans);
            let mut protected = None;
            let mut map = None;
            let mut tokens = crate::ner::PLACEHOLDER.find_iter(&s).peekable();
            let mut local = BTreeMap::new();
            for m in self.words.find_overlapping_iter(&s) {
                let id = m.pattern().as_usize();
                while tokens.peek().is_some_and(|t| t.end() <= m.start()) {
                    tokens.next();
                }
                if self.numbers.contains(&id)
                    && (!values
                        || (!bare && self.bare.contains(&id))
                        || tokens
                            .peek()
                            .is_some_and(|t| t.start() <= m.start() && m.end() <= t.end())
                        || scaled
                            .get(scaled.partition_point(|r| r.end <= m.start()))
                            .is_some_and(|r| r.start <= m.start() && m.end() <= r.end)
                        || numeric_substring(&s, m.range()))
                {
                    continue;
                }
                if readable && self.public_aliases.contains(&id) {
                    if matches!(source, Source::Run) {
                        continue;
                    }
                    let coords = map.get_or_insert_with(|| crate::ner::SourceMap::new(raw));
                    if let Some(r) = coords.range(m.range()) {
                        let breaks = match source {
                            Source::Block(v) => v,
                            _ => &[][..],
                        };
                        let protected = match source {
                            Source::Joined(v) => containing(v, r).is_some(),
                            Source::Xml(v) if containing(v, r.clone()).is_some() => true,
                            _ => crate::ner::public_name_at(raw, r, breaks),
                        };
                        if protected {
                            continue;
                        }
                    }
                }
                if self.regions.contains(&id)
                    && (!region_text
                        || protected
                            .get_or_insert_with(|| public_spans(&s))
                            .iter()
                            .any(|r| r.start <= m.start() && r.end >= m.end()))
                {
                    continue;
                }
                snippets.entry(id).or_insert_with(|| context(&s, m.range()));
                *local.entry(id).or_insert(0usize) += 1;
            }
            for (id, n) in local {
                let v = counts.entry(id).or_default();
                *v = (*v).max(n);
            }
        };
        search(Source::Plain, path, false, true, false, &[]);
        search(
            Source::Xml(nodes),
            &String::from_utf8_lossy(data),
            decoded.is_none()
                && !office::xml_part(path)
                && !matches!(path, "ZIP" | "PDF")
                && !office::image(path)
                && std::str::from_utf8(data).is_ok(),
            false,
            true,
            &[],
        );
        if path == "ZIP" && (!self.regions.is_empty() || !self.numbers.is_empty()) {
            let archive =
                zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| Error::Document)?;
            search(
                Source::Plain,
                &String::from_utf8_lossy(archive.comment()),
                true,
                true,
                true,
                &[],
            );
        }
        if let Some(text) = decoded {
            search(
                match numbers {
                    NumberContext::Block { breaks, .. } => Source::Block(breaks),
                    _ => Source::Plain,
                },
                text,
                true,
                true,
                !matches!(numbers, NumberContext::Block { bare: false, .. }),
                ranges,
            )
        }
        if decoded.is_none() && (office::xml_part(path) || data.starts_with(b"<")) {
            let xml = std::str::from_utf8(data).map_err(|_| Error::Document)?;
            let doc = office::parse(xml)?;
            let mut joined = String::new();
            let mut visible = Vec::<TextNode>::new();
            for n in doc.descendants() {
                if n.is_text() || n.is_comment() {
                    let s = n.text().unwrap_or("");
                    let block = n.is_text().then(|| containing(nodes, n.range())).flatten();
                    if n.is_text() {
                        let start = joined.len();
                        joined.push_str(s);
                        if let Some(block) = block {
                            // 标签间缩进不影响排版。仅同一逻辑块内的文本由段落复查，
                            // 跨段、不同修订及隐藏文本的拼接残留仍在此拦截。
                            if let Some(last) = visible.last_mut()
                                && last.block == block
                                && joined[last.bytes.end..start].trim().is_empty()
                            {
                                last.bytes.end = joined.len();
                            } else {
                                visible.push(TextNode {
                                    bytes: start..joined.len(),
                                    block,
                                });
                            }
                        }
                    }
                    let formula = n.parent().is_some_and(|p| p.tag_name().name() == "f");
                    if formula {
                        // 行列坐标并非数值常量，不能把 $B$3 当作金额 3。
                        static CELL: std::sync::LazyLock<regex::Regex> =
                            std::sync::LazyLock::new(|| {
                                regex::Regex::new(r"(?i)\$?[a-z]{1,3}\$?[0-9]+").unwrap()
                            });
                        search(
                            Source::Plain,
                            &CELL.replace_all(s, "#"),
                            true,
                            true,
                            true,
                            &[],
                        );
                    } else {
                        let value = n.parent().is_none_or(|p| {
                            p.tag_name().name() != "v"
                                || p.parent().is_none_or(|c| c.attribute("t") != Some("s"))
                        });
                        let excluded = matches!(numbers, NumberContext::Part{excluded:Some(offsets),..} if offsets.contains(&n.range().start));
                        let spans = match numbers {
                            NumberContext::Part {
                                scaled: Some(nodes),
                                ..
                            } if n.is_text() => {
                                nodes.get(&n.range().start).copied().unwrap_or_default()
                            }
                            _ => &[][..],
                        };
                        // Word 的正文原子由下方按段/表格的完整视图核对，避免跨 run 数字误判。
                        let word_text = matches!(numbers, NumberContext::WordXml(_))
                            && n.parent().is_some_and(|p| {
                                matches!(p.tag_name().name(), "t" | "delText")
                                    && p.ancestors().any(|a| a.tag_name().name() == "p")
                            });
                        let instruction = matches!(numbers, NumberContext::WordXml(_))
                            && n.parent().is_some_and(|p| {
                                matches!(p.tag_name().name(), "instrText" | "delInstrText")
                            });
                        if instruction {
                            // 域代码的数字图片（\# "0.00"）仅描述格式，等号表达式及结果仍须检查。
                            static PICTURE: std::sync::LazyLock<regex::Regex> =
                                std::sync::LazyLock::new(|| {
                                    regex::Regex::new(r#"\\#\s*(?:"[0#.,%+\- ;]+"|[0#.,%+\-]+)"#)
                                        .unwrap()
                                });
                            search(
                                Source::Plain,
                                &PICTURE.replace_all(s, "#"),
                                value,
                                true,
                                true,
                                &[],
                            );
                        } else {
                            search(
                                if block.is_some() {
                                    Source::Run
                                } else {
                                    Source::Plain
                                },
                                s,
                                value && !word_text,
                                n.is_comment(),
                                !excluded,
                                spans,
                            )
                        }
                    }
                }
                for a in n.attributes() {
                    // 透视缓存的 n@v 是实际数值，x@v 和工作表的共享串索引不是。
                    let placeholder = n.tag_name().name() == "s"
                        && n.parent_element().is_some_and(|p| {
                            matches!(p.tag_name().name(), "sharedItems" | "groupItems")
                        })
                        && a.value()
                            .strip_prefix("条目")
                            .is_some_and(|suffix| suffix.parse::<usize>().is_ok());
                    let value = a.name() == "v"
                        && !placeholder
                        && matches!(n.tag_name().name(), "n" | "s")
                        && n.ancestors().any(|p| {
                            p.is_element()
                                && matches!(
                                    p.tag_name().name(),
                                    "pivotCacheRecords" | "pivotCacheDefinition"
                                )
                        });
                    search(
                        Source::Plain,
                        a.value(),
                        value || a.name() == "instr" || path.starts_with("docprops/"),
                        true,
                        true,
                        &[],
                    );
                }
            }
            search(
                if nodes.is_empty() {
                    Source::Plain
                } else {
                    Source::Joined(&visible)
                },
                &joined,
                false,
                true,
                false,
                &[],
            );
        }
        for (i, count) in counts {
            let (tag, entity, original) = &self.items[i];
            self.hits.push(Leak {
                file: self.file,
                part: path.to_owned(),
                tag: tag.clone(),
                entity: *entity,
                count,
                original: original.clone(),
                candidate: None,
                snippet: snippets.remove(&i).unwrap_or_else(|| original.clone()),
            });
        }
        Ok(())
    }
}
// 只在本次导出、当前文件内有效。先核对实写整块的原始字节，再换算搜索用的规范化坐标。
#[derive(Default)]
pub(super) struct Scaled(BTreeMap<String, (String, Vec<Range<usize>>)>);
impl Scaled {
    pub fn record(&mut self, location: &str, text: &str, ranges: Vec<Range<usize>>) -> Result<()> {
        if !ranges.is_empty()
            && self
                .0
                .insert(location.into(), (text.into(), ranges))
                .is_some()
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    fn verified(&self, location: &str, actual: &str) -> &[Range<usize>] {
        self.0
            .get(location)
            .filter(|(text, _)| text == actual)
            .map_or(&[], |(_, ranges)| ranges.as_slice())
    }
}

fn normalized_ranges(text: &str, key: &str, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    if ranges.is_empty() {
        return vec![];
    }
    let mut result = Vec::with_capacity(ranges.len());
    let mut joined = String::new();
    let mut cursor = 0;
    for r in ranges {
        joined.push_str(&normalized(&text[cursor..r.start]));
        let start = joined.len();
        joined.push_str(&normalized(&text[r.clone()]));
        result.push(start..joined.len());
        cursor = r.end;
    }
    joined.push_str(&normalized(&text[cursor..]));
    // 跨边界的 Unicode 组合可能改变坐标，无法证明时保留原拦截。
    if joined == key { result } else { vec![] }
}

pub(super) struct Scope<'a> {
    pub policy: &'a Policy,
    pub scaled: Scaled,
    // 遮罩后首行可能仅余标签。按写出前的列归属核对，不重新猜测表头。
    pub word_values: Option<BTreeSet<&'a str>>,
}
pub(super) fn check(
    project: &Project,
    format: Format,
    data: &[u8],
    batch: Option<&Batch>,
    public: &BTreeSet<String>,
    encoding: Option<Encoding>,
    scope: Option<Scope>,
) -> Result<Vec<Leak>> {
    let policy = scope.as_ref().map(|c| c.policy);
    let verified = |location: &str, text: &str| {
        scope
            .as_ref()
            .map_or(&[][..], |s| s.scaled.verified(location, text))
    };
    let hash = Sha256::digest(data).into();
    let mut gate = Gate::build(
        project,
        batch.map(std::slice::from_ref).unwrap_or(project.batches()),
        public,
        hash,
    )?;
    let index = crate::ner::DetectionIndex::new(project);
    let mut sensitive = vec![];
    let mut nested_hits = vec![];
    let mut inspect = |path: &str, text: &str, column| {
        for hit in index.detect_cell(text, column).hits {
            let raw = &text[hit.start..hit.end];
            if !matches!(hit.kind, "public" | "region")
                && !index.retired.contains(&normalized(raw))
                && !project.rules().allowed(raw)
                && !public.contains(&normalized(raw))
            {
                if project
                    .entities()
                    .iter()
                    .filter(|e| e.active)
                    .flat_map(|e| &e.aliases)
                    .any(|a| a.tag.is_some() && normalized(&a.original) == normalized(raw))
                {
                    continue;
                }
                sensitive.push(Leak {
                    original: raw.into(),
                    snippet: context(text, hit.start..hit.end),
                    candidate: Some(crate::ner::register::entity_kind(hit.kind, raw)),
                    file: hash,
                    part: path.into(),
                    tag: format!("[待核对·{}]", hit.kind),
                    entity: None,
                    count: 1,
                });
            }
        }
    };
    match format {
        Format::Docx | Format::Xlsx | Format::Pptx => {
            let (parts, physical) = office::unpack(data)?;
            let links = office::validate_package(&parts, format)?;
            let exclusions =
                if format == Format::Xlsx && gate.as_ref().is_some_and(|g| !g.numbers.is_empty()) {
                    office::non_monetary_nodes(&parts, policy.map(|p| &p.columns))?
                } else {
                    BTreeMap::new()
                };
            // 复用检查阶段的段落、单元格与表头语境，绝不把 XML 属性拼入 NER。
            let default_policy = Policy::default();
            let view = Plan::read(
                Input {
                    format,
                    data,
                    policy: policy.unwrap_or(&default_policy),
                },
                Stage::Inspect,
                None,
            )?;
            // 同一常量在 XML 原节点和逻辑单元格各查一次。两个视图均按实写位置核对。
            let mut nodes = BTreeMap::new();
            if format == Format::Xlsx {
                for b in &view.blocks {
                    if let Some(span) = &b.xml
                        && let Some(start) = span.worksheet_node()
                    {
                        let spans = verified(&b.location, &b.text);
                        if !spans.is_empty() {
                            nodes
                                .entry(span.path.clone())
                                .or_insert_with(BTreeMap::new)
                                .insert(start, spans);
                        }
                    }
                }
            }
            let mut text_nodes = BTreeMap::<&str, Vec<TextNode>>::new();
            if gate.as_ref().is_some_and(|g| !g.public_aliases.is_empty()) {
                for (block, b) in view.blocks.iter().enumerate() {
                    if let Some(span) = &b.xml
                        && match format {
                            Format::Docx => {
                                span.path.starts_with("word/")
                                    && !span.path.starts_with("word/charts/")
                            }
                            Format::Pptx => span.path.starts_with("ppt/"),
                            Format::Xlsx => {
                                span.path == "xl/sharedstrings.xml"
                                    || span.path.starts_with("xl/worksheets/")
                            }
                            _ => false,
                        }
                    {
                        text_nodes.entry(&span.path).or_default().extend(
                            span.nodes
                                .iter()
                                .filter(|(r, _)| &b.text[r.clone()] != "\u{2011}")
                                .map(|(_, r)| TextNode {
                                    bytes: r.clone(),
                                    block,
                                }),
                        );
                    }
                }
                for list in text_nodes.values_mut() {
                    list.sort_unstable_by_key(|r| r.bytes.start)
                }
            }
            let mut invalid = None;
            for (path, bytes) in parts {
                if let Some(g) = &mut gate {
                    // 结构检查看规范路径，残留同时看原始拼写和解码后保留大小写的路径。
                    let name = &physical[&path];
                    let decoded = office::relations::decode(name)?;
                    let runs = text_nodes.get(path.as_str()).map_or(&[][..], Vec::as_slice);
                    let context = if format == Format::Docx
                        && path.starts_with("word/")
                        && !path.starts_with("word/charts/")
                    {
                        NumberContext::WordXml(runs)
                    } else {
                        NumberContext::Part {
                            text_nodes: runs,
                            excluded: exclusions.get(&path),
                            scaled: nodes.get(&path),
                        }
                    };
                    g.part_numbers(&decoded, &bytes, None, context, &[])?;
                    if *name != decoded {
                        g.part(name, &[], Some(""))?;
                    }
                }
                if matches!(format, Format::Pptx | Format::Docx) && office::workbook(&path) {
                    for mut hit in check(project, Format::Xlsx, &bytes, batch, public, None, None)?
                    {
                        hit.part = format!("{path}/{}", hit.part);
                        nested_hits.push(hit)
                    }
                    continue;
                }
                if let Err(error) = office::verify(&path, &bytes, &links) {
                    invalid = Some(error)
                }
                if office::xml_part(&path) {
                    let xml = std::str::from_utf8(&bytes).map_err(|_| Error::Document)?;
                    let doc = office::parse(xml)?;
                    for node in doc.descendants().filter(|n| n.is_text()) {
                        let parent = node.parent().map(|n| n.tag_name().name()).unwrap_or("");
                        if matches!(parent, "f" | "definedName" | "instrText" | "delInstrText")
                            || path.starts_with("custom/")
                        {
                            inspect(&path, node.text().unwrap_or(""), None)
                        }
                    }
                }
                if !office::xml_part(&path)
                    && !office::image(&path)
                    && let Ok(value) = std::str::from_utf8(&bytes)
                {
                    inspect(&path, value, None);
                }
            }
            for b in view.blocks {
                if !b.numeric || b.security.is_some() {
                    inspect(&b.location, &b.text, b.security);
                }
                if let Some(g) = &mut gate {
                    let word_text = format == Format::Docx
                        && b.xml.as_ref().is_some_and(|s| s.path.starts_with("word/"));
                    let contextual = word_text
                        && if let Some(selected) =
                            scope.as_ref().and_then(|c| c.word_values.as_ref())
                        {
                            !selected.contains(b.location.as_str())
                        } else {
                            b.column.is_none()
                                && b.field.is_none()
                                && amount::detect(&b.text, b.context()).is_ok_and(|a| a.is_empty())
                        };
                    let excluded = contextual
                        || b.xml
                            .as_ref()
                            .is_some_and(|span| span.non_monetary(&exclusions));
                    let context = NumberContext::Block {
                        bare: !excluded,
                        breaks: b.xml.as_ref().map_or(&[], |s| s.breaks.as_slice()),
                    };
                    let ranges = if b.xml.as_ref().is_some_and(|span| {
                        (format == Format::Docx && span.path == "word/document.xml")
                            || (format == Format::Xlsx && span.worksheet_node().is_some())
                    }) {
                        verified(&b.location, &b.text)
                    } else {
                        &[]
                    };
                    g.part_numbers(&b.location, &[], Some(&b.text), context, ranges)?;
                }
            }
            if let Some(g) = &mut gate {
                g.part("ZIP", data, None)?
            }
            if let Some(error) = invalid
                && gate.as_ref().is_none_or(|g| g.hits.is_empty())
            {
                return Err(error);
            }
        }
        Format::Csv => {
            let encoding = encoding.or_else(|| {
                project
                    .0
                    .documents
                    .iter()
                    .find(|r| r.output == hash)
                    .and_then(|r| r.csv)
            });
            let (_, text) = codec::decode(data, encoding)?;
            let mut csv_ranges = Vec::new();
            for cell in table::parse(&text)? {
                table::safe(&cell.text)?;
                inspect(&cell.location, &cell.text, None);
                if let Some(g) = &mut gate {
                    let ranges = verified(&cell.location, &cell.text);
                    g.part_numbers(
                        &cell.location,
                        cell.text.as_bytes(),
                        Some(&cell.text),
                        NumberContext::Normal,
                        ranges,
                    )?;
                    // CSV 全文含包围引号和双写的引号，不能直接复用解码后字段内的偏移。
                    // 最后一列为空且文件无换行时，合法区间是 len..len。
                    let quoted = text[cell.span.clone()].starts_with('"');
                    let mut shift = cell.span.start + usize::from(quoted);
                    let mut last = 0;
                    for r in ranges {
                        if quoted {
                            shift += cell.text[last..r.start].matches('"').count();
                        }
                        let raw = r.start + shift..r.end + shift;
                        if text.get(raw.clone()) != Some(&cell.text[r.clone()]) {
                            return Err(Error::Invalid);
                        }
                        csv_ranges.push(raw);
                        last = r.end;
                    }
                }
            }
            if let Some(g) = &mut gate {
                g.part_numbers(
                    "正文",
                    data,
                    Some(&text),
                    NumberContext::Normal,
                    &csv_ranges,
                )?;
            }
        }
        Format::Txt | Format::Md => {
            let (_, text) = codec::decode(data, encoding)?;
            inspect("正文", &text, None);
            if let Some(g) = &mut gate {
                g.part_numbers(
                    "正文",
                    data,
                    Some(&text),
                    NumberContext::Normal,
                    verified("正文", &text),
                )?
            }
        }
        #[cfg(not(feature = "pdf"))]
        Format::Pdf => return Err(Error::Document),
        #[cfg(feature = "pdf")]
        Format::Pdf => {
            pdf::verify_raster(data)?;
            if let Some(g) = &mut gate {
                g.part("PDF", data, None)?
            }
        }
    }
    let mut hits = gate.map_or_else(Vec::new, |g| g.hits);
    hits.extend(nested_hits);
    hits.extend(sensitive);
    Ok(hits)
}
impl Project {
    pub fn doc_scan_residue(&self, format: Format, data: &[u8]) -> Result<Vec<Leak>> {
        let mut columns = Columns::new();
        if format == Format::Xlsx {
            for record in &self.0.documents {
                for (sheet, cols) in &record.columns {
                    columns
                        .entry(sheet.clone())
                        .or_default()
                        .extend(cols.iter().cloned());
                }
            }
        }
        check(
            self,
            format,
            data,
            None,
            &BTreeSet::new(),
            None,
            Some(Scope {
                scaled: Scaled::default(),
                policy: &Policy {
                    columns,
                    ..Default::default()
                },
                word_values: None,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_proven_numeric_bytes_are_covered() {
        let mut project = Project::new("合成区间".into()).unwrap();
        let opts = Options {
            mode: AmountMode::Scale,
            scale_confirmed: true,
            ..Default::default()
        };
        project
            .text_mask_inline("付款1元，另付2元。", &opts, true)
            .unwrap();
        let mut gate = Gate::build(&project, project.batches(), &BTreeSet::new(), [0; 32])
            .unwrap()
            .unwrap();
        let text = "前缀　２元，另有2元。";
        let start = text.find('２').unwrap();
        let mut proof = Scaled::default();
        proof
            .record(
                "正文",
                text,
                std::iter::once(start..start + "２元".len()).collect(),
            )
            .unwrap();
        for (loc, actual, count) in [
            ("正文", text, 1),
            ("别处", text, 2),
            ("正文", "前缀　2元，另有2元。", 2),
        ] {
            gate.hits.clear();
            gate.part_numbers(
                loc,
                &[],
                Some(actual),
                NumberContext::Normal,
                proof.verified(loc, actual),
            )
            .unwrap();
            assert_eq!(
                gate.hits.iter().map(|h| h.count).sum::<usize>(),
                count,
                "不得豁免同块额外命中、异块或字节不符的同值"
            );
        }
    }
}
