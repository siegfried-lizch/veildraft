use super::*;
use crate::{model::Batch, ner::protect};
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

// XML 的原始字节、单个文字节点、跨 run 拼接和逻辑段落会重复查到同一处。
// 只接受实际可读块给出的区间，未映射部件、属性、注释和公式没有凭证。
#[derive(Default)]
struct PartProof {
    archive: bool,
    raw_nodes: Vec<Range<usize>>,
    prefixes: Fragments,
    regions: Fragments,
}
#[derive(Default)]
struct Fragments(BTreeMap<usize, Vec<Range<usize>>>);
impl Fragments {
    fn record(&mut self, span: &office::Span, ranges: impl IntoIterator<Item = Range<usize>>) {
        for range in ranges {
            let at = span.nodes.partition_point(|(r, _)| r.end <= range.start);
            for (r, node) in span.nodes[at..]
                .iter()
                .take_while(|(r, _)| r.start < range.end)
            {
                if !r.is_empty() {
                    self.0
                        .entry(node.start)
                        .or_default()
                        .push(range.start.saturating_sub(r.start)..range.end.min(r.end) - r.start);
                }
            }
        }
    }
    fn get(&self, pos: usize) -> &[Range<usize>] {
        self.0.get(&pos).map(Vec::as_slice).unwrap_or_default()
    }
}
fn verified_ranges(raw: &str, normalized: &str, proof: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut ranges = normalized_ranges(raw, normalized, proof);
    // XML 格式缩进归一化后，合并相邻的同一命中片段。
    ranges.dedup_by(|next, prev| {
        if prev.end == next.start {
            prev.end = next.end;
            true
        } else {
            false
        }
    });
    ranges
}
fn covered(ranges: &[Range<usize>], r: Range<usize>) -> bool {
    ranges
        .get(ranges.partition_point(|p| p.end <= r.start))
        .is_some_and(|p| p.start <= r.start && r.end <= p.end)
}
pub(crate) fn region_ranges(raw: &str, normalized: &str) -> Vec<Range<usize>> {
    normalized_ranges(raw, normalized, &protect::regional_ranges(raw, &[]))
}
pub(crate) fn prefix_ranges(raw: &str, normalized: &str) -> Vec<Range<usize>> {
    normalized_ranges(
        raw,
        normalized,
        &protect::prefixes(raw, &[]).collect::<Vec<_>>(),
    )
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
    prefixes: BTreeSet<usize>,
    numbers: BTreeSet<usize>,
    bare: BTreeSet<usize>,
    hits: Vec<Leak>,
    file: Fingerprint,
}
enum NumberContext<'a> {
    Normal,
    Part {
        excluded: Option<&'a BTreeSet<usize>>,
        scaled: Option<&'a BTreeMap<usize, &'a [Range<usize>]>>,
    },
    WordXml,
    NonMonetary,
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
        let mut prefixes = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        let mut bare = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut add = |word: &str, tag: String, id: Option<Id>, region: bool, prefix: bool| {
            let value = normalized(word);
            if value.is_empty() || !seen.insert((value.clone(), id)) {
                return;
            }
            let i = items.len();
            items.push((tag, id, word.to_owned()));
            if prefix {
                prefixes.insert(i);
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
                        protect::eligible(e, a, project.rules()),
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
            prefixes,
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
        self.part_verified(path, data, decoded, numbers, ranges, PartProof::default())
    }
    fn part_verified(
        &mut self,
        path: &str,
        data: &[u8],
        decoded: Option<&str>,
        numbers: NumberContext<'_>,
        ranges: &[Range<usize>],
        mut proof: PartProof,
    ) -> Result<()> {
        let mut counts = BTreeMap::<usize, usize>::new();
        let mut snippets = BTreeMap::new();
        proof.raw_nodes.sort_unstable_by_key(|r| r.start);
        proof.raw_nodes.dedup();
        let archive_payload = proof.archive && !self.prefixes.is_empty();
        // ZIP 成员（包括内嵌工作簿）各自解包检查。容器的文件名、额外数据、
        // 注释和二进制成员绝不继承正文的公共名称豁免。
        let mut payloads = vec![];
        if archive_payload {
            let mut z =
                zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| Error::Document)?;
            for i in 0..z.len() {
                let f = z.by_index_raw(i).map_err(|_| Error::Document)?;
                let start = f.data_start().ok_or(Error::Document)? as usize;
                payloads.push(
                    start
                        ..start
                            .checked_add(f.compressed_size() as usize)
                            .ok_or(Error::Document)?,
                );
            }
            payloads.sort_unstable_by_key(|r| r.start);
        }
        for m in self.raw.find_overlapping_iter(data) {
            let id = self.raw_ids[m.pattern().as_usize()];
            if self.prefixes.contains(&id)
                && (decoded.is_some()
                    || covered(&payloads, m.range())
                    || (covered(&proof.raw_nodes, m.range())
                        && data[m.range()] == *normalized(&self.items[id].2).as_bytes()))
            {
                continue;
            }
            // 可读 XML 和正文中的地区用解码后的区间核对。二进制内的命中仍拦截。
            if self.regions.contains(&id)
                && (office::xml_part(path) || decoded.is_some() || proof.archive)
            {
                continue;
            }
            *counts.entry(id).or_default() += 1;
        }
        let mut search = |raw: &str,
                          values: bool,
                          regions: Option<&[Range<usize>]>,
                          bare: bool,
                          spans: &[Range<usize>],
                          prefixes: Option<&[Range<usize>]>| {
            let s = normalized(raw);
            let scaled = normalized_ranges(raw, &s, spans);
            let mut protected = None;
            let mut verified = None;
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
                if self.prefixes.contains(&id) {
                    let Some(proof) = prefixes else { continue };
                    let allowed = verified.get_or_insert_with(|| verified_ranges(raw, &s, proof));
                    if covered(allowed, m.range()) {
                        continue;
                    }
                }
                if self.regions.contains(&id) {
                    let Some(proof) = regions else { continue };
                    let allowed = protected.get_or_insert_with(|| verified_ranges(raw, &s, proof));
                    if covered(allowed, m.range()) {
                        continue;
                    }
                }
                snippets.entry(id).or_insert_with(|| context(&s, m.range()));
                *local.entry(id).or_insert(0usize) += 1;
            }
            for (id, n) in local {
                let v = counts.entry(id).or_default();
                *v = (*v).max(n);
            }
        };
        if proof.archive
            && (!self.regions.is_empty() || !self.numbers.is_empty() || !self.prefixes.is_empty())
        {
            let archive =
                zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| Error::Document)?;
            search(
                &String::from_utf8_lossy(archive.comment()),
                true,
                Some(&[]),
                true,
                &[],
                Some(&[]),
            );
        }
        if let Some(text) = decoded {
            let keep = if self.prefixes.is_empty() {
                vec![]
            } else {
                protect::prefixes(text, &[]).collect()
            };
            let areas = if self.regions.is_empty() {
                vec![]
            } else {
                protect::regional_ranges(text, &[])
            };
            search(
                text,
                true,
                Some(&areas),
                !matches!(numbers, NumberContext::NonMonetary),
                ranges,
                Some(&keep),
            )
        }
        if decoded.is_none() && (office::xml_part(path) || data.starts_with(b"<")) {
            let xml = std::str::from_utf8(data).map_err(|_| Error::Document)?;
            let doc = office::parse(xml)?;
            // 先按跨 run 的可读正文取摘要，保留各节点已经核实的公共名称和地区范围。
            let mut joined = String::new();
            let mut joined_proof = vec![];
            let mut joined_regions = vec![];
            for n in doc.descendants().filter(|n| n.is_text()) {
                let offset = joined.len();
                let start = n.range().start;
                joined_regions.extend(
                    proof
                        .regions
                        .get(start)
                        .iter()
                        .map(|r| offset + r.start..offset + r.end),
                );
                joined_proof.extend(
                    proof
                        .prefixes
                        .get(start)
                        .iter()
                        .map(|r| offset + r.start..offset + r.end),
                );
                joined.push_str(n.text().unwrap_or(""));
            }
            search(
                &joined,
                false,
                Some(&joined_regions),
                false,
                &[],
                Some(&joined_proof),
            );
            for n in doc.descendants() {
                if n.is_text() || n.is_comment() {
                    let s = n.text().unwrap_or("");
                    let allowed = proof.prefixes.get(n.range().start);
                    let formula = n.parent().is_some_and(|p| p.tag_name().name() == "f");
                    if formula {
                        // 行列坐标并非数值常量，不能把 $B$3 当作金额 3。
                        static CELL: std::sync::LazyLock<regex::Regex> =
                            std::sync::LazyLock::new(|| {
                                regex::Regex::new(r"(?i)\$?[a-z]{1,3}\$?[0-9]+").unwrap()
                            });
                        search(
                            &CELL.replace_all(s, "#"),
                            true,
                            Some(&[]),
                            true,
                            &[],
                            Some(&[]),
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
                        let word_text = matches!(numbers, NumberContext::WordXml)
                            && n.parent().is_some_and(|p| {
                                matches!(p.tag_name().name(), "t" | "delText")
                                    && p.ancestors().any(|a| a.tag_name().name() == "p")
                            });
                        let instruction = matches!(numbers, NumberContext::WordXml)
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
                                &PICTURE.replace_all(s, "#"),
                                value,
                                Some(&[]),
                                true,
                                &[],
                                Some(&[]),
                            );
                        } else {
                            search(
                                s,
                                value && !word_text,
                                n.is_comment().then_some(&[]),
                                !excluded,
                                spans,
                                Some(allowed),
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
                        a.value(),
                        value || a.name() == "instr" || path.starts_with("docprops/"),
                        Some(&[]),
                        true,
                        &[],
                        Some(&[]),
                    );
                }
            }
        }
        // 仍逐一核对文件名、原始字节及压缩区间外的容器信息。
        search(path, false, Some(&[]), false, &[], Some(&[]));
        search(
            &String::from_utf8_lossy(data),
            decoded.is_none()
                && !office::xml_part(path)
                && !matches!(path, "ZIP" | "PDF")
                && !office::image(path)
                && std::str::from_utf8(data).is_ok(),
            None,
            true,
            &[],
            if archive_payload || decoded.is_some() {
                None
            } else {
                Some(&proof.raw_nodes)
            },
        );
        if archive_payload {
            // 对压缩区间以外的容器信息也做去空白匹配。字面量仍由上方原始字节检查兜底。
            let mut cursor = 0;
            for (i, next) in payloads
                .iter()
                .map(|r| r.start)
                .chain([data.len()])
                .enumerate()
            {
                let bytes = data.get(cursor..next).ok_or(Error::Document)?;
                search(
                    &String::from_utf8_lossy(bytes),
                    false,
                    None,
                    false,
                    &[],
                    Some(&[]),
                );
                if let Some(r) = payloads.get(i) {
                    cursor = r.end;
                }
            }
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
        let (Some(gap), Some(part)) = (text.get(cursor..r.start), text.get(r.clone())) else {
            return vec![];
        };
        joined.push_str(&normalized(gap));
        let start = joined.len();
        joined.push_str(&normalized(part));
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
            let mut proofs = BTreeMap::<&str, PartProof>::new();
            if let Some(g) = &gate
                && (!g.prefixes.is_empty() || !g.regions.is_empty())
            {
                for b in view.office.own_blocks(&view.blocks) {
                    let Some(span) = &b.xml else { continue };
                    let proof = proofs.entry(&span.path).or_default();
                    if !g.prefixes.is_empty() {
                        proof
                            .prefixes
                            .record(span, protect::prefixes(&b.text, &span.breaks));
                        proof.raw_nodes.extend(
                            span.nodes
                                .iter()
                                .filter(|(_, node)| !proof.prefixes.get(node.start).is_empty())
                                .map(|(_, node)| node.clone()),
                        );
                    }
                    if !g.regions.is_empty() {
                        proof
                            .regions
                            .record(span, protect::regional_ranges(&b.text, &span.breaks));
                    }
                }
            }
            let mut invalid = None;
            for (path, bytes) in parts {
                let nested =
                    matches!(format, Format::Pptx | Format::Docx) && office::workbook(&path);
                if let Some(g) = &mut gate {
                    // 结构检查看规范路径，残留同时看原始拼写和解码后保留大小写的路径。
                    let name = &physical[&path];
                    let decoded = office::relations::decode(name)?;
                    let context = if format == Format::Docx
                        && path.starts_with("word/")
                        && !path.starts_with("word/charts/")
                    {
                        NumberContext::WordXml
                    } else {
                        NumberContext::Part {
                            excluded: exclusions.get(&path),
                            scaled: nodes.get(&path),
                        }
                    };
                    let mut proof = proofs.remove(path.as_str()).unwrap_or_default();
                    proof.archive = nested;
                    g.part_verified(&decoded, &bytes, None, context, &[], proof)?;
                    if *name != decoded {
                        g.part(name, &[], Some(""))?;
                    }
                }
                if nested {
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
                    let context = if contextual
                        || b.xml
                            .as_ref()
                            .is_some_and(|span| span.non_monetary(&exclusions))
                    {
                        NumberContext::NonMonetary
                    } else {
                        NumberContext::Normal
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
                g.part_verified(
                    "ZIP",
                    data,
                    None,
                    NumberContext::Normal,
                    &[],
                    PartProof {
                        archive: true,
                        ..Default::default()
                    },
                )?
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
