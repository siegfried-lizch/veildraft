//! 按 Word 逻辑网格维护列头。仅用 Node 定位，输出仍走原有文本区间改写。
use super::*;
use regex::Regex;
use std::sync::LazyLock;

static UNIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"单位:?(?:人民币)?(万亿|千万|百万|十万|亿|万|千)?(?:美元|港元|欧元|元)").unwrap()
});
pub(super) static FINANCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"金额|价款|余额|收入|营收|利润|资产|负债|现金流|发行规模|募集资金|支出|费用|成本|损益|应收|应付|净额|发生额|账面价值|注册资本|注册资金|面值|股东权益|所有者权益|货币资金|借款|净值|本金|利息|债务|投资额|人民币|[万亿千美]元|\(元\)").unwrap()
});
static EXCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"年份|年度编号|序号|行次|表号|编号|日期|代码|页码|条款|条号|账号|合同号|证件|电话|邮编|排名|^序$|^年$|^第.*条$").unwrap()
});
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:19|20|21)\d{2}(?:(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01]))?$").unwrap()
});
static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:19|20|21)\d{2}(?:年|[-./]|$)|本期|上期|期末|期初|年末|年初").unwrap()
});

#[derive(Default)]
struct Group {
    label: String,
    positions: Vec<usize>,
    anchors: usize,
}

pub(super) struct Cell {
    pub security: Option<security::Column>,
    pub amount: Option<(Unit, String)>,
    pub field: Option<numeric::Field>,
    pub excluded: bool,
}
fn label(n: Node<'_, '_>) -> String {
    normalized(
        &strings(n)
            .iter()
            .filter_map(|n| n.text())
            .flat_map(str::chars)
            .take(120)
            .collect::<String>(),
    )
}
fn attribute<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == "val")
        .map(|a| a.value())
}
fn property<'a, 'b>(n: Node<'a, 'b>, pr: &str, key: &str) -> Option<Node<'a, 'b>> {
    n.children()
        .find(|c| local(*c) == pr)?
        .children()
        .find(|c| local(*c) == key)
}
fn declared(text: &str) -> Option<Unit> {
    UNIT.find(text).map(|m| unit(m.as_str()))
}
fn row_label(s: &str) -> bool {
    static ORDINAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:第?[一二三四五六七八九十百零〇\d]+[、.号]?|[（(][一二三四五六七八九十百零〇\d]+[)）])$").unwrap()
    });
    s.chars().any(char::is_alphabetic)
        && !ORDINAL.is_match(s)
        && !numeric::plain(s)
        && numeric::indicator_kind(s).is_none()
        && !numeric::indicator_cell(s)
        && !numeric::money_cell(s)
}

pub(super) fn columns(
    path: &str,
    doc: &Document<'_>,
    choices: Option<&Columns>,
    tables: &mut Vec<Sheet>,
) -> Result<BTreeMap<usize, Cell>> {
    let mut result = BTreeMap::new();
    for (number, tbl) in doc
        .descendants()
        .filter(|n| n.is_element() && local(*n) == "tbl")
        .enumerate()
    {
        let mut sheet = Sheet {
            name: format!("{path}#{}", number + 1),
            ..Default::default()
        };
        let mut scale = tbl
            .prev_siblings()
            .skip(1)
            .filter(Node::is_element)
            .take(2)
            .take_while(|n| local(*n) == "p")
            .find_map(|p| declared(&label(p)));
        let mut headers = BTreeMap::<usize, String>::new();
        let mut security_headers = BTreeMap::new();
        let mut merged = BTreeMap::new();
        let mut groups = BTreeMap::<String, BTreeMap<NumericKind, Group>>::new();
        let mut started = false;
        for (ri, row) in tbl.children().filter(|n| local(*n) == "tr").enumerate() {
            let mut x = property(row, "trPr", "gridBefore")
                .and_then(attribute)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0usize);
            let mut cells = Vec::new();
            let mut next = BTreeMap::new();
            for tc in row.children().filter(|n| local(*n) == "tc") {
                let merge = property(tc, "tcPr", "vMerge");
                let continuation = merge.is_some_and(|m| attribute(m) != Some("restart"));
                let width = property(tc, "tcPr", "gridSpan")
                    .and_then(attribute)
                    .and_then(|s| s.parse().ok())
                    .or_else(|| {
                        if continuation {
                            merged.get(&x).copied()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(1usize);
                if width == 0 || x.saturating_add(width) > 16384 {
                    return Err(Error::Document);
                }
                if merge.is_some() {
                    next.insert(x, width);
                }
                let text = label(tc);
                cells.push((x, width, tc, text, continuation));
                x += width;
            }
            merged = next;
            let paired = cells.iter().any(|(_, _, _, s, _)| security::code_header(s));
            let data = cells.iter().any(|(_, _, _, s, _)| {
                (numeric::plain(s) && !DATE.is_match(s))
                    || numeric::indicator_cell(s)
                    || numeric::money_cell(s)
            });
            if !started && !data {
                for (x, width, _, s, cont) in &cells {
                    if *cont || s.is_empty() {
                        continue;
                    }
                    if ri < 2
                        && let Some(u) = declared(s)
                    {
                        scale = Some(u);
                        continue;
                    }
                    if let Some(sec) = security::table_column(s, paired) {
                        security_headers.insert(*x, sec);
                    }
                    for col in *x..*x + width {
                        let h = headers.entry(col).or_default();
                        if h.len() < 512 {
                            h.push_str(s);
                        }
                    }
                }
            }
            started |= data;
            // 从左向右只维护本行最近的有效名称。数字、空格和占位符不覆盖名称。
            let mut row_name = "";
            for (x, _, tc, s, cont) in &cells {
                let header = headers.get(x).map_or("", String::as_str);
                let key = table::key(x + 1);
                let mut cell = Cell {
                    security: security_headers.get(x).copied(),
                    amount: None,
                    field: None,
                    excluded: false,
                };
                let explicit = numeric::indicator_kind(s);
                let money = numeric::money_cell(s);
                if !cont && (numeric::plain(s) || explicit.is_some() || money) {
                    cell.excluded = true;
                    if !DATE.is_match(s)
                        && !EXCLUDE.is_match(header)
                        && !EXCLUDE.is_match(row_name)
                        && cell.security.is_none()
                    {
                        let financial = FINANCE.is_match(header)
                            || FINANCE.is_match(row_name)
                            || (scale.is_some()
                                && (PERIOD.is_match(header)
                                    || fiscal_heading(header)
                                    || matches!(row_name, "合计" | "小计" | "总计")));
                        let anchor = if amount::anchor_label(row_name) {
                            Some(row_name)
                        } else if amount::anchor_label(header) {
                            Some(header)
                        } else {
                            None
                        };
                        let kind = if explicit == Some(NumericKind::Ratio)
                            && anchor.is_some_and(|label| label.contains("法定"))
                        {
                            Some(NumericKind::Amount)
                        } else {
                            explicit
                                .or_else(|| {
                                    (money || anchor.is_some()).then_some(NumericKind::Amount)
                                })
                                .or_else(|| numeric::heading(header))
                                .or_else(|| numeric::heading(row_name))
                                .or(financial.then_some(NumericKind::Amount))
                        };
                        if let Some(kind) = kind {
                            let group = groups.entry(key).or_default().entry(kind).or_default();
                            if group.positions.is_empty() {
                                group.label =
                                    if header.is_empty() { row_name } else { header }.into();
                            }
                            group.positions.push(tc.range().start);
                            if kind == NumericKind::Amount {
                                let u = if header.contains('元') {
                                    unit(header)
                                } else {
                                    scale.unwrap_or(Unit::One)
                                };
                                group.anchors += usize::from(anchor.is_some());
                                let name = anchor.unwrap_or(if PERIOD.is_match(header) {
                                    "金额"
                                } else {
                                    header
                                });
                                cell.amount = Some((u, name.into()));
                            }
                        }
                    }
                }
                if !cont && row_label(s) {
                    row_name = s;
                }
                result.insert(tc.range().start, cell);
            }
        }
        // 读完整张表才能确定年份列是否混排。混合列的旧键只选择金额。
        for (col, kinds) in groups {
            let mixed = kinds.len() > 1;
            for (kind, group) in kinds {
                let key = numeric::column_key(&col, kind, mixed);
                let selected = choices
                    .is_none_or(|c| c.get(&sheet.name).is_some_and(|cols| cols.contains(&key)));
                for pos in &group.positions {
                    let cell = result.get_mut(pos).ok_or(Error::Document)?;
                    if let Some((_, name)) = &cell.amount {
                        if !selected && !amount::anchor_label(name) {
                            cell.amount = None;
                        }
                    } else {
                        cell.field = Some(numeric::Field { kind, selected });
                    }
                }
                sheet.columns.insert(
                    key,
                    Column {
                        numeric_kind: kind,
                        label: group.label,
                        count: group.positions.len(),
                        suggested: true,
                        anchor_count: group.anchors,
                    },
                );
            }
        }
        if !sheet.columns.is_empty() {
            tables.push(sheet);
        }
    }
    Ok(result)
}

#[test]
fn year_values_and_ordinals_never_replace_the_row_label() {
    for cell in [
        "2024", "2023", "2022", "-123.5", "100亿", "83人", "(18%)", "①", "二、", "(3)", "—", "…",
        "",
    ] {
        assert!(!row_label(&normalized(cell)), "{cell} 应继承左侧行名");
    }
    for cell in ["营业收入", "持股比例", "员工人数"] {
        assert!(row_label(cell));
    }
}
