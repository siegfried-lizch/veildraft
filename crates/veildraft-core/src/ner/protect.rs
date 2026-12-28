//! 完整名称只保护自己所在的位置。不能把简称整体加入白名单。
use super::{AhoCorasick, Compact, Hit, LazyLock, Projection, names, region, security};
use crate::model::{Alias, Entity, Form, GlobalRules, Kind, normalized};
use std::ops::Range;

// 只用确定的完整名称，绝不凭「某证券 + 交易所」推断公共主体。
// 第二列是会与独立机构名重名的前缀，不放宽到任意子串。
const PUBLIC: &[(&str, &str)] = &[
    ("上海证券交易所", "上海证券"),
    ("深圳证券交易所", "深圳证券"),
    ("北京证券交易所", "北京证券"),
    ("上海期货交易所", "上海期货"),
    ("广州期货交易所", "广州期货"),
    ("中国金融期货交易所", "中国金融期货"),
    ("上海黄金交易所", "上海黄金"),
    ("香港联合交易所", "香港联合"),
    ("中国证券监督管理委员会", "中国证券"),
    ("中国银行保险监督管理委员会", "中国银行"),
];

pub(crate) fn public_prefix(key: &str) -> bool {
    PUBLIC.iter().any(|&(_, short)| key == short)
}

pub(crate) fn eligible(e: &Entity, a: &Alias, rules: &GlobalRules) -> bool {
    !e.from_blocklist()
        && !matches!(e.kind, Kind::Region | Kind::Sensitive)
        && (a.form != Form::Full
            || matches!(
                e.kind,
                Kind::Company | Kind::Organization | Kind::Identifier
            ))
        && public_prefix(&normalized(&a.original))
        && !rules.blocked(&a.original)
}

pub(super) fn object_of_trade(tail: &str) -> bool {
    [
        "需", "得", "涉及", "致", "用", "产生", "形成", "发生", "造成",
    ]
    .iter()
    .any(|w| tail.starts_with(w))
}

// 使用未删除空白的原文，表头、换行和不同单元格不可拼出豁免。
// 连续排版 run 可跨越，显式换行、制表符等断点按结构核对。
pub(crate) fn prefixes<'a>(
    text: &'a str,
    breaks: &'a [usize],
) -> impl Iterator<Item = Range<usize>> + 'a {
    static MARKET: LazyLock<AhoCorasick> =
        LazyLock::new(|| AhoCorasick::new(PUBLIC.iter().map(|p| p.0)).unwrap());
    MARKET.find_iter(text).filter_map(move |m| {
        let (full, short) = PUBLIC[m.pattern().as_usize()];
        let i = breaks.partition_point(|&b| b <= m.start());
        if breaks.get(i).is_some_and(|&b| b < m.end())
            || full.ends_with("交易所") && object_of_trade(&text[m.end()..])
        {
            return None;
        }
        Some(m.start()..m.start() + short.len())
    })
}

pub(super) fn region_guards(
    map: &Projection,
    compact: Option<&Compact>,
    breaks: &[usize],
) -> Vec<Hit> {
    let text = map.text.as_str();
    let mut guards = names::organizations(text, compact);
    guards.retain(|h| h.kind == "public");
    security::scan(text, &mut guards);
    let mut added = region::institutions(text);
    added.extend(prefixes(text, &[]).map(|r| Hit::new(r, "public")));
    if let Some(view) = compact {
        added.extend(view.project(region::institutions(&view.text)));
    }
    guards.extend(added.into_iter().filter(|h| {
        let (Some(a), Some(b)) = (map.original(h.start), map.original(h.end)) else {
            return false;
        };
        let i = breaks.partition_point(|&br| br <= a);
        !text[h.start..h.end].chars().any(char::is_control)
            && breaks.get(i).is_none_or(|&br| br >= b)
    }));
    guards
}

// 替换与残留按同一逻辑块计算。未实际读出的段落不产生任何保护区间。
pub(crate) fn regional_ranges(raw: &str, breaks: &[usize]) -> Vec<Range<usize>> {
    let map = Projection::new(raw);
    let compact = map
        .text
        .contains(crate::model::ignored)
        .then(|| Compact::new(&map.text));
    let mut ranges: Vec<_> = region_guards(&map, compact.as_ref(), breaks)
        .into_iter()
        .filter_map(|h| Some(map.original(h.start)?..map.original(h.end)?))
        .collect();
    // 同一机构可能同时符合多个证据，规范化坐标前合并其重叠区间。
    ranges.sort_unstable_by_key(|r| r.start);
    ranges.dedup_by(|next, prev| {
        if next.start < prev.end {
            prev.end = prev.end.max(next.end);
            true
        } else {
            false
        }
    });
    ranges
}
