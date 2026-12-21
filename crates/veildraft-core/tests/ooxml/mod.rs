//! 只对编译时嵌入的两个合成样本做实验。没有文件导入或通用脱敏 API。
use roxmltree::{Document, Node};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    ops::Range,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const WORD: &[u8] = include_bytes!("../../../../fixtures/ooxml/synthetic.docx");
pub const BOOK: &[u8] = include_bytes!("../../../../fixtures/ooxml/synthetic.xlsx");
const DATA: &str = "xl/worksheets/sheet1.xml";
const SHEET: &str = "xl/worksheets/sheet2.xml";
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MAP: [(&str, &str); 3] = [
    ("虚构Q7样本", "[公司A]"),
    ("审阅甲零", "[人员A]"),
    ("73129", "93217"),
];
const STALE: &str = "73132";
type Values = BTreeMap<String, String>;
pub type Calculator = fn(&str, &str) -> Result<Values>;

pub fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| n.has_tag_name(name))
}

type Patch = (Range<usize>, String);
type Journal = BTreeMap<String, Vec<Patch>>;

// 区间相对原始 UTF-8 字节。逆向补丁只在内存中保留，对应未再编辑的输出。
pub fn patch(xml: &str, mut edits: Vec<Patch>) -> Result<(String, Vec<Patch>)> {
    edits.sort_by_key(|p| p.0.start);
    let mut out = String::new();
    let mut undo = Vec::new();
    let mut pos = 0;
    for (span, text) in edits {
        out.push_str(xml.get(pos..span.start).ok_or("区间重叠或边界无效")?);
        let start = out.len();
        out.push_str(&text);
        pos = span.end;
        undo.push((
            start..out.len(),
            xml.get(span).ok_or("切断 UTF-8")?.to_owned(),
        ));
    }
    out.push_str(&xml[pos..]);
    Document::parse(&out)?;
    Ok((out, undo))
}

// 先拼接本段 w:t 文本，再将命中区间投影回各 run。保留首个 run 的样式，后续只删命中字符。
fn paragraph(p: Node, edits: &mut Vec<Patch>) -> Result<()> {
    let mut joined = String::new();
    let mut nodes = Vec::new();
    for n in p
        .descendants()
        .filter(|n| n.is_text() && n.parent().is_some_and(|v| v.has_tag_name((WORD_NS, "t"))))
    {
        let start = joined.len();
        joined.push_str(n.text().ok_or("空文本")?);
        nodes.push((start..joined.len(), n));
    }
    let (from, to) = MAP[0];
    let mut replacements: BTreeMap<usize, Vec<Patch>> = BTreeMap::new();
    for (at, _) in joined.match_indices(from) {
        for (i, (span, _)) in nodes.iter().enumerate() {
            let lo = span.start.max(at);
            let hi = span.end.min(at + from.len());
            if lo < hi {
                replacements.entry(i).or_default().push((
                    lo - span.start..hi - span.start,
                    if lo == at { to.into() } else { String::new() },
                ));
            }
        }
    }
    for (i, changes) in replacements {
        let n = nodes[i].1;
        let mut value = n.text().ok_or("空文本")?.to_owned();
        for (span, new) in changes.into_iter().rev() {
            value.replace_range(span, &new);
        }
        edits.push((
            n.range(),
            value
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
        ));
    }
    Ok(())
}

fn mask(value: &str) -> String {
    MAP.iter()
        .fold(value.to_owned(), |s, (from, to)| s.replace(from, to))
}

pub fn edit_part(path: &str, xml: &str, values: Option<&Values>) -> Result<Vec<Patch>> {
    let doc = Document::parse(xml)?;
    let mut edits = Vec::new();
    for n in doc.descendants().filter(Node::is_element) {
        let tag = n.tag_name().name();
        if tag == "Relationship"
            && (n.attribute("TargetMode") == Some("External")
                || n.attribute("Type")
                    .is_some_and(|t| t.ends_with("/oleObject") || t.contains("/externalLink")))
        {
            return Err(format!("拦截外链或嵌入对象 {path}").into());
        }
        if n.has_tag_name((WORD_NS, "p")) {
            paragraph(n, &mut edits)?;
        }
        if path == SHEET && tag == "c" && child(n, "f").is_some() {
            let address = n.attribute("r").ok_or("缺少坐标")?;
            let v = child(n, "v").ok_or("夹具缺少旧缓存")?;
            let new = match values {
                None => String::new(),
                Some(cache) => format!("<v>{}</v>", cache.get(address).ok_or("缺少计算结果")?),
            };
            edits.push((v.range(), new));
        }
        for a in n.attributes() {
            let next = match (path, tag, a.name()) {
                ("xl/workbook.xml", "calcPr", "fullCalcOnLoad") if values.is_none() => {
                    "1".to_owned()
                }
                (_, _, "author") if a.namespace() == Some(WORD_NS) => mask(a.value()),
                ("xl/pivotCache/pivotCacheDefinition1.xml", "s", "v")
                | ("xl/pivotCache/pivotCacheDefinition1.xml", "sharedItems", "maxValue")
                | ("xl/pivotCache/pivotCacheRecords1.xml", "n", "v") => mask(a.value()),
                _ => continue,
            };
            if next != a.value() {
                edits.push((a.range_value(), next));
            }
        }
        // 只允许命中的文本节点，其他位置（尤其 f）留给残留扫描拦截。
        let allowed = path.starts_with("docProps/")
            || n.has_tag_name((WORD_NS, "delText"))
            || (path.starts_with("xl/")
                && (tag == "t"
                    || (tag == "v" && !n.parent().is_some_and(|p| child(p, "f").is_some()))));
        if allowed && let Some(t) = n.first_child().filter(Node::is_text) {
            let raw = &xml[t.range()];
            let next = mask(raw);
            if raw != next {
                edits.push((t.range(), next));
            }
        }
    }
    Ok(edits)
}

pub fn part(input: &[u8], path: &str) -> Result<String> {
    let mut zip = ZipArchive::new(Cursor::new(input))?;
    let mut xml = String::new();
    zip.by_name(path)?.read_to_string(&mut xml)?;
    Ok(xml)
}

fn rewrite(
    input: &[u8],
    mut plan: impl FnMut(&str, &str) -> Result<Vec<Patch>>,
) -> Result<(Vec<u8>, Journal)> {
    let mut src = ZipArchive::new(Cursor::new(input))?;
    let mut dst = ZipWriter::new(Cursor::new(Vec::new()));
    let mut undo = Journal::new();
    for i in 0..src.len() {
        let mut file = src.by_index(i)?;
        let name = file.name()?.into_owned();
        let mut xml = String::new();
        file.read_to_string(&mut xml)?;
        let patches = plan(&name, &xml)?;
        if patches.is_empty() {
            drop(file);
            dst.raw_copy_file(src.by_index(i)?)?;
        } else {
            let (next, reverse) = patch(&xml, patches)?;
            dst.start_file(&name, SimpleFileOptions::default())?;
            dst.write_all(next.as_bytes())?;
            undo.insert(name, reverse);
        }
    }
    Ok((dst.finish()?.into_inner(), undo))
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn check(path: &str, bytes: &[u8]) -> Result<()> {
    let compact = normalized(&String::from_utf8_lossy(bytes));
    for s in MAP.iter().map(|p| p.0).chain([STALE]) {
        if bytes.windows(s.len()).any(|v| v == s.as_bytes()) || compact.contains(s) {
            return Err(format!("原文残留于 {path}").into());
        }
    }
    Ok(())
}

pub fn scan(bytes: &[u8]) -> Result<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        let name = file.name()?.into_owned();
        let mut xml = String::new();
        file.read_to_string(&mut xml)?;
        check(&name, xml.as_bytes())?;
        let doc = Document::parse(&xml)?;
        let mut joined = String::new();
        for n in doc.descendants() {
            if n.is_text() {
                joined.push_str(n.text().unwrap_or_default());
            }
            for attr in n.attributes() {
                check(&name, attr.value().as_bytes())?;
            }
        }
        check(&name, joined.as_bytes())?;
    }
    check("ZIP", bytes)
}

pub fn run(input: &[u8], calculate: Option<Calculator>) -> Result<Vec<u8>> {
    if input != BOOK && input != WORD {
        return Err("只允许内置夹具".into());
    }
    let cache = if let Some(calc) = calculate {
        let data = part(input, DATA)?;
        let (masked, _) = patch(&data, edit_part(DATA, &data, None)?)?;
        Some(calc(&masked, &part(input, SHEET)?)?)
    } else {
        None
    };
    let (output, mut undo) = rewrite(input, |path, xml| edit_part(path, xml, cache.as_ref()))?;
    scan(&output)?;
    let (restored, _) = rewrite(&output, |name, _| Ok(undo.remove(name).unwrap_or_default()))?;
    let source = ZipArchive::new(Cursor::new(input))?;
    for i in 0..source.len() {
        let file = source.by_index_data(i)?;
        let name = file.name()?;
        if part(input, &name)? != part(&restored, &name)? {
            return Err(format!("还原不一致 {name}").into());
        }
    }
    Ok(output)
}
