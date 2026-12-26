use super::*;
use crate::ner::security;
use roxmltree::{Document, Node};
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
mod presentation;
pub(super) mod relations;
use relations::{Links, resolve};
type Parts = BTreeMap<String, Vec<u8>>;
const LIMIT: u64 = 128 << 20;
fn invalid<T>(_: T) -> Error {
    Error::Document
}
pub(super) fn unpack(data: &[u8]) -> Result<(Parts, BTreeMap<String, String>)> {
    let mut zip = ZipArchive::new(Cursor::new(data)).map_err(invalid)?;
    if zip.len() > 10000 || zip.offset() != 0 || zip.has_overlapping_entries().map_err(invalid)? {
        return Err(Error::Document);
    }
    let mut left = LIMIT;
    let mut out = BTreeMap::new();
    let mut physical = BTreeMap::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(invalid)?;
        let original = f.name().map_err(invalid)?.into_owned();
        let name = relations::decode(&original)?.to_lowercase();
        if f.size() > left
            || f.is_symlink()
            || f.enclosed_name().is_none()
            || name.starts_with('/')
            || name.contains(':')
            || name.split('/').any(|p| matches!(p, ".." | "."))
            || physical.insert(name.clone(), original).is_some()
        {
            return Err(Error::Document);
        }
        let size = f.size();
        let mut bytes = Vec::new();
        f.take(size + 1).read_to_end(&mut bytes).map_err(invalid)?;
        if bytes.len() as u64 != size {
            return Err(Error::Document);
        }
        left -= size;
        out.insert(name, bytes);
    }
    Ok((out, physical))
}
pub(super) fn xml_part(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    [".xml", ".rels", ".vml", ".svg"]
        .iter()
        .any(|s| p.ends_with(s))
}
fn utf8(data: &[u8]) -> Result<&str> {
    std::str::from_utf8(data).map_err(invalid)
}
pub(super) fn parse(xml: &str) -> Result<Document<'_>> {
    let doc = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            nodes_limit: 1_000_000,
            ..Default::default()
        },
    )
    .map_err(invalid)?;
    // 表格和段落按祖先归组。先按文档序检查元素层数，避免反复遍历极深子树。
    const MAX_DEPTH: usize = 256;
    let mut ends = Vec::new();
    for node in doc.descendants().filter(Node::is_element) {
        let range = node.range();
        while ends.last().is_some_and(|end| *end <= range.start) {
            ends.pop();
        }
        if ends.len() == MAX_DEPTH {
            return Err(Error::Document);
        }
        ends.push(range.end);
    }
    Ok(doc)
}
// 旧版 VML 常见未声明前缀、裸 &、HTML 换行及未加引号的属性。
// 只修补已知词法偏差；仍须严格解析、按图清理并执行部件残留复查。
fn repair_vml(xml: &str) -> Result<String> {
    use std::sync::LazyLock;
    static AMP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"&(?:amp;|lt;|gt;|quot;|apos;|#[0-9]+;|#x[a-fA-F0-9]+;)?").unwrap()
    });
    static BARE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(\s[\w:.-]+\s*=\s*)([A-Za-z0-9_#.-]+)([\s/>])"#).unwrap()
    });
    let fixed = AMP.replace_all(xml, |c: &regex::Captures<'_>| {
        if &c[0] == "&" {
            "&amp;".into()
        } else {
            c[0].to_owned()
        }
    });
    let mut fixed = BARE
        .replace_all(&fixed, r#"$1"$2"$3"#)
        .replace("<br>", "<br/>")
        .replace("&amp;nbsp;", "&#160;");
    if let Some(start) = fixed.find("<xml") {
        let pos = start + 4;
        let end = pos + fixed[pos..].find('>').ok_or(Error::Document)?;
        let mut attrs = String::new();
        for (k, v) in [
            ("v", "urn:schemas-microsoft-com:vml"),
            ("o", "urn:schemas-microsoft-com:office:office"),
            ("x", "urn:schemas-microsoft-com:office:excel"),
            (
                "r",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            ),
        ] {
            if fixed.contains(&format!("{k}:")) && !fixed[pos..end].contains(&format!("xmlns:{k}="))
            {
                attrs.push_str(&format!(r#" xmlns:{k}="{v}""#));
            }
        }
        fixed.insert_str(pos, &attrs);
    }
    parse(&fixed)?;
    Ok(fixed)
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
}
fn prefix<'a>(xml: &'a str, n: Node<'_, '_>) -> &'a str {
    let tag = xml[n.range()]
        .split([' ', '/', '>', '\n', '\r', '\t'])
        .next()
        .unwrap_or("");
    tag.find(':').map_or("", |i| &tag[1..=i])
}
fn attr(n: Node<'_, '_>, key: &str) -> Option<Range<usize>> {
    n.attributes()
        .find(|a| a.name() == key)
        .map(|a| a.range_value())
}
fn set(xml: &str, n: Node<'_, '_>, key: &str, value: &str) -> Edit {
    if let Some(r) = attr(n, key) {
        return (r, escape(value));
    }
    let pos = n.range().start
        + xml[n.range()]
            .find([' ', '/', '>', '\t', '\r', '\n'])
            .unwrap_or(1);
    (pos..pos, format!(" {key}=\"{}\"", escape(value)))
}
fn local<'a>(n: Node<'a, 'a>) -> &'a str {
    n.tag_name().name()
}
fn unwrap_tag(n: Node<'_, '_>, e: &mut Vec<Edit>) {
    let r = n.range();
    if let (Some(a), Some(z)) = (n.first_child(), n.last_child()) {
        e.push((r.start..a.range().start, String::new()));
        e.push((z.range().end..r.end, String::new()));
    } else {
        e.push((r, String::new()));
    }
}
fn sorted(xml: &str, mut edits: Vec<Edit>) -> Result<String> {
    edits.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut end = 0;
    edits.retain(|(r, _)| {
        if r.start < end && r.end <= end {
            return false;
        }
        end = r.end;
        true
    });
    let out = patch(xml, &edits)?;
    parse(&out)?;
    Ok(out)
}
#[derive(Default)]
pub(super) struct Package {
    nested: BTreeMap<String, (Range<usize>, Package)>,
    parts: Parts,
    changed: BTreeSet<String>,
    pub names: BTreeMap<String, String>,
}
// 每个文本节点只保存逻辑区间到原 XML 的映射，替身继承首个 run。
#[derive(Clone)]
pub(super) struct Span {
    pub(super) path: String,
    pub(super) nodes: Vec<(Range<usize>, Range<usize>)>,
    pub(super) breaks: Vec<usize>,
    cell: Option<Edit>,
    as_number: Option<(Range<usize>, String)>,
    conflicting_refs: bool,
}
// XML 解析后的 UTF-8 位移与原文不同。只将命中字符映射回原始字节，
// 例如同一 w:t 中未命中的 &#38; 必须保留原写法。
fn node_patch(raw: &str, decoded: &str, changes: Vec<Edit>) -> Result<String> {
    if raw.contains("<![CDATA[") {
        return Err(Error::Risk {
            kind: crate::RiskKind::Cdata,
            part: None,
        });
    }
    // 只存编辑端点。超长 w:t 可能只有一处命中，逐字符建树会放大峰值内存。
    let mut offsets = BTreeMap::new();
    for (r, _) in &changes {
        decoded.get(r.clone()).ok_or(Error::Document)?;
        offsets.insert(r.start, 0);
        offsets.insert(r.end, 0);
    }
    let mut pos = 0;
    for (i, c) in decoded.char_indices() {
        if let Some(raw_at) = offsets.get_mut(&i) {
            *raw_at = pos;
        }
        let remaining = raw.get(pos..).ok_or(Error::Document)?;
        pos += if remaining.starts_with('&') {
            remaining.find(';').ok_or(Error::Document)? + 1
        } else if remaining.starts_with("\r\n") && c == '\n' {
            2
        } else if remaining.starts_with('\r') && c == '\n' {
            1
        } else if remaining.starts_with(c) {
            c.len_utf8()
        } else {
            return Err(Error::Document);
        };
    }
    if pos != raw.len() {
        return Err(Error::Document);
    }
    offsets.insert(decoded.len(), pos);
    let mut mapped = vec![];
    for (r, v) in changes {
        let a = *offsets.get(&r.start).ok_or(Error::Document)?;
        let b = *offsets.get(&r.end).ok_or(Error::Document)?;
        mapped.push((a..b, escape(&v)));
    }
    patch(raw, &mapped)
}
fn preserve_space(xml: String) -> Result<String> {
    let doc = parse(&xml)?;
    let mut edits = vec![];
    for n in doc.descendants().filter(|n| {
        local(*n) == "t"
            && n.tag_name()
                .namespace()
                .is_some_and(|ns| ns.contains("wordprocessingml"))
    }) {
        if n.text()
            .is_some_and(|t| t.starts_with(char::is_whitespace) || t.ends_with(char::is_whitespace))
        {
            if let Some(a) = n.attributes().find(|a| {
                a.name() == "space" && a.namespace() == Some("http://www.w3.org/XML/1998/namespace")
            }) {
                if a.value() != "preserve" {
                    edits.push((a.range_value(), "preserve".into()))
                }
            } else {
                edits.push(set(&xml, n, "xml:space", "preserve"));
            }
        }
    }
    if edits.is_empty() {
        Ok(xml)
    } else {
        sorted(&xml, edits)
    }
}
impl Package {
    // 过滤隐藏文本时重算嵌入表在共享块数组中的范围，防止前面少一个块导致后续错位。
    pub(super) fn retain_blocks(
        &mut self,
        blocks: &mut Vec<Block>,
        mut keep: impl FnMut(&Block) -> bool,
    ) {
        if self.nested.is_empty() {
            blocks.retain(keep);
            return;
        }
        let mut positions = Vec::with_capacity(blocks.len() + 1);
        let mut count = 0;
        blocks.retain(|b| {
            positions.push(count);
            let retained = keep(b);
            count += usize::from(retained);
            retained
        });
        positions.push(count);
        for (range, _) in self.nested.values_mut() {
            *range = positions[range.start]..positions[range.end];
        }
    }

    pub fn write(&self, data: &[u8], blocks: &[Block]) -> Result<Vec<u8>> {
        let mut edits: BTreeMap<&str, Vec<Edit>> = BTreeMap::new();
        for b in blocks[..self
            .nested
            .values()
            .map(|(r, _)| r.start)
            .min()
            .unwrap_or(blocks.len())]
            .iter()
            .filter(|b| !b.edits.is_empty())
        {
            let span = b.xml.as_ref().ok_or(Error::Document)?;
            if span.conflicting_refs {
                return Err(Error::Risk {
                    kind: crate::RiskKind::AmountColumn,
                    part: Some(span.path.clone()),
                });
            }
            let list = edits.entry(&span.path).or_default();
            if let Some(change) = &span.cell {
                let numeric = amount::decimal(&b.result()?).is_ok();
                if numeric != b.numeric {
                    list.push(change.clone());
                    if numeric && let Some((range, prefix)) = &span.as_number {
                        list.push((
                            range.clone(),
                            format!("<{prefix}v>{}</{prefix}v>", escape(&b.result()?)),
                        ));
                        continue;
                    }
                }
            }
            for (logical, raw) in &span.nodes {
                let mut changes = vec![];
                for (r, v) in &b.edits {
                    if r.start >= logical.end || r.end <= logical.start {
                        continue;
                    }
                    let a = r.start.saturating_sub(logical.start);
                    let z = r.end.min(logical.end) - logical.start;
                    changes.push((
                        a..z,
                        if r.start >= logical.start {
                            v.clone()
                        } else {
                            String::new()
                        },
                    ));
                }
                if !changes.is_empty() {
                    let xml = utf8(self.parts.get(&span.path).ok_or(Error::Document)?)?;
                    let node = xml.get(raw.clone()).ok_or(Error::Document)?;
                    let replacement =
                        if node.starts_with('<') && &b.text[logical.clone()] == "\u{2011}" {
                            let value = &changes[0].1;
                            if value.is_empty() {
                                String::new()
                            } else {
                                let p = node
                                    .split_once(':')
                                    .map_or("", |(head, _)| &node[1..=head.len()]);
                                format!("<{p}t>{}</{p}t>", escape(value))
                            }
                        } else {
                            node_patch(node, &b.text[logical.clone()], changes)?
                        };
                    list.push((raw.clone(), replacement));
                }
            }
        }
        let mut src = ZipArchive::new(Cursor::new(data)).map_err(invalid)?;
        let mut dst = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..src.len() {
            let f = src.by_index(i).map_err(invalid)?;
            let original = f.name().map_err(invalid)?.into_owned();
            let path = relations::decode(&original)?.to_lowercase();
            let Some(bytes) = self.parts.get(&path) else {
                continue;
            };
            // 重写时继承源部件的 ZIP 创建系统，避免跨平台往返改变目录字节。
            let rewritten = SimpleFileOptions::default().system(f.system());
            if let Some((range, book)) = self.nested.get(&path) {
                let output = book.write(bytes, &blocks[range.clone()])?;
                dst.start_file(original, rewritten).map_err(invalid)?;
                dst.write_all(&output)?;
                continue;
            }
            if !self.changed.contains(&path) && !edits.contains_key(path.as_str()) {
                dst.raw_copy_file(f).map_err(invalid)?;
                continue;
            }
            let mut xml = sorted(
                utf8(bytes)?,
                edits.remove(path.as_str()).unwrap_or_default(),
            )?;
            if path.starts_with("word/") {
                xml = preserve_space(xml)?;
            }
            dst.start_file(original, rewritten).map_err(invalid)?;
            dst.write_all(xml.as_bytes())?;
        }
        Ok(dst.finish().map_err(invalid)?.into_inner())
    }
}
pub(super) fn image(path: &str) -> bool {
    let p = path.to_lowercase();
    p.contains("/media/")
        || [
            ".jpg", ".jpeg", ".bmp", ".png", ".webp", ".svg", ".emf", ".wmf", ".tiff", ".tif",
            ".gif", ".ico", ".wdp", ".jxr", ".hdp",
        ]
        .iter()
        .any(|s| p.ends_with(s))
}
pub(super) fn workbook(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    (p.starts_with("ppt/embeddings/") || p.starts_with("word/embeddings/")) && p.ends_with(".xlsx")
}
fn printer(path: &str) -> bool {
    path.starts_with("xl/printersettings/") && path.ends_with(".bin")
}
fn embedded(path: &str, media: &BTreeSet<String>) -> bool {
    path.contains("/embeddings/")
        || path.ends_with(".ole")
        || path.ends_with(".bin") && !printer(path) && !media.contains(path)
}
fn external(n: Node<'_, '_>) -> bool {
    let target = n.attribute("Target").unwrap_or("");
    n.attribute("TargetMode")
        .is_some_and(|s| s.eq_ignore_ascii_case("external"))
        || target.contains(':')
        || target.starts_with("//")
        || target.starts_with("\\\\")
}
fn document_risks(path: &str, doc: &Document<'_>, risks: &mut Risks, links: &Links) -> Result<()> {
    for n in doc.descendants().filter(Node::is_element) {
        let tag = local(n);
        let ty = n.attribute("Type").unwrap_or("").to_lowercase();
        if n.attribute("ContentType")
            .is_some_and(|t| t.to_lowercase().contains("macroenabled"))
            || ty.contains("vbaproject")
        {
            return Err(Error::Legacy);
        }
        if path.starts_with("ppt/charts/")
            && matches!(tag, "numCache" | "strCache" | "multiLvlStrCache")
        {
            risks.chart_caches += 1;
        }
        if links.is_book(path, n) {
            continue;
        }
        match tag {
            "ins" | "del" | "moveTo" | "moveFrom" => risks.revisions += 1,
            "comment" | "cm" => risks.comments += 1,
            "vanish"
            | "webHidden"
            | "numCache"
            | "strCache"
            | "pivotCacheDefinition"
            | "pivotCacheRecords" => risks.hidden.push(path.into()),
            "oleObj" | "oleObject" | "OLEObject" | "object" | "altChunk" => {
                risks.embedded.push(path.into())
            }
            "f" if n.parent().is_some_and(|p| local(p) == "c") => risks.formulas += 1,
            "Relationship" if ty.ends_with("/oleobject") || ty.ends_with("/package") => {
                risks.embedded.push(path.into())
            }
            "Relationship" if external(n) || ty.contains("externallink") => {
                risks.hidden.push(path.into())
            }
            _ => {}
        }
    }
    Ok(())
}
// 数组公式和模拟运算表仅左上角携带 f，整个 ref 区间的 v 都是缓存。
fn coordinate(s: &str) -> Result<(u32, u32)> {
    let s = s.trim_start_matches('$');
    let split = s
        .find(|c: char| !c.is_ascii_uppercase())
        .ok_or(Error::Document)?;
    if !(1..=3).contains(&split) {
        return Err(Error::Document);
    }
    let col = s[..split]
        .bytes()
        .fold(0u32, |a, v| a * 26 + u32::from(v - b'A') + 1);
    let row = s[split..]
        .trim_start_matches('$')
        .parse::<u32>()
        .map_err(invalid)?;
    if col > 16384 || !(1..=1048576).contains(&row) {
        return Err(Error::Document);
    }
    Ok((col, row))
}
#[derive(Default)]
struct Arrays {
    ranges: Vec<(Coord, Coord)>,
    implicit: BTreeMap<usize, Coord>,
}
type Coord = (u32, u32);
impl Arrays {
    fn collect(doc: &Document<'_>) -> Result<Self> {
        let mut ranges = vec![];
        for n in doc.descendants().filter(|n| {
            n.is_element()
                && local(*n) == "f"
                && matches!(n.attribute("t"), Some("array" | "dataTable"))
        }) {
            // 省略 ref 的单格数组只清除公式自身缓存，不能猜测相邻常量也是缓存。
            let Some(reference) = n.attribute("ref").filter(|r| !r.is_empty()) else {
                continue;
            };
            let (a, b) = reference.split_once(':').unwrap_or((reference, reference));
            let (left, right) = (coordinate(a)?, coordinate(b)?);
            if left.0 > right.0 || left.1 > right.1 {
                return Err(Error::Document);
            }
            ranges.push((left, right));
        }
        let mut implicit = BTreeMap::new();
        if local(doc.root_element()) != "worksheet" {
            return Ok(Self { ranges, implicit });
        }
        let (mut x, mut y) = (0u32, 0u32);
        for n in doc.descendants().filter(Node::is_element) {
            match local(n) {
                "row" => {
                    x = 0;
                    y = match n.attribute("r") {
                        Some(r) => r.parse().map_err(invalid)?,
                        None => y.checked_add(1).ok_or(Error::Document)?,
                    };
                }
                "c" if n
                    .parent()
                    .is_some_and(|p| matches!(local(p), "row" | "sheetData")) =>
                {
                    if let Some(addr) = n.attribute("r") {
                        (x, y) = coordinate(addr)?;
                    } else {
                        x += 1;
                        y = y.max(1);
                        if x > 16384 || y > 1048576 {
                            return Err(Error::Document);
                        }
                        implicit.insert(n.range().start, (x, y));
                    }
                }
                _ => {}
            }
        }
        Ok(Self { ranges, implicit })
    }
    fn location(&self, n: Node<'_, '_>) -> Result<Coord> {
        if let Some(addr) = n.attribute("r") {
            coordinate(addr)
        } else {
            self.implicit
                .get(&n.range().start)
                .copied()
                .ok_or(Error::Document)
        }
    }
    fn formula(&self, n: Node<'_, '_>) -> Result<bool> {
        if n.children().any(|k| k.is_element() && local(k) == "f") {
            return Ok(true);
        }
        if self.ranges.is_empty() {
            return Ok(false);
        }
        let (x, y) = self.location(n)?;
        Ok(self
            .ranges
            .iter()
            .any(|((a, b), (c, d))| (*a..=*c).contains(&x) && (*b..=*d).contains(&y)))
    }
}

fn private_part(path: &str) -> bool {
    let name = path.trim_start_matches('/').to_ascii_lowercase();
    name.starts_with("customxml/") || presentation::thumbnail(path)
}
fn external_field(s: &str) -> bool {
    let code = normalized(s).to_ascii_uppercase();
    code.starts_with("INCLUDEPICTURE") || code.starts_with("INCLUDETEXT")
}
/// 成对去除外部域的标记及跨 run 指令，保留 separate 后的静态域结果。
fn strip_fields(doc: &Document<'_>, edits: &mut Vec<Edit>) {
    #[derive(Default)]
    struct Field {
        code: String,
        ranges: Vec<Range<usize>>,
    }
    let mut stack = Vec::<Field>::new();
    for n in doc.descendants().filter(Node::is_element) {
        let value = |name: &str| {
            n.attributes()
                .find(|a| a.name() == name)
                .map(|a| a.value())
                .unwrap_or("")
        };
        match local(n) {
            "fldSimple" if external_field(value("instr")) => unwrap_tag(n, edits),
            "fldChar" => {
                let ty = value("fldCharType");
                if ty == "begin" {
                    stack.push(Field::default())
                }
                if let Some(field) = stack.last_mut() {
                    field.ranges.push(n.range());
                }
                if ty == "end"
                    && let Some(f) = stack.pop()
                    && external_field(&f.code)
                {
                    edits.extend(f.ranges.into_iter().map(|r| (r, String::new())));
                }
            }
            "instrText" | "delInstrText" => {
                let s = n.text().unwrap_or("");
                if let Some(f) = stack.last_mut() {
                    f.code.push_str(s);
                    f.ranges.push(n.range())
                } else if external_field(s) {
                    edits.push((n.range(), String::new()));
                }
            }
            _ => {}
        }
    }
}
fn sanitize(
    path: &str,
    xml: &str,
    policy: &Policy,
    stage: Stage,
    names: &BTreeMap<String, String>,
    presentation: Option<&Links>,
) -> Result<String> {
    let doc = parse(xml)?;
    let mut edits = vec![];
    let outbound = stage == Stage::Mask;
    if outbound && path.starts_with("word/") {
        strip_fields(&doc, &mut edits);
    }
    let strip = presentation.is_none() && outbound && policy.revisions == Some(Revisions::Strip);

    let ole = outbound && policy.strip_ole;
    let arrays = Arrays::collect(&doc)?;
    let mut calc = false;
    if outbound && presentation.is_some() && path.to_ascii_lowercase().starts_with("docprops/") {
        return presentation::properties(xml, &doc);
    }
    let props = matches!(local(doc.root_element()), "coreProperties" | "Properties")
        || path.starts_with("docprops/");
    for n in doc.descendants().filter(Node::is_element) {
        let tag = local(n);
        let remove = |edits: &mut Vec<Edit>| edits.push((n.range(), String::new()));
        if tag == "c" && arrays.formula(n)? {
            for v in n.children().filter(|k| k.is_element() && local(*k) == "v") {
                edits.push((v.range(), String::new()));
            }
        }
        if tag == "f" && n.children().any(|c| c.is_element()) {
            return Err(Error::Risk {
                kind: crate::RiskKind::Formula,
                part: Some(path.to_owned()),
            });
        }
        if tag == "calcPr" && path == "xl/workbook.xml" {
            calc = true;
            edits.push(set(xml, n, "fullCalcOnLoad", "1"));
        }
        if !names.is_empty() {
            if matches!(
                tag,
                "f" | "formula" | "definedName" | "formula1" | "formula2"
            ) && names.keys().any(|s| {
                n.text()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&s.to_lowercase())
            }) {
                return Err(Error::Risk {
                    kind: crate::RiskKind::SheetFormula,
                    part: Some(path.to_owned()),
                });
            }
            for a in n.attributes() {
                if ((tag == "sheet" && a.name() == "name") || a.name() == "sheet")
                    && let Some(name) = names.get(a.value())
                {
                    edits.push((a.range_value(), escape(name)));
                }
            }
        }
        // 两套客户端另存时会重新写入含代号的缓存。还原也要从已还原的单元格重建。
        if outbound || path.starts_with("xl/") || path.starts_with("word/charts/") {
            if matches!(tag, "numCache" | "strCache" | "multiLvlStrCache") {
                remove(&mut edits)
            }
            if tag == "pivotCacheDefinition" && n == doc.root_element() {
                // 仅允许本簿工作表重建缓存，不得触发外部数据刷新。
                let source = n
                    .children()
                    .find(|c| c.is_element() && local(*c) == "cacheSource")
                    .ok_or(Error::Document)?;
                if source.attribute("type") != Some("worksheet")
                    || !source.children().any(|c| {
                        c.is_element() && local(c) == "worksheetSource" && attr(c, "id").is_none()
                    })
                {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::PivotSource,
                        part: Some(path.to_owned()),
                    });
                }
                edits.push(set(xml, n, "refreshOnLoad", "1"));
            }
            if matches!(tag, "sharedItems" | "groupItems") {
                // 透视行通过序号引用字典。多个空值会让 Excel 判定字典损坏并删除透视表。
                let mut index = 0;
                for item in n.children().filter(Node::is_element) {
                    if matches!(local(item), "s" | "n" | "d" | "b" | "e" | "m") {
                        index += 1;
                        edits.push((
                            item.range(),
                            format!(r#"<{}s v="条目{index}"/>"#, prefix(xml, item)),
                        ));
                    }
                }
                for a in n.attributes() {
                    let key = a.name();
                    if matches!(key, "minValue" | "maxValue" | "minDate" | "maxDate")
                        || (index > 0 && (key.starts_with("contains") || key == "longText"))
                    {
                        edits.push((a.range(), String::new()));
                    }
                }
            }
            if matches!(tag, "s" | "n" | "d" | "b" | "e" | "m")
                && n.ancestors()
                    .any(|p| p.is_element() && local(p) == "pivotCacheRecords")
            {
                edits.push((n.range(), format!("<{}m/>", prefix(xml, n))));
            }
        }
        if !outbound {
            continue;
        }
        if matches!(tag, "attachedTemplate" | "dataBinding")
            || (matches!(tag, "alias" | "tag") && n.ancestors().any(|a| local(a) == "sdtPr"))
        {
            remove(&mut edits);
            continue;
        }
        if tag == "bookmarkStart"
            && let Some(r) = attr(n, "name")
        {
            let name = &xml[r.clone()];
            if !crate::ner::recognize(name).is_empty() {
                let id = n
                    .attributes()
                    .find(|a| a.name() == "id")
                    .map_or(n.range().start as u64, |a| {
                        a.value().parse().unwrap_or(n.range().start as u64)
                    });
                edits.push((r, format!("VD_Bookmark_{id}")));
            }
        }
        for a in n
            .attributes()
            .filter(|a| matches!(a.name(), "descr" | "title"))
        {
            edits.push((a.range(), String::new()));
        }
        if let Some(links) = presentation {
            links.clean(path, n, ole, &mut edits)?;
        }
        if props && n.parent() == Some(doc.root_element()) {
            remove(&mut edits);
            continue;
        }
        if tag == "Relationship" {
            let ty = n.attribute("Type").unwrap_or("").to_lowercase();
            if [
                "/customxml",
                "/customxmlprops",
                "/attachedtemplate",
                "/thumbnail",
            ]
            .iter()
            .any(|s| ty.ends_with(s))
            {
                remove(&mut edits);
                continue;
            }
            if external(n) || ty.contains("externallink") {
                if !ty.ends_with("/hyperlink") {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::ExternalLink,
                        part: Some(path.to_owned()),
                    });
                }
                remove(&mut edits);
            }
        }
        if tag == "fileSharing" || tag == "person" && path.contains("persons/") {
            for a in n.attributes().filter(|a| a.name() == "userName") {
                edits.push((a.range_value(), "匿名".into()))
            }
        }
        if tag == "hyperlinks"
            && n.children()
                .filter(Node::is_element)
                .all(|k| attr(k, "id").is_some())
        {
            remove(&mut edits)
        }
        if presentation.is_none()
            && matches!(tag, "hlinkClick" | "hlinkHover")
            && attr(n, "id").is_some()
        {
            remove(&mut edits)
        }
        if tag == "hyperlink" && attr(n, "id").is_some() {
            unwrap_tag(n, &mut edits);
        }
        if ole
            && matches!(
                tag,
                "oleObjects" | "oleObject" | "OLEObject" | "object" | "altChunk"
            )
        {
            remove(&mut edits)
        }
        if strip {
            match tag {
                "del" | "moveFrom" | "delText" | "delInstrText" | "comment"
                | "commentRangeStart" | "commentRangeEnd" | "commentReference"
                | "trackRevisions" | "moveFromRangeStart" | "moveFromRangeEnd"
                | "moveToRangeStart" | "moveToRangeEnd" => remove(&mut edits),
                "ins" | "moveTo" => unwrap_tag(n, &mut edits),
                _ if tag.ends_with("PrChange") => remove(&mut edits),
                _ => {}
            }
        }
        for a in n.attributes() {
            if matches!(
                a.name(),
                "author"
                    | "initials"
                    | "userId"
                    | "displayName"
                    | "email"
                    | "lastModifiedBy"
                    | "refreshedBy"
            ) {
                edits.push((a.range_value(), "匿名".into()));
            }
        }
        if matches!(
            tag,
            "author" | "lastModifiedBy" | "creator" | "Author" | "LastAuthor"
        ) {
            for t in n.children().filter(Node::is_text) {
                edits.push((t.range(), "匿名".into()));
            }
        }
        if matches!(
            tag,
            "externalReference"
                | "externalLink"
                | "ddeLink"
                | "oleLink"
                | "connection"
                | "queryTable"
        ) {
            return Err(Error::Risk {
                kind: crate::RiskKind::ExternalData,
                part: Some(path.to_owned()),
            });
        }
    }
    if path == "xl/workbook.xml" && !calc {
        let root = doc.root_element();
        let pos = root
            .children()
            .find(|n| {
                n.is_element()
                    && matches!(
                        local(*n),
                        "oleSize"
                            | "customWorkbookViews"
                            | "pivotCaches"
                            | "smartTagPr"
                            | "smartTagTypes"
                            | "webPublishing"
                            | "fileRecoveryPr"
                            | "webPublishObjects"
                            | "extLst"
                    )
            })
            .map(|n| n.range().start)
            .or_else(|| {
                xml[root.range()]
                    .rfind("</")
                    .map(|i| i + root.range().start)
            })
            .ok_or(Error::Document)?;
        edits.push((
            pos..pos,
            format!("<{}calcPr fullCalcOnLoad=\"1\"/>", prefix(xml, root)),
        ));
    }
    sorted(xml, edits)
}

fn text_block(path: &str, location: String, nodes: Vec<Node<'_, '_>>) -> Block {
    let mut text = String::new();
    let mut spans = vec![];
    let mut breaks = vec![];
    for node in nodes {
        if matches!(local(node), "ptab" | "br" | "tab" | "cr") {
            breaks.push(text.len());
            continue;
        }
        if local(node) == "noBreakHyphen" {
            let start = text.len();
            text.push('\u{2011}');
            spans.push((start..text.len(), node.range()));
            continue;
        }
        for t in node.children().filter(Node::is_text) {
            let start = text.len();
            text.push_str(t.text().unwrap_or(""));
            spans.push((start..text.len(), t.range()));
        }
    }
    Block {
        location,
        text,
        xml: Some(Span {
            path: path.into(),
            nodes: spans,
            breaks,
            cell: None,
            as_number: None,
            conflicting_refs: false,
        }),
        ..Default::default()
    }
}
// Word 按行列传递表头，保留每个段落、修订和 run 的原始字节映射。
mod word;
fn header_footer(path: &str, doc: &Document<'_>, blocks: &mut Vec<Block>) {
    for n in doc.descendants().filter(|n| {
        n.is_element()
            && matches!(
                local(*n),
                "oddHeader"
                    | "oddFooter"
                    | "evenHeader"
                    | "evenFooter"
                    | "firstHeader"
                    | "firstFooter"
            )
    }) {
        blocks.push(text_block(path, format!("{path} {}", local(n)), vec![n]));
    }
}
fn groups(
    path: &str,
    xml: &str,
    blocks: &mut Vec<Block>,
    choices: Option<&Columns>,
    tables: &mut Vec<Sheet>,
) -> Result<()> {
    let doc = parse(xml)?;
    let columns = word::columns(path, &doc, choices, tables)?;
    header_footer(path, &doc, blocks);
    let mut last_paragraph = None;
    for (i, p) in doc
        .descendants()
        .filter(|n| n.is_element() && matches!(local(*n), "p" | "si" | "text"))
        .enumerate()
    {
        if p.ancestors()
            .any(|n| n.is_element() && matches!(local(n), "is" | "f"))
        {
            continue;
        }
        if path.starts_with("ppt/comments/")
            && local(p) == "text"
            && p.children().any(|n| n.is_text())
        {
            blocks.push(text_block(
                path,
                format!("{path} 第{}段-批注", i + 1),
                vec![p],
            ));
        }
        let mut nodes = vec![];
        let cell = p
            .ancestors()
            .find(|n| n.is_element() && local(*n) == "tc")
            .and_then(|n| columns.get(&n.range().start));
        let table = if path.starts_with("ppt/")
            && p.ancestors().any(|n| n.is_element() && local(n) == "tc")
        {
            "表格"
        } else {
            ""
        };
        let adjacent = local(p) == "p"
            && p.prev_sibling_element()
                .is_some_and(|prev| Some(prev) == last_paragraph);
        let first_block = blocks.len();
        let mut index = 0;
        let mut flush = |nodes: &mut Vec<Node<'_, '_>>| {
            if !nodes.is_empty() {
                index += 1;
                let mut block = text_block(
                    path,
                    format!("{path} {table}第{}段-{index}", i + 1),
                    std::mem::take(nodes),
                );
                if let Some(c) = cell {
                    block.in_table = true;
                    block.security = c.security;
                    if path.starts_with("word/")
                        && (numeric::plain(&block.text)
                            || numeric::indicator_kind(&block.text).is_some()
                            || numeric::money_cell(&block.text))
                    {
                        block.field = c.field;
                        block.column = c.amount.clone();
                        block.unselected_column = c.excluded;
                    }
                }
                // WPS 能在全称与紧随的括号定义之间写入段落边界。只接续同级相邻的定义。
                if adjacent
                    && index == 1
                    && path.starts_with("word/")
                    && ["(以下简称", "(以下称", "(下文简称", "(下称", "(简称"]
                        .iter()
                        .any(|s| normalized(&block.text).starts_with(s))
                    && let Some(prev) = blocks.last_mut()
                    && (prev.text.trim_end().ends_with("公司")
                        || crate::ner::LITERAL
                            .find_iter(prev.text.trim_end())
                            .last()
                            .is_some_and(|m| {
                                m.end() == prev.text.trim_end().len()
                                    && m.as_str().starts_with("[公司")
                            }))
                    && let (Some(old), Some(new)) = (&mut prev.xml, &mut block.xml)
                    && old.path == path
                {
                    let offset = prev.text.len();
                    prev.text.push_str(&block.text);
                    old.breaks.extend(new.breaks.iter().map(|i| offset + i));
                    old.nodes.extend(
                        new.nodes
                            .drain(..)
                            .map(|(r, b)| (r.start + offset..r.end + offset, b)),
                    );
                } else {
                    blocks.push(block);
                }
            }
        };
        let slide = presentation::content(path);
        let shared = path == "xl/sharedstrings.xml";
        let mut revision = None;
        for n in p.descendants().filter(Node::is_element) {
            let tag = local(n);
            if !matches!(
                tag,
                "t" | "delText"
                    | "noBreakHyphen"
                    | "ptab"
                    | "tab"
                    | "br"
                    | "cr"
                    | "instrText"
                    | "delInstrText"
            ) {
                continue;
            }
            if (slide || shared) && matches!(tag, "t" | "delText") && !rich_text(p, n, slide) {
                continue;
            }
            if n.ancestors().any(|a| local(a) == "rPh") {
                continue;
            }
            if n.ancestors()
                .skip(1)
                .find(|a| a.is_element() && matches!(local(*a), "p" | "si" | "text"))
                != Some(p)
            {
                continue;
            }
            if matches!(tag, "ptab" | "tab" | "br" | "cr") {
                // 不改变已有文本坐标，保留公共机构判断所需的结构断点。
                if !nodes.is_empty() && (path.starts_with("word/") || slide) {
                    nodes.push(n)
                }
                continue;
            }
            let rev = n.ancestors().find(|a| {
                a.is_element() && matches!(local(*a), "ins" | "del" | "moveFrom" | "moveTo")
            });
            if rev != revision || !matches!(tag, "t" | "delText" | "noBreakHyphen") {
                flush(&mut nodes);
                revision = rev;
            }
            if matches!(tag, "t" | "delText" | "noBreakHyphen") {
                nodes.push(n)
            }
        }
        flush(&mut nodes);
        last_paragraph = (blocks.len() > first_block).then_some(p);
    }
    Ok(())
}
// 扩展元素可能也叫 t，但不能用隐藏文本给可见简称补出公共机构后缀。
fn rich_text(container: Node<'_, '_>, text: Node<'_, '_>, slide: bool) -> bool {
    let ns = container.tag_name().namespace();
    if !text.is_element() || local(text) != "t" || text.tag_name().namespace() != ns {
        return false;
    }
    text.parent_element().is_some_and(|r| {
        (!slide && r == container)
            || (r.parent_element() == Some(container)
                && r.tag_name().namespace() == ns
                && (local(r) == "r" || (slide && local(r) == "fld")))
    })
}

fn spreadsheet_text<'a>(container: Node<'a, 'a>) -> Vec<Node<'a, 'a>> {
    container
        .descendants()
        .filter(|&n| rich_text(container, n, false))
        .collect()
}
fn strings<'a>(node: Node<'a, 'a>) -> Vec<Node<'a, 'a>> {
    node.descendants()
        .filter(|n| n.is_element() && local(*n) == "t" && !n.ancestors().any(|a| local(a) == "rPh"))
        .collect()
}
pub(super) fn suggested(label: &str) -> bool {
    word::FINANCE.is_match(label) || label.contains('元') || label.contains("资本")
}
pub(super) fn unit(label: &str) -> Unit {
    [
        ("万亿", Unit::Trillion),
        ("千万", Unit::TenMillion),
        ("百万", Unit::Million),
        ("十万", Unit::HundredThousand),
        ("亿", Unit::HundredMillion),
        ("万", Unit::TenThousand),
        ("千", Unit::Thousand),
    ]
    .into_iter()
    .find(|(s, _)| label.contains(s))
    .map_or(Unit::One, |(_, u)| u)
}
mod number_context;
pub(super) use number_context::non_monetary_nodes;
impl Span {
    // 只认普通工作表常量的单一原节点。公式、缓存和其他部件不能借用这个偏移。
    pub(super) fn worksheet_node(&self) -> Option<usize> {
        if self.path.starts_with("xl/worksheets/")
            && let [(_, node)] = self.nodes.as_slice()
        {
            Some(node.start)
        } else {
            None
        }
    }
    pub(super) fn non_monetary(&self, offsets: &BTreeMap<String, BTreeSet<usize>>) -> bool {
        matches!(&self.nodes[..],[(_,r)] if offsets.get(&self.path).is_some_and(|set|set.contains(&r.start)))
    }
}

fn sheets(parts: &Parts) -> Result<BTreeMap<String, Sheet>> {
    let get = |name: &str| parse(utf8(parts.get(name).ok_or(Error::Document)?)?);
    let wb = get("xl/workbook.xml")?;
    let rel = get("xl/_rels/workbook.xml.rels")?;
    let mut sheets = BTreeMap::new();
    for n in wb
        .descendants()
        .filter(|n| n.is_element() && local(*n) == "sheet")
    {
        let name = n.attribute("name").ok_or(Error::Document)?.to_string();
        let id = n
            .attributes()
            .find(|a| a.name() == "id")
            .ok_or(Error::Document)?
            .value();
        let target = rel
            .descendants()
            .find(|k| k.attribute("Id") == Some(id))
            .and_then(|k| k.attribute("Target"))
            .ok_or(Error::Document)?;
        let path = resolve("xl", target)?;
        if !parts.contains_key(&path)
            || sheets
                .insert(
                    path,
                    Sheet {
                        name,
                        hidden: matches!(n.attribute("state"), Some("hidden" | "veryHidden")),
                        ..Default::default()
                    },
                )
                .is_some()
        {
            return Err(Error::Document);
        }
    }
    if sheets.is_empty() {
        return Err(Error::Document);
    }
    Ok(sheets)
}
#[derive(Default)]
struct SharedStrings {
    values: Vec<String>,
    offsets: Vec<usize>,
    numeric_refs: BTreeMap<usize, Vec<usize>>,
    // 引用单元格给出列语境，改写仍只发生在 sharedStrings.xml 的原节点。
    securities: BTreeMap<String, security::Column>,
}
impl SharedStrings {
    // 统计按引用单元格，改写按共享串原节点。引用之间策略冲突时绝不能连带改掉未选列。
    fn bind(&self, blocks: &mut Vec<Block>, stage: Stage) -> Result<()> {
        if self.numeric_refs.is_empty() {
            return Ok(());
        }
        let mut skip = BTreeSet::new();
        let mut physical = BTreeMap::new();
        for (idx, b) in blocks.iter().enumerate() {
            if let Some(span) = &b.xml
                && span.path == "xl/sharedstrings.xml"
                && let Some((_, node)) = span.nodes.first()
            {
                let index = self.offsets.partition_point(|&start| start <= node.start);
                if index > 0 {
                    physical.insert(index - 1, idx);
                }
            }
        }
        for (index, refs) in &self.numeric_refs {
            let pos = *physical.get(index).ok_or(Error::Document)?;
            if stage == Stage::Inspect {
                // 行次等非金额判断依赖共享串的原节点位置，不能丢掉物理区间。
                for &i in refs {
                    blocks[i].xml = blocks[pos].xml.clone();
                }
                skip.insert(pos);
                continue;
            }
            let target = refs
                .iter()
                .map(|&i| &blocks[i])
                .find(|b| b.column.is_some() || b.field.is_some_and(|f| f.selected))
                .unwrap_or(&blocks[refs[0]]);
            let field = target.field;
            let column = target.column.clone();
            let conflict = refs
                .iter()
                .any(|&i| blocks[i].field != field || blocks[i].column != column);
            let b = &mut blocks[pos];
            b.column = column;
            b.field = field;
            b.unselected_column = true;
            b.in_table = true;
            b.xml.as_mut().ok_or(Error::Document)?.conflicting_refs = conflict;
            skip.extend(refs);
        }
        let mut i = 0;
        blocks.retain(|_| {
            let keep = !skip.contains(&i);
            i += 1;
            keep
        });
        Ok(())
    }
}

fn non_amount(label: &str) -> bool {
    matches!(label, "统计数" | "辆")
        || label.ends_with("(辆)")
        || [
            "行次",
            "序号",
            "编号",
            "代码",
            "比例",
            "%",
            "％",
            "人数",
            "数量",
            "税率",
            "利率",
            "单号",
            "账号",
            "日期",
            "车辆数",
            "台数",
            "户数",
            "项数",
            "件数",
            "面积",
            "人员数",
        ]
        .iter()
        .any(|word| label.contains(word))
}

fn fiscal_heading(label: &str) -> bool {
    [
        "支出",
        "决算",
        "预算",
        "余额",
        "发生额",
        "拨款",
        "结转",
        "结余",
        "合计",
        "总计",
    ]
    .iter()
    .any(|word| label.contains(word))
}

// Excel 合并表头可能先出现表号、年度或编报单位，实际列名在下一行。
fn worksheet_heading(label: &str) -> bool {
    !label.contains("单位")
        && !label.ends_with("年度")
        && !label.ends_with('表')
        && !label.ends_with("表号")
        && label.chars().count() <= 32
        && (non_amount(label)
            || suggested(label)
            || fiscal_heading(label)
            || numeric::heading(label).is_some())
}

fn worksheet(
    path: &str,
    xml: &str,
    sheet: &mut Sheet,
    shared: &mut SharedStrings,
    selected: &Columns,
    (stage, record): (Stage, Option<&Record>),
    blocks: &mut Vec<Block>,
) -> Result<()> {
    let doc = parse(xml)?;
    header_footer(path, &doc, blocks);
    let arrays = Arrays::collect(&doc)?;
    let mut header = String::new();
    let mut money_unit = false;
    let mut fields = numeric::TableFields::default();
    // 仍以列的首个文字为表头。只记录同一工作表内相关表头的行坐标。
    let mut code_rows = BTreeSet::new();
    let mut short_headers = BTreeMap::new();
    for cell in doc
        .descendants()
        .filter(|n| n.is_element() && local(*n) == "c")
    {
        let (x, row) = arrays.location(cell)?;
        let col = table::key(x as usize);
        let col = col.as_str();
        let addr = format!("{col}{row}");
        if arrays.formula(cell)? {
            continue;
        }
        let ty = cell.attribute("t").unwrap_or("n");
        let v = cell.children().find(|n| n.is_element() && local(*n) == "v");
        let loc = format!("{}!{addr}", sheet.name);
        let column = sheet.columns.entry(col.into()).or_default();
        let value = v.and_then(|n| n.text()).unwrap_or("");
        let paired = short_headers
            .get(col)
            .is_some_and(|r| code_rows.contains(r));
        let security = security::table_column(&column.label, paired);
        let amount_unit = |label: &str, header: &str| {
            if label.contains(['元', '万', '千', '亿']) {
                unit(label)
            } else {
                unit(header)
            }
        };
        let mut set_header = |column: &mut Column, label: &str, money_unit: &mut bool| {
            if column.label.is_empty() {
                if label.trim() == "简称" {
                    short_headers.insert(col.to_owned(), row);
                }
                if security::code_header(label) {
                    code_rows.insert(row);
                }
                column.label = label.to_owned();
            }
            if row <= 12 && column.count == 0 {
                let term = normalized(label);
                if term.contains("单位") && term.contains('元') {
                    *money_unit = true;
                }
                if worksheet_heading(&term)
                    && !non_amount(&column.label)
                    && (!worksheet_heading(&column.label) || non_amount(&term))
                {
                    column.label = term;
                }
            }
        };
        let mut b = match ty {
            "s" if value.trim().is_empty() => continue,
            "s" => {
                let index = value.parse::<usize>().map_err(invalid)?;
                let s = shared.values.get(index).ok_or(Error::Document)?;
                if let Some(col) = security {
                    shared.securities.insert(s.clone(), col);
                }
                if s.contains("单位") {
                    header = s.clone()
                }
                if record.is_some_and(|r| r.numeric.contains(&loc))
                    && (restore::collision(s) || amount::decimal(s).is_ok())
                {
                    let mut b = text_block(path, loc, vec![]);
                    b.text = s.clone();
                    b.column = Some((amount_unit(&column.label, &header), column.label.clone()));
                    let span = b.xml.as_mut().ok_or(Error::Document)?;
                    span.cell = Some(set(xml, cell, "t", "n"));
                    span.as_number =
                        Some((v.ok_or(Error::Document)?.range(), prefix(xml, cell).into()));
                    blocks.push(b);
                    continue;
                }
                if !(numeric::plain(s)
                    || numeric::indicator_kind(s).is_some()
                    || numeric::money_cell(s))
                {
                    set_header(column, s, &mut money_unit);
                    continue;
                }
                shared
                    .numeric_refs
                    .entry(index)
                    .or_default()
                    .push(blocks.len());
                Block {
                    text: s.clone(),
                    location: loc,
                    ..Default::default()
                }
            }
            "inlineStr" => {
                let runs = cell
                    .children()
                    .find(|n| {
                        n.is_element()
                            && local(*n) == "is"
                            && n.tag_name().namespace() == cell.tag_name().namespace()
                    })
                    .map(spreadsheet_text)
                    .unwrap_or_default();
                text_block(path, loc, runs)
            }
            "str" | "n" if !value.is_empty() => text_block(path, loc, v.into_iter().collect()),
            "b" | "e" | "d" | "n" | "str" => continue,
            _ => return Err(Error::Document),
        };
        b.security = security;
        b.in_table = true;
        b.numeric = ty == "n";
        if b.numeric {
            b.xml.as_mut().ok_or(Error::Document)?.cell = Some(set(xml, cell, "t", "str"));
        }
        let label = &column.label;
        let anchor = amount::anchor_label(label);
        let monetary = anchor
            || (!non_amount(label) && (suggested(label) || (money_unit && fiscal_heading(label))));
        if let Some(kind) = numeric::table_indicator(label, &b.text) {
            if b.numeric && stage != Stage::Inspect {
                amount::decimal(value)?;
            }
            fields.add(col, kind, blocks.len());
        } else if b.numeric
            || numeric::money_cell(&b.text)
            || (numeric::plain(&b.text) && monetary)
            || (numeric::indicator_kind(&b.text).is_some() && anchor)
        {
            column.count += 1;
            column.anchor_count += usize::from(anchor);
            column.suggested |= monetary || numeric::money_cell(&b.text);
            let chosen = selected.get(&sheet.name).is_some_and(|s| s.contains(col));
            b.unselected_column = true;
            if chosen
                || anchor
                || record.is_some_and(|r| r.numeric.contains(&b.location))
                || (stage == Stage::Inspect && column.suggested)
            {
                if b.numeric && stage != Stage::Inspect {
                    amount::decimal(value)?;
                }
                b.column = Some((amount_unit(label, &header), label.clone()));
            } else if stage == Stage::Inspect {
                fields.defer_amount(col, blocks.len(), amount_unit(label, &header));
            }
        } else if ty != "s" {
            if b.text.contains("单位") {
                header = b.text.clone()
            }
            set_header(column, &b.text, &mut money_unit);
        }
        if !b.numeric && record.is_some_and(|r| r.numeric.contains(&b.location)) {
            b.column = Some((amount_unit(&column.label, &header), column.label.clone()));
            let span = b.xml.as_mut().ok_or(Error::Document)?;
            span.cell = Some(set(xml, cell, "t", "n"));
            if ty == "inlineStr" {
                let is = cell
                    .children()
                    .find(|n| n.is_element() && local(*n) == "is")
                    .ok_or(Error::Document)?;
                span.as_number = Some((is.range(), prefix(xml, cell).into()));
            }
        }
        blocks.push(b);
    }
    fields.bind(sheet, selected, blocks);
    Ok(())
}
fn main_part(format: Format) -> Result<&'static str> {
    match format {
        Format::Pptx => Ok("ppt/presentation.xml"),
        Format::Xlsx => Ok("xl/workbook.xml"),
        Format::Docx => Ok("word/document.xml"),
        _ => Err(Error::Document),
    }
}

pub(super) fn read(
    input: Input<'_>,
    stage: Stage,
    record: Option<&Record>,
    plan: &mut Plan,
) -> Result<()> {
    let (mut parts, physical) = unpack(input.data)?;
    for (name, bytes) in parts.iter_mut().filter(|(p, _)| p.ends_with(".vml")) {
        let xml = utf8(bytes)?;
        if parse(xml).is_err() {
            *bytes = repair_vml(xml)?.into_bytes();
            plan.office.changed.insert(name.clone());
        }
    }
    let excel = input.format == Format::Xlsx;
    let ppt = input.format == Format::Pptx;
    let main = main_part(input.format)?;
    if !parts.contains_key(main)
        || !parts.contains_key("[content_types].xml")
        || !parts.contains_key("_rels/.rels")
    {
        return Err(Error::Document);
    }
    if parts
        .keys()
        .any(|s| s.to_lowercase().contains("_xmlsignatures/"))
    {
        return Err(Error::Risk {
            kind: crate::RiskKind::Signature,
            part: None,
        });
    }
    let mut tabs = if excel {
        sheets(&parts)?
    } else {
        BTreeMap::new()
    };
    let book_links = Links::read(&parts)?;
    let media = book_links.images();
    let host = matches!(input.format, Format::Pptx | Format::Docx);
    let r = &mut plan.risks;
    for (path, data) in &parts {
        if ppt && path.starts_with("ppt/notesslides/notesslide") && path.ends_with(".xml") {
            r.notes_slides += 1;
        }
        if path.contains("vbaproject") {
            return Err(Error::Legacy);
        }
        if (image(path) || media.contains(path.as_str())) && !presentation::thumbnail(path) {
            r.images.push(path.clone())
        }
        if embedded(path, media) {
            r.embedded.push(path.clone())
        }
        if path.starts_with("docprops/") {
            r.hidden.push(path.clone())
        }
        if xml_part(path) {
            document_risks(path, &parse(utf8(data)?)?, r, &book_links)?;
        }
    }
    let policy = input.policy;
    let mut names = BTreeMap::new();
    if stage == Stage::Mask {
        if ppt {
            presentation::preflight(&parts, policy)?;
        }
        if !r.images.is_empty() && policy.images.is_none() {
            return Err(Error::Risk {
                kind: crate::RiskKind::Images,
                part: None,
            });
        }
        if !policy.strip_ole && r.embedded.iter().any(|p| !(host && workbook(p))) {
            return Err(Error::Risk {
                kind: crate::RiskKind::Embedded,
                part: None,
            });
        }
        if !excel && !ppt && (r.comments + r.revisions) > 0 && policy.revisions.is_none() {
            return Err(Error::Risk {
                kind: crate::RiskKind::Revisions,
                part: None,
            });
        }
        book_links.prune(&mut parts, policy, &mut plan.office.changed)?;
        if policy.mask_sheet_names {
            for (i, s) in tabs.values().enumerate() {
                let new = format!("匿名表_{}", i + 1);
                if tabs.values().any(|t| t.name == new) {
                    return Err(Error::conflict(crate::ConflictKind::SheetName));
                }
                names.insert(s.name.clone(), new.clone());
                plan.office.names.insert(new, s.name.clone());
            }
        }
    } else if let Some(rec) = record {
        names = rec.names.clone();
        for s in tabs.values_mut() {
            if let Some(old) = names.get(&s.name) {
                s.name = old.clone()
            }
        }
    }
    if stage != Stage::Inspect {
        let links = ppt.then_some(book_links);
        for (path, data) in parts.iter_mut().filter(|(p, _)| xml_part(p)) {
            let clean = sanitize(path, utf8(data)?, policy, stage, &names, links.as_ref())?;
            if clean.as_bytes() != data {
                plan.office.changed.insert(path.clone());
                *data = clean.into_bytes();
            }
        }
    }
    let mut shared = SharedStrings::default();
    if let Some(data) = parts.get("xl/sharedstrings.xml") {
        let doc = parse(utf8(data)?)?;
        for n in doc
            .descendants()
            .filter(|n| n.is_element() && local(*n) == "si")
        {
            shared.offsets.push(n.range().start);
            shared.values.push(
                spreadsheet_text(n)
                    .iter()
                    .filter_map(|t| t.text())
                    .collect::<String>(),
            );
        }
    }
    let selected = record.map_or(&policy.columns, |r| &r.columns);
    for (path, bytes) in &parts {
        if stage != Stage::Inspect && path.starts_with("custom/") && xml_part(path) {
            let doc = parse(utf8(bytes)?)?;
            for (index, n) in doc
                .descendants()
                .filter(|n| n.is_element() && n.children().any(|t| t.is_text()))
                .enumerate()
            {
                plan.blocks.push(text_block(
                    path,
                    format!("{path} 第{}段", index + 1),
                    vec![n],
                ));
            }
        } else if let Some(sheet) = tabs.get_mut(path) {
            if sheet.hidden {
                r.hidden.push(path.clone())
            }
            worksheet(
                path,
                utf8(bytes)?,
                sheet,
                &mut shared,
                selected,
                (stage, record),
                &mut plan.blocks,
            )?;
        } else if (ppt && presentation::content(path))
            || (!ppt && xml_part(path) && (path.starts_with("word/") || path.starts_with("xl/")))
        {
            let start = plan.blocks.len();
            groups(
                path,
                utf8(bytes)?,
                &mut plan.blocks,
                policy.word_columns.as_ref(),
                &mut r.word_tables,
            )?;
            // 映射本按原始位置匹配，既有文件的大小写和路径拼写必须保留。
            for b in &mut plan.blocks[start..] {
                b.location.replace_range(..path.len(), &physical[path]);
            }
        }
    }
    shared.bind(&mut plan.blocks, stage)?;
    for b in &mut plan.blocks {
        if b.xml
            .as_ref()
            .is_some_and(|span| span.path == "xl/sharedstrings.xml")
        {
            b.security = shared.securities.get(&b.text).copied();
        }
    }
    if stage == Stage::Mask {
        if let Some(columns) = &policy.word_columns {
            for (id, cols) in columns {
                if !r
                    .word_tables
                    .iter()
                    .any(|t| t.name == *id && cols.iter().all(|key| t.columns.contains_key(key)))
                {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::AmountColumn,
                        part: None,
                    });
                }
            }
        }
        for (name, cols) in selected {
            if !tabs.values().any(|s| {
                s.name == *name
                    && cols
                        .iter()
                        .all(|c| s.columns.get(c).is_some_and(|col| col.count > 0))
            }) {
                return Err(Error::Risk {
                    kind: crate::RiskKind::AmountColumn,
                    part: None,
                });
            }
        }
    }
    r.sheets = tabs.into_values().collect();
    if host {
        let mut budget = 128 * 1024 * 1024usize;
        for (path, bytes) in parts.iter().filter(|(p, _)| workbook(p)) {
            let mut nested = Plan::default();
            // 内嵌底表没有独立列选择器，按常规工作簿推荐列联动处理。
            let mut inner = Policy {
                images: policy.images,
                ..Default::default()
            };
            if stage == Stage::Mask {
                let preview = Plan::read(
                    Input {
                        format: Format::Xlsx,
                        data: bytes,
                        policy: &inner,
                    },
                    Stage::Inspect,
                    None,
                )?;
                for sheet in preview.risks.sheets {
                    for (key, col) in sheet.columns {
                        if col.suggested {
                            inner
                                .columns
                                .entry(sheet.name.clone())
                                .or_default()
                                .insert(key);
                        }
                    }
                }
            }
            let prefix = format!("{}/", physical[path]);
            let inner_record = record.map(|rec| Record {
                previous: Default::default(),
                variants: Default::default(),
                batch: rec.batch,
                file: rec.file,
                output: rec.output,
                pptx: None,
                csv: None,
                columns: Columns::new(),
                names: BTreeMap::new(),
                numeric: rec
                    .numeric
                    .iter()
                    .filter_map(|loc| loc.strip_prefix(&prefix).map(str::to_owned))
                    .collect(),
            });
            let result = read(
                Input {
                    format: Format::Xlsx,
                    data: bytes,
                    policy: &inner,
                },
                stage,
                inner_record.as_ref(),
                &mut nested,
            );
            // 损坏或伪装成工作簿的附件，检查时仍可选择剥离。联动导出和还原必须严格解析。
            if stage == Stage::Inspect && result.is_err() {
                continue;
            }
            result?;
            r.workbooks.push(path.clone());
            for part in nested.office.parts.values() {
                budget = budget.checked_sub(part.len()).ok_or(Error::Document)?;
            }
            r.images.extend(nested.risks.images);
            r.formulas += nested.risks.formulas;
            let start = plan.blocks.len();
            for mut b in nested.blocks {
                b.location = format!("{prefix}{}", b.location);
                plan.blocks.push(b)
            }
            plan.office
                .nested
                .insert(path.clone(), (start..plan.blocks.len(), nested.office));
        }
    }
    plan.office.parts = parts;
    Ok(())
}

fn unsafe_formula(text: &str) -> bool {
    // 只在语法边界识别域、函数及 DDE 管道。字符串内的普通单词不是指令。
    use std::sync::LazyLock;
    static LINK: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)(?:https?|file):|\\\\").unwrap());
    static TOKENS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r#"(?i)"(?:[^"]|"")*"|\b(?:dde(?:auto)?|includepicture|includetext)\b"#,
            r"|\b(?:webservice|hyperlink)\s*\(|\[[0-9]+\]|\|[^!]*!"
        ))
        .unwrap()
    });
    LINK.is_match(text) || TOKENS.find_iter(text).any(|m| !m.as_str().starts_with('"'))
}

pub(super) fn verify(path: &str, data: &[u8], links: &Links) -> Result<()> {
    if embedded(path, links.images())
        || data.starts_with(b"\xd0\xcf\x11\xe0")
        || data.starts_with(b"PK\x03\x04")
    {
        return Err(Error::Risk {
            kind: crate::RiskKind::EmbeddedFile,
            part: Some(path.to_owned()),
        });
    }
    if !xml_part(path) {
        if !image(path)
            && !links.images().contains(path)
            && !((path.starts_with("word/fonts/") || path.starts_with("ppt/fonts/"))
                && (path.ends_with(".odttf") || path.ends_with(".fntdata")))
            && std::str::from_utf8(data).is_err()
        {
            return Err(Error::Risk {
                kind: crate::RiskKind::Binary,
                part: Some(path.to_owned()),
            });
        }
        return Ok(());
    }
    let doc = parse(utf8(data)?)?;
    let arrays = Arrays::collect(&doc)?;
    for n in doc.descendants().filter(Node::is_element) {
        let tag = local(n);
        if links.is_book(path, n) {
            continue;
        }
        if matches!(
            tag,
            "object"
                | "oleObj"
                | "oleObject"
                | "OLEObject"
                | "altChunk"
                | "externalLink"
                | "numCache"
                | "strCache"
                | "multiLvlStrCache"
                | "connection"
        ) || (tag == "Relationship"
            && (external(n)
                || n.attribute("Type").is_some_and(|s| {
                    ["/oleobject", "/package", "/externallink", "/vbaproject"]
                        .iter()
                        .any(|end| s.to_lowercase().ends_with(end))
                })))
            || (tag == "c" && arrays.formula(n)? && n.children().any(|k| local(k) == "v"))
            || (matches!(
                tag,
                "instrText"
                    | "delInstrText"
                    | "f"
                    | "definedName"
                    | "formula"
                    | "formula1"
                    | "formula2"
            ) && n.text().is_some_and(unsafe_formula))
        {
            return Err(Error::Risk {
                kind: crate::RiskKind::CachedData,
                part: Some(path.to_owned()),
            });
        }
    }
    Ok(())
}

pub(super) fn validate_package(parts: &Parts, format: Format) -> Result<Links> {
    let main = main_part(format)?;
    if !parts.contains_key(main)
        || !parts.contains_key("[content_types].xml")
        || !parts.contains_key("_rels/.rels")
    {
        return Err(Error::Document);
    }
    let links = Links::read(parts)?;
    if format == Format::Pptx {
        presentation::verify(parts, &links)?;
    }
    links.validate(parts)?;
    Ok(links)
}
