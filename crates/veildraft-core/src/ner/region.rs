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

// 这些名称仅约束已勾选地区的扩展匹配，不新增公司候选，也不改变已识别
// 的法人、分支机构或证券的原有类别。两部分都要求正向证据，不吸收任意词干。
pub(super) fn institutions(text: &str) -> Vec<Hit> {
    static LANDMARK: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^\s*(?:[东西南北中前后内外环支新老一二三四五六七八九十0-9]{0,3}(?:路|街|道|巷|弄|桥|村|大街|大道)|城|站|胡同|广场|地铁站|公交站|小区|园区|片区|社区)",
        )
    });
    static END: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            "^(?:(?:交通|理工|工业|农业|科技|工程|师范|医科|中医药|药科|财经|金融|商科|外国语|",
            "航空航天|邮电|建筑|林业|海洋|体育|艺术|音乐|政法|民族|科学技术|电子科技|信息工程|",
            "职业技术|职业|开放|联合|城市|公安|警察|经贸|工商|医|卫生|传媒|教育|电力|大学医|建筑科技|农林|石油|工业技术|经济贸易|工商职业技术)?(?:大学|学院)",
            "|(?:第[一二三四五六七八九十0-9]{1,3})?(?:人民|儿童|妇幼|中心|中医|中医药|口腔|肿瘤|",
            "综合|妇产|眼科|精神卫生|胸科|康复|市立|附属|红十字|协和|同仁|友谊|华山|瑞金|中山|仁济|积水潭|人民解放军总|妇女儿童|口腔专科)?医院|妇幼保健院|中医院",
            "|(?:农村商业|城市商业|农村合作|农商|商业|发展|浦东发展)?银行|农商行|分行|支行)"
        ))
    });
    if ![
        "大学",
        "学院",
        "医院",
        "保健院",
        "银行",
        "商行",
        "分行",
        "支行",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        return vec![];
    }
    let mut guards = vec![];
    for place in NAMES.0.find_overlapping_iter(text) {
        let Some(tail) = END.find(&text[place.end()..]) else {
            continue;
        };
        let end = place.end() + tail.end();
        let after = &text[end..];
        // 路名、地标，以及行政区后直接接的机构类别都不足以证明专名。
        if LANDMARK.is_match(after)
            || (text[place.range()].ends_with(['省', '市', '区', '县'])
                && matches!(tail.as_str(), "大学" | "学院" | "医院" | "银行"))
        {
            continue;
        }
        // “大学生就业”“银行业”“银行卡”本身不构成机构证据。
        if (tail.as_str().ends_with("大学")
            && after.starts_with('生')
            && !after.starts_with("生命科学"))
            || (tail.as_str().ends_with("银行") && after.starts_with(['业', '卡', '间']))
            || (matches!(tail.as_str(), "分行" | "支行")
                && !text[..place.start()].ends_with("银行"))
        {
            continue;
        }
        guards.push(Hit::new(place.start()..end, "public"));
    }
    guards
}
