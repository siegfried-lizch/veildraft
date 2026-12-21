//! 仅排除经单元格引用证明的非金额文本节点。未引用、混用、公式及未知部件一律严查。
use super::*;
use std::sync::LazyLock;

fn sole_text<'a>(node: Node<'a, 'a>) -> Option<(&'a str, usize)> {
    let mut children = node.descendants().filter(Node::is_text);
    let text = children.next()?;
    if children.next().is_some() {
        return None;
    }
    Some((text.text()?, text.range().start))
}

fn numbered_label(text: &str, row: u32) -> bool {
    static LIST: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^(?:[0-9]{1,3}[、.]|\([0-9]{1,3}\)|(?:附?表|行次|序号)[0-9]{1,3}$|第[0-9]{1,3}(?:部分|期|章|节|条))").unwrap()
    });
    static TITLE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^\p{Han}{1,16}(?:[0-9]{1,3}|\([0-9]{1,3}\))$").unwrap()
    });
    let t = normalized(text);
    if t.bytes().filter(|b| b.is_ascii_digit()).count() > 3
        || !(LIST.is_match(&t)
            || (row <= 12 && TITLE.is_match(&t) && !suggested(&t) && !fiscal_heading(&t)))
    {
        return false;
    }
    !t.contains(['元', '万', '亿', '¥', '$', '€', '£'])
        && amount::detect(text, Context::Text).is_ok_and(|hits| hits.is_empty())
}

pub(in crate::document) fn non_monetary_nodes(
    parts: &Parts,
    columns: Option<&Columns>,
) -> Result<BTreeMap<String, BTreeSet<usize>>> {
    let Some(columns) = columns else {
        return Ok(BTreeMap::new());
    };
    let shared = parts
        .get("xl/sharedstrings.xml")
        .map(|bytes| parse(utf8(bytes)?))
        .transpose()?;
    let strings: Vec<_> = shared
        .iter()
        .flat_map(|doc| doc.root_element().children())
        .filter(|n| n.is_element() && local(*n) == "si")
        .map(|n| {
            let mut elements = n.children().filter(Node::is_element);
            let t = elements.next()?;
            if elements.next().is_some() || local(t) != "t" {
                return None;
            }
            sole_text(t)
        })
        .collect();
    let tabs = sheets(parts)?;
    // 透视结果区即使写作“数量”，仍可能引用原金额。缓存和结果都须严查。
    let mut pivot_ranges = vec![];
    for (_, data) in parts
        .iter()
        .filter(|(p, _)| p.starts_with("xl/pivottables/") && p.ends_with(".xml"))
    {
        let doc = parse(utf8(data)?)?;
        let Some(reference) = doc
            .descendants()
            .find(|n| n.is_element() && local(*n) == "location")
            .and_then(|n| n.attribute("ref"))
        else {
            return Ok(BTreeMap::new());
        };
        let (a, b) = reference.split_once(':').unwrap_or((reference, reference));
        pivot_ranges.push((coordinate(a)?, coordinate(b)?));
    }
    let mut result = BTreeMap::<String, BTreeSet<usize>>::new();
    let mut confirmed = BTreeSet::new();
    let mut unknown = BTreeSet::new();
    for (path, bytes) in parts.iter().filter(|(path, _)| xml_part(path)) {
        let doc = parse(utf8(bytes)?)?;
        let sheet = tabs.get(path);
        let arrays = sheet.map(|_| Arrays::collect(&doc)).transpose()?;
        let mut headers = BTreeMap::<u32, (u32, bool)>::new();
        let mut numbering_row = None;
        let mut cells = BTreeSet::new();
        for c in doc
            .descendants()
            .filter(|c| c.is_element() && local(*c) == "c")
        {
            let shared_ref = c.attribute("t") == Some("s");
            let coord = c.attribute("r").and_then(|r| coordinate(r).ok());
            let mut values = c
                .children()
                .filter(|n| n.is_element() && matches!(local(*n), "v" | "is"));
            let Some(value) = values.next() else {
                if shared_ref {
                    return Ok(BTreeMap::new());
                }
                continue;
            };
            if values.next().is_some() {
                return Ok(BTreeMap::new());
            }
            let entry = if shared_ref {
                let Some(i) = value.text().and_then(|v| v.trim().parse::<usize>().ok()) else {
                    return Ok(BTreeMap::new());
                };
                strings.get(i).copied().flatten()
            } else {
                sole_text(value)
            };
            let Some((text, pos)) = entry else {
                if let Some((col, _)) = coord {
                    headers.remove(&col);
                }
                continue;
            };
            let Some((col, row)) = coord.filter(|&coord| {
                sheet.is_some()
                    && cells.insert(coord)
                    && c.parent().is_some_and(|n| {
                        local(n) == "row"
                            && n.attribute("r").and_then(|r| r.parse::<u32>().ok()) == Some(coord.1)
                    })
            }) else {
                if shared_ref {
                    unknown.insert(pos);
                }
                continue;
            };
            if arrays.as_ref().is_none_or(|a| a.formula(c).unwrap_or(true))
                || pivot_ranges
                    .iter()
                    .any(|&((x, y), (u, v))| (x..=u).contains(&col) && (y..=v).contains(&row))
            {
                headers.remove(&col);
                if shared_ref {
                    unknown.insert(pos);
                }
                continue;
            }
            let selected = sheet
                .and_then(|s| columns.get(&s.name))
                .is_some_and(|cols| cols.contains(&table::key(col as usize)));
            let label = normalized(text);
            let number = label.parse::<rust_decimal::Decimal>().is_ok();
            let ordinal = number && label.bytes().all(|b| b.is_ascii_digit());
            let index_row = numbering_row == Some(row) && ordinal;
            let known_non_amount = headers
                .get(&col)
                .is_some_and(|&(r, is_index)| row > r && (!is_index || ordinal));
            // 栏次行的编号即使位于金额列，也不是常量金额，必须有明确的行标题。
            let safe = (shared_ref && index_row)
                || (!selected && number && known_non_amount)
                || (!number && numbered_label(text, row));
            if shared_ref {
                if safe {
                    confirmed.insert(pos);
                } else {
                    unknown.insert(pos);
                }
            } else if safe {
                result.entry(path.clone()).or_default().insert(pos);
            }
            if !number {
                headers.remove(&col);
                if row <= 12 {
                    if matches!(label.as_str(), "栏次" | "栏") {
                        numbering_row = Some(row);
                    }
                    if numeric::heading(&label) == Some(NumericKind::Quantity)
                        || matches!(
                            label.as_str(),
                            "行次"
                                | "序号"
                                | "数量"
                                | "台数"
                                | "户数"
                                | "人数"
                                | "项数"
                                | "件数"
                                | "人员数"
                                | "面积"
                                | "车辆数"
                                | "车辆数(辆)"
                                | "辆"
                                | "统计数"
                                | "科目代码"
                                | "编号"
                        )
                    {
                        headers.insert(col, (row, matches!(label.as_str(), "行次" | "序号")));
                    }
                }
            }
        }
    }
    confirmed.retain(|pos| !unknown.contains(pos));
    result.insert("xl/sharedstrings.xml".into(), confirmed);
    Ok(result)
}
