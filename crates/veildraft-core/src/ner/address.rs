//! 只在带字段的具体处所、或带行政区划的门牌上报地址。输入已由 L0 折叠全角。
use super::{Hit, pattern};
use regex::Regex;
use std::sync::LazyLock;

static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:注册地址|经营地址|生产经营地|办公地址|联系地址|通讯地址|通信地址|送达地址|住所地?|营业场所|房产坐落|坐落于|位于)(?:变更为|位于|为|在|于)?[ :;\t]*",
    )
});
// 独立门牌从分隔符或地点介词之后开始。先取到第一级区划，再排除区划前的引导语。
static LEAD: LazyLock<Regex> = LazyLock::new(|| pattern("寄往|发往|前往|地处|坐落在|在|到|至|从"));
static REGION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"[一-龥]{1,12}?(?:自治区|特别行政区|[省市区县])"));
const NUMBER: &str = concat!(
    r"(?: */? *附?[甲乙丙丁A-Za-z0-9一二三四五六七八九十百零〇之-]{1,10} *",
    r"(?:号楼|号院|号|单元|幢|栋|座|楼|室|层|弄|区|巷|门))+",
);
static DOOR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"^[一-龥0-9A-Za-z]{{1,40}}?(?:大道|路|街|道|巷|弄|胡同|园区|广场|大厦|小区|园|村|苑|里|湾|中心)(?:[东南西北中]段|[东西南北]区)?{NUMBER}",
    ))
});
static UNIT: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("^{NUMBER}")));
static ROOM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9]{2,5}(?:室|$|\b)"));
// 缺门牌号时只接受字段内的命名处所，不能以省、市、区、县或街道办事处收尾。
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^ *[一-龥0-9A-Za-z]{2,40}?(?:小区|花园|大厦|广场|工业园区|产业园区|产业园|金融中心|科技园|公寓|村(?:[一二三四五六七八九十0-9]+组)?)",
    )
});

fn door(s: &str) -> Option<usize> {
    static DIRECTION: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^[一-龥]{1,30}(?: *[0-9]+ *)?(?:大道|路|街)(?:以(?:\r?\n)?[东西南北]|[东西南北]侧)(?:、[一-龥]{1,12}(?: *[0-9]+ *)?(?:大道|路|街)(?:以[东西南北]|[东西南北]侧))?",
        )
    });
    if let Some(m) = DIRECTION.find(s) {
        return Some(m.end());
    }
    static FLOORS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^[一-龥0-9A-Za-z]{2,40}(?:大厦|广场|中心)[一二三四五六七八九十0-9]{1,3}\r?\n[一二三四五六七八九十0-9]{1,3}层(?:/[一二三四五六七八九十0-9]{1,4}层)*",
        )
    });
    if let Some(m) = FLOORS.find(s) {
        return Some(m.end());
    }
    let mut end = DOOR.find(s)?.end();
    // 道路门牌后还可能跟有楼名与房号。
    let more = s[end..].strip_prefix('\n').unwrap_or(&s[end..]);
    if let Some(place) = PLACE.find(more)
        && let Some(n) = UNIT.find(&more[place.end()..])
    {
        end = s.len() - more.len() + place.end() + n.end();
    }
    if s[..end].ends_with("单元")
        && let Some(room) = ROOM.find(&s[end..])
    {
        end += room.end();
    }
    let tail = &s[end..];
    (!["公告", "文件", "令"].iter().any(|w| tail.starts_with(w))).then_some(end)
}

pub(super) fn scan(text: &str, hits: &mut Vec<Hit>) {
    for field in FIELD.find_iter(text) {
        let start = field.end();
        let rest = &text[start..];
        if let Some(len) = door(rest).or_else(|| {
            PLACE
                .find(rest)
                .filter(|m| !m.as_str().ends_with("工业园区") && !m.as_str().ends_with("产业园区"))
                .filter(|m| {
                    !["改造", "建设", "项目", "扩建", "工程"]
                        .iter()
                        .any(|w| rest[m.end()..].starts_with(w))
                })
                .map(|m| m.end())
        }) {
            hits.push(Hit::new(start..start + len, "address"));
        }
    }
    for region in REGION.find_iter(text) {
        if FIELD.is_match(region.as_str()) {
            continue;
        }
        let lead = LEAD.find_iter(region.as_str()).last();
        if lead.is_none() && text[..region.start()].ends_with(char::is_alphanumeric) {
            continue;
        }
        let mut start = region.start() + lead.map_or(0, |m| m.end());
        if text[start..].starts_with("中国") {
            start += "中国".len();
        }
        if (2..=8).contains(&text[start..region.end()].chars().count())
            && let Some(len) = door(&text[region.end()..])
        {
            hits.push(Hit::new(start..region.end() + len, "address"));
        }
    }
}
