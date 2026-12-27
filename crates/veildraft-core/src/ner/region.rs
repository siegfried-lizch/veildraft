//! 只识别名称，不推断同名行政区的归属。词表生成与快照见 DATA_PROVENANCE.md。
use super::{AhoCorasick, BTreeMap, Hit, LazyLock, Regex, pattern};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Evidence {
    CountyShort,
    Short,
    Full,
}

static NAMES: LazyLock<(AhoCorasick, Vec<Evidence>)> = LazyLock::new(|| {
    let mut words = BTreeMap::new();
    for row in include_str!("regions.txt").lines() {
        let mut fields = row.split_whitespace();
        let level = fields.next().unwrap();
        words.insert(fields.next().unwrap(), Evidence::Full);
        for short in fields {
            let evidence = if level == "A" {
                Evidence::CountyShort
            } else {
                Evidence::Short
            };
            let old = words.entry(short).or_insert(evidence);
            *old = (*old).max(evidence);
        }
    }
    // 常见园区和乡镇用名，裸词和普通动词不单独触发。
    for word in ["建设", "幸福"] {
        words.insert(word, Evidence::CountyShort);
    }
    (
        AhoCorasick::new(words.keys()).unwrap(),
        words.into_values().collect(),
    )
});

/// 机构边界只需要确认该字是否位于地名内部，县级简称也应保护。
pub(super) fn inside_place(s: &str, at: usize) -> bool {
    NAMES
        .0
        .find_overlapping_iter(s)
        .any(|m| m.start() <= at && at < m.end())
}

// A place at the start of a company need not be a standalone region. Keep
// county short forms, but not the extra verbs used only by the address rules.
pub(super) fn company_prefixes(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    NAMES
        .0
        .find_overlapping_iter(text)
        .map(|m| m.range())
        .filter(|r| !matches!(&text[r.clone()], "建设" | "幸福" | "城区" | "郊区" | "矿区"))
}

const ZONES: &str = concat!(
    "高新技术产业开发区|高新技术开发区|高新技术产业园区|经济技术开发区|经济开发区|",
    "自由贸易试验区|自由贸易区|自贸试验区|自贸区|工业园区|产业园区|高新区|经开区|开发区|新区"
);
static ZONE: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("^(?:{ZONES})")));
// 无字典前缀的命名园区，限定左界，避免把整句吞入。
static NAMED_ZONE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"(?:位于|地处|坐落于|落户|入驻|迁至|^|[^\p{{Han}}])([\p{{Han}}]{{2,8}}?(?:{ZONES}))"
    ))
});
static GEO: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:位于|坐落于|落户|地处|迁至|来自|前往|抵达|入驻|辖区|籍贯|所在地|地区|区域|在|到|赴|驻)[: ]*$",
    )
});
static FINANCE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        "^(?:一般公共预算|政府性基金|财政|预算|地区生产总值|GDP|辖区|境内|地区|全市|全省|城投|经济|生产总值|税收|人口|城乡|全区|全县|金融业|常住人口|省内|市内|区内|县内)",
    )
});

fn permitted(text: &str, start: usize, end: usize, evidence: Evidence) -> bool {
    let word = &text[start..end];
    let left = &text[..start];
    let right = &text[end..];
    if (word == "建设"
        && ["方案", "工程", "投资", "项目", "用地", "成本", "中"]
            .iter()
            .any(|s| right.starts_with(s)))
        || (word == "和平" && right.starts_with("解决"))
    {
        return false;
    }
    if word == "台湾" && right.starts_with("居民来往大陆通行证") {
        return false;
    }
    if evidence == Evidence::Full && !matches!(word, "城区" | "郊区" | "矿区" | "市中区" | "新城区")
    {
        return true;
    }
    let window = left.char_indices().rev().nth(12).map_or(0, |(i, _)| i);
    if GEO.is_match(&left[window..]) || FINANCE.is_match(right) || left.ends_with("位于中国") {
        return true;
    }
    if matches!(
        word,
        "和平"
            | "长安"
            | "朝阳"
            | "光明"
            | "新华"
            | "建设"
            | "前进"
            | "红旗"
            | "幸福"
            | "中山"
            | "吉林"
            | "海南"
            | "阿里"
            | "大同"
            | "东方"
            | "白山"
            | "普洱"
            | "营口"
            | "安康"
            | "日照"
            | "海口"
            | "长春"
            | "大理"
            | "大庆"
            | "兴安"
            | "延安"
            | "保定"
            | "常德"
            | "城区"
            | "郊区"
            | "矿区"
    ) {
        return false;
    }
    let boundary = |c: char| c.is_alphanumeric();
    !left.ends_with(boundary) && !right.starts_with(boundary)
        || (evidence == Evidence::Short
            && !right.starts_with(['路', '街', '道'])
            && (!left.ends_with(boundary) || !right.starts_with(boundary)))
}

// 只过滤地区候选。右边仍像名称词干时，地点介词也不能单独放行。
fn standalone(text: &str, start: usize, end: usize) -> bool {
    static LINK: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^(?:与|和|及|以及|分别|均|等|的|内|外|是|为|到|至|发布|披露|实现|位于|拥有|生产基地|同比|占比|增长|主要|作为|共计|之外|之内|某)",
        )
    });
    static FRAGMENT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^[ \r\n]{0,3}[\p{Han}A-Za-z0-9]{0,10}(?:公司|集团|银行|分行|支行|证券|营业部|大厦|产业园|路|街|大道|楼层|号|室|医院|学校|大学|协会|研究所|董事|分所|委员会|管理局|人民政府|〔[0-9])",
        )
    });
    let left = &text[..start];
    let right = &text[end..];
    if right.is_empty() {
        return true;
    }
    if right.starts_with("的") && (left.ends_with("位于") || left.ends_with("位于中国")) {
        return true;
    }
    if FRAGMENT.is_match(right) && !right.starts_with(['与', '和', '及', '、']) {
        return false;
    }
    if FINANCE.is_match(right) || LINK.is_match(right) {
        return true;
    }
    if right.starts_with(')')
        && left.ends_with('(')
        && right[1..].trim_start().starts_with(char::is_alphanumeric)
    {
        return false;
    }
    if right.starts_with(char::is_alphanumeric) {
        // 连续行政路径逐级报出，各级都须有完整名称。
        return NAMES
            .0
            .find_overlapping_iter(&right[..right.floor_char_boundary(64.min(right.len()))])
            .any(|m| m.start() == 0 && NAMES.1[m.pattern().as_usize()] == Evidence::Full);
    }
    !right
        .trim_start_matches(' ')
        .starts_with(|c: char| c.is_ascii_alphabetic())
}
pub(super) fn scan(text: &str, hits: &mut Vec<Hit>) {
    let (names, evidence) = &*NAMES;
    for m in names.find_overlapping_iter(text) {
        let end = if let Some(zone) = ZONE.find(&text[m.end()..]) {
            m.end() + zone.end()
        } else if permitted(text, m.start(), m.end(), evidence[m.pattern().as_usize()]) {
            m.end()
        } else {
            continue;
        };
        hits.push(Hit::new(m.start()..end, "region"));
    }
    for cap in NAMED_ZONE.captures_iter(text) {
        let zone = cap.get(1).unwrap();
        // 长句开头的动词不能成为园区前缀。
        let raw = zone.as_str();
        let prefix = ["位于", "地处", "坐落于", "落户", "入驻", "迁至"]
            .into_iter()
            .filter_map(|v| raw.rfind(v).map(|i| i + v.len()))
            .max()
            .unwrap_or(0);
        let name = &raw[prefix..];
        if name.chars().count() < 4 || ZONE.is_match(name) {
            continue;
        }
        if ![
            "建设", "规划", "开发", "设立", "支持", "推进", "新建", "项目",
        ]
        .iter()
        .any(|v| name.starts_with(v))
        {
            hits.push(Hit::new(zone.start() + prefix..zone.end(), "region"));
        }
    }

    let titles: Vec<_> = super::names::TITLES.find_iter(text).collect();
    hits.retain(|h| {
        let i = titles.partition_point(|t| t.end() <= h.start);
        !titles
            .get(i)
            .is_some_and(|t| t.start() <= h.start && h.end <= t.end())
            && standalone(text, h.start, h.end)
    });
}
