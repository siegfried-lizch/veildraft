//! 非金额指标保留原始 UTF-8 区间。只有实际遮罩才创建映射，永不进入缩放计算。
use super::*;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericMode {
    #[default]
    Pass,
    Mask,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize)]
pub enum NumericKind {
    #[default]
    Amount,
    Ratio,
    Quantity,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NumericEntry {
    pub file: Fingerprint,
    pub location: String,
    pub original: String,
    pub exported: String,
}
#[derive(Default)]
pub struct NumericCounts {
    pub table_amounts: usize,
    pub ratios: usize,
    pub quantities: usize,
    pub table_ratios: usize,
    pub table_quantities: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Field {
    pub kind: NumericKind,
    pub selected: bool,
}

static RATIO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"比例|占比|比重|率|增速|同比|环比|%|‰|(?i:\bbps?\b)").unwrap());
static QUANTITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"面积|数量|产量|销量|产能|股数|股本数量|持股数量|户数|人数|人员数|员工数|车辆数|台数|装机容量|库存|里程|平方米|公顷|万吨|万股|万人|兆瓦|千瓦时").unwrap()
});
pub(super) fn heading(label: &str) -> Option<NumericKind> {
    let key = normalized(label);
    if amount::anchor_label(&key) {
        return None;
    }
    if key.contains("功率") {
        return Some(NumericKind::Quantity);
    }
    if RATIO.is_match(&key) {
        Some(NumericKind::Ratio)
    } else if QUANTITY.is_match(&key)
        && !["金额", "余额", "价值", "单价", "元", "成本"]
            .iter()
            .any(|s| key.contains(s))
    {
        Some(NumericKind::Quantity)
    } else {
        None
    }
}
const NUMBER: &str = r"[-+负－＋]?(?:[0-9０-９]{1,3}(?:[,，][0-9０-９]{3})+|[0-9０-９]+)(?:[.．][0-9０-９]+)?(?:[Ee][-+]?[0-9]+)?";
static PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^(?:{NUMBER}|[(（]{NUMBER}[)）])$")).unwrap());
fn explicit_cell(s: &str) -> Option<NumericKind> {
    let c = EXPLICIT.captures(s)?;
    (c.get(0)?.as_str() == s).then_some(if c.name("ratio").is_some() {
        NumericKind::Ratio
    } else {
        NumericKind::Quantity
    })
}
pub(super) fn indicator_kind(text: &str) -> Option<NumericKind> {
    let s = text.trim();
    let inner = s
        .strip_prefix(['(', '（'])
        .and_then(|v| v.strip_suffix([')', '）']));
    explicit_cell(inner.unwrap_or(s).trim())
}

// 单元格整体是金额时才绑定列，段落里的金额仍走正文识别。
pub(super) fn money_cell(text: &str) -> bool {
    static MONEY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(
        r"^(?:(?:人民币|[¥￥$]|美元|港元|欧元)\s*{NUMBER}|{NUMBER}\s*(?:万亿|千万|百万|十万|亿|万|千)?(?:美元|港元|欧元|元|圆)|{NUMBER}\s*(?:万亿|千万|百万|十万|亿|万|千))$"
    )).unwrap()
    });
    MONEY.is_match(text.trim())
}

pub(super) fn column_key(col: &str, kind: NumericKind, mixed: bool) -> String {
    match kind {
        NumericKind::Quantity if mixed => format!("{col}:Quantity"),
        NumericKind::Ratio if mixed => format!("{col}:Ratio"),
        _ => col.into(),
    }
}

// Excel / CSV 读完整列后再分配键，避免后出现的显式比率覆盖同列金额。
#[derive(Default)]
pub(super) struct TableFields {
    indicators: BTreeMap<String, BTreeMap<NumericKind, Vec<usize>>>,
    // 若后面的单元格才出现货币单位，扫描摘要也必须包含同列前面的裸值。
    pending_amounts: BTreeMap<String, Vec<(usize, Unit)>>,
}

impl TableFields {
    pub fn add(&mut self, key: &str, kind: NumericKind, pos: usize) {
        self.indicators
            .entry(key.into())
            .or_default()
            .entry(kind)
            .or_default()
            .push(pos);
    }

    pub fn defer_amount(&mut self, col: &str, pos: usize, unit: Unit) {
        self.pending_amounts
            .entry(col.into())
            .or_default()
            .push((pos, unit));
    }

    pub fn bind(self, sheet: &mut Sheet, selected: &Columns, blocks: &mut [Block]) {
        for (col, cells) in self.pending_amounts {
            let header = &sheet.columns[&col];
            if header.suggested {
                for (pos, unit) in cells {
                    blocks[pos].column = Some((unit, header.label.clone()));
                }
            }
        }
        for (col, kinds) in self.indicators {
            let header = &sheet.columns[&col];
            let label = header.label.clone();
            let mixed = header.count > 0 || kinds.len() > 1;
            for (kind, positions) in kinds {
                let key = column_key(&col, kind, mixed);
                let chosen = selected
                    .get(&sheet.name)
                    .is_some_and(|cols| cols.contains(&key));
                for &pos in &positions {
                    blocks[pos].field(kind, chosen);
                }
                sheet.columns.insert(
                    key,
                    Column {
                        label: label.clone(),
                        numeric_kind: kind,
                        count: positions.len(),
                        suggested: true,
                        anchor_count: 0,
                    },
                );
            }
        }
    }
}

pub(super) fn table_indicator(label: &str, value: &str) -> Option<NumericKind> {
    if let Some(kind) = indicator_kind(value) {
        if kind == NumericKind::Ratio && label.contains("法定") && amount::anchor_label(label) {
            return None;
        }
        return Some(kind);
    }
    plain(value).then(|| heading(label)).flatten()
}

impl NumericKind {
    pub(super) fn active(self, options: &Options) -> bool {
        match self {
            Self::Ratio => options.ratio_mode == NumericMode::Mask,
            Self::Quantity => options.quantity_mode == NumericMode::Mask,
            // 金额模式由金额引擎处理，Pass 也要核对公开锚点。
            Self::Amount => true,
        }
    }
}
impl Field {
    pub(super) fn enabled(self, options: &Options) -> bool {
        self.selected && self.kind.active(options)
    }
}

pub(super) fn quantity_cell(value: &str) -> bool {
    explicit_cell(value.trim()) == Some(NumericKind::Quantity)
}
// Word 传入规范化的整格文本。仅完整数值和代号标记数据行，保留“占比（%）”等表头。
pub(super) fn indicator_cell(value: &str) -> bool {
    let inner = value.strip_prefix('(').and_then(|v| v.strip_suffix(')'));
    let s = inner.unwrap_or(value);
    match explicit_cell(s) {
        Some(NumericKind::Ratio) => true,
        Some(NumericKind::Quantity) => inner.is_none(),
        _ => crate::ner::NUMERIC_TAG
            .find(s)
            .is_some_and(|m| m.as_str() == s),
    }
}
pub(super) fn plain(value: &str) -> bool {
    PLAIN.is_match(value.trim())
}
static EXPLICIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
    r"{NUMBER}[ \t　]*(?:(?P<ratio>[%％‰]|(?i:bps?))|(?:亿|万|千)?(?:平方米|公顷|亩|吨|股|人|台|套|辆|户|兆瓦|千瓦时))"
)).unwrap()
});

impl Block {
    pub(super) fn field(&mut self, kind: NumericKind, selected: bool) {
        self.field = Some(Field { kind, selected });
        self.unselected_column = true;
        self.column = None;
    }
    fn indicators(&self) -> Vec<(Range<usize>, NumericKind)> {
        let text = &self.text;
        let value = text.trim();
        if self
            .column
            .as_ref()
            .is_some_and(|(_, label)| amount::anchor_label(label))
        {
            return vec![];
        }
        if let Some(f) = self.field
            && (plain(value) || quantity_cell(value))
        {
            let start = text.len() - text.trim_start().len();
            return vec![(start..start + value.len(), f.kind)];
        }
        let mut previous_end = 0;
        EXPLICIT
            .captures_iter(text)
            .filter_map(|c| {
                let mut m = c.get(0)?.range();
                if text[..m.start].ends_with(|c: char| c.is_ascii_digit())
                    && text[m.clone()].starts_with(['-', '－'])
                {
                    m.start += text[m.clone()].chars().next()?.len_utf8();
                }
                let before = &text[..m.start];
                // 法定利率的强制遮罩只归属当前值，不能吞掉同一句的后续比率。
                let prefix = &before[previous_end..];
                previous_end = m.end;
                let after = &text[m.end..];
                if before.trim_end().ends_with('第')
                    || before.ends_with(|ch: char| {
                        ch.is_ascii_alphanumeric() || matches!(ch, '.' | '．')
                    })
                    || (text[m.clone()].ends_with('人') && after.starts_with("民币"))
                    || (text[m.clone()].ends_with('股')
                        && after.starts_with(['份', '票', '东', '权']))
                    || (text[m.clone()].ends_with(['p', 'P', 's', 'S'])
                        && after.starts_with(|c: char| c.is_ascii_alphanumeric()))
                {
                    return None;
                }
                let kind = if c.name("ratio").is_some() {
                    let clause = prefix
                        .rsplit(['，', '。', '；', ';', ',', '\n'])
                        .next()
                        .unwrap_or_default();
                    if ["法定费率", "法定税率", "法定利率", "法定收费标准"]
                        .iter()
                        .any(|x| clause.contains(x))
                    {
                        return None;
                    }
                    NumericKind::Ratio
                } else {
                    NumericKind::Quantity
                };
                Some((m, kind))
            })
            .collect()
    }
    pub(super) fn count_indicators(&self, counts: &mut NumericCounts) {
        for (_, kind) in self.indicators() {
            if kind == NumericKind::Ratio {
                counts.ratios += 1;
                counts.table_ratios += usize::from(self.in_table);
            } else {
                counts.quantities += 1;
                counts.table_quantities += usize::from(self.in_table);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Registry {
    ratios: usize,
    quantities: usize,
    pub entries: Vec<NumericEntry>,
}
impl Registry {
    pub fn new(project: &Project) -> Self {
        let mut result = Self::default();
        for entry in project.batches().iter().flat_map(|b| &b.indicators) {
            for (prefix, counter) in [
                ("[比率", &mut result.ratios),
                ("[数值", &mut result.quantities),
            ] {
                if let Some(n) = entry
                    .exported
                    .strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(']'))
                    .and_then(|n| n.parse().ok())
                {
                    *counter = (*counter).max(n);
                }
            }
        }
        result
    }
    pub fn apply(&mut self, file: Fingerprint, b: &mut Block, options: &Options) -> Result<()> {
        let original_edits = b.edits.len();
        for (range, kind) in b.indicators() {
            let field = b.field.unwrap_or(Field {
                kind,
                selected: true,
            });
            if !field.enabled(options) {
                continue;
            }
            let (prefix, count) = match kind {
                NumericKind::Ratio => ("比率", &mut self.ratios),
                NumericKind::Quantity => ("数值", &mut self.quantities),
                NumericKind::Amount => continue,
            };
            if b.edits[..original_edits]
                .iter()
                .any(|(r, _)| r.start < range.end && range.start < r.end)
            {
                continue;
            }
            *count = count.checked_add(1).ok_or(Error::Invalid)?;
            let tag = format!("[{prefix}{count}]");
            self.entries.push(NumericEntry {
                file,
                location: b.location.clone(),
                original: b.text[range.clone()].into(),
                exported: tag.clone(),
            });
            b.edits.push((range, tag));
        }
        b.edits.sort_by_key(|e| e.0.start);
        Ok(())
    }
}

#[test]
fn word_data_requires_a_whole_cell_match() {
    for value in [
        "54.01%",
        "-3.2%",
        "120bps",
        "(-12.5%)",
        "1,000 万股",
        "[比率12]",
        "([比率1])",
        "[数值8]",
        "[金额9]",
    ] {
        assert!(
            indicator_cell(&normalized(value)),
            "整格数据不得并入列头 {value}"
        );
    }
    for heading in [
        "占比（%）",
        "毛利率(%)",
        "同比增速%",
        "占比≥10%",
        "120bps 以上",
        "金额[比率1]",
    ] {
        assert!(
            !indicator_cell(&normalized(heading)),
            "列头不能按数值子串判定 {heading}"
        );
    }
}
