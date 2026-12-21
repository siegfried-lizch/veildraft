use super::{Amount, Context, Unit, math, upper};
use crate::{Error, Result};
use regex::Regex;
use rust_decimal::Decimal;
use std::sync::LazyLock;

fn pattern(s: &str) -> Regex {
    Regex::new(s).expect("金额规则无效")
}

const MONEY: &str = r"人民币|美元|港元|港币|欧元|日元|英镑|澳元|加元|新台币|美金|(?i:USD|CNY|RMB|HKD|EUR|GBP|JPY|AUD|CAD)|[¥￥$€£]";
const POWER: &str = "万亿|千万|百万|十万|亿|万|千";
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    let digit = "[零〇壹贰貳叁肆伍陆陸柒捌玖]";
    let whole = "[零〇壹贰貳叁肆伍陆陸柒捌玖拾][零〇壹贰貳叁肆伍陆陸柒捌玖拾佰仟万萬亿億]*[元圆圓]";
    let fraction = format!("(?:{digit}角(?:{digit}分)?|[零〇]?{digit}分)");
    let number = r"(?:[0-9]+(?:,[0-9]+)*(?:\.[0-9]+)?|\.[0-9]+)(?:[eE][-+]?[0-9]+)?";
    let compound = r"(?:(?P<yi>亿[0-9]+(?:\.[0-9]+)?)万|(?P<jiao>元[0-9]角(?:[0-9]分)?))";
    let prefix = format!(
        r"(?P<sign>[-+负])?(?:(?P<cur>{MONEY})[ 　]*)?(?P<open>[(（][ 　]*)?(?P<inner>[-+负])?(?:(?P<inside>{MONEY})[ 　]*)?"
    );
    let suffix = format!(
        r"(?P<close>[)）])?(?:[ 　]*(?P<unit>{POWER}))?(?:[ 　]*(?P<end>{MONEY}|元|圆|[%％‰]))?"
    );
    pattern(&format!(
        r"{prefix}(?:(?P<upper>(?:{whole}{fraction}?|{fraction})[整正]?)|(?P<num>{number})(?:{compound}(?P<yuan>元)?|{suffix}))"
    ))
});
// 不允许把不支持的复合写法切成若干笔独立金额。
static PARTIAL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[0-9]+(?:\.[0-9]+)?(?:千|万|亿|角|分|元)"));
static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"单位[ 　]*[:：][ 　]*(?:人民币[ 　]*)?(?P<unit>{POWER})?(?:元|美元|港元|欧元)"
    ))
});
static GROUPED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[0-9]{1,3}(?:,[0-9]{3})+(?:\.[0-9]+)?$"));
static EXCLUDE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:利率|年化|汇率|兑换率|费率|税率|折扣率|增长率|比例|数量|数量合计|数量总计|总数|人数|股数|份数|单号|编号|序号|条款|第|年份|年度|日期|代码|账号|电话|总股本|发行量|销量|库存|面积|重量|单价比|合计数量|股数合计|数量小计|合计件数)[为是约计达共合 :：=]*$",
    )
});
static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:[%％‰]|年|月|日|号|季度|天|时|分[钟鐘]|秒|条|款|章|节|项|股|份|件|人|名|个|只|台|张|本|户|宗|箱|套|家|笔|次|倍|基点|吨|公斤|千克|克|米|平方米|亩|公顷|兆瓦|千瓦时|瓦时|辆|页|手|枚|单|支|批|(?i:bps?|kg\b|km\b))",
    )
});
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:金额|款项|价款|总价|单价|合同价|成交价|价格|应付|应收|实收|合计|总计|小计|收入|营收|支出|利润|成本|费用|余额|资产|负债|净额|本金|利息|付款|支付|赔偿|货款|大写|小写|投资额|销售额|损益|净值|现金流)[为是共计达约合 :：=（(）)\t|]*$",
    )
});
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"[0-9]{4}[-/年][0-9]{1,2}(?:[-/月][0-9]{1,2})?|[0-9]+(?:\.[0-9]+){2,}|[0-9]+:[0-9]+")
});
static CALENDAR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:19|20|21)[0-9]{2}(?:\.(?:0?[1-9]|1[0-2])|(?:0[1-9]|1[0-2])(?:0[1-9]|[12][0-9]|3[01]))$",
    )
});
static PAIR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:[\s（(）):：,，、;；。/]|人民币|金额|为|大写|小写|中文|数字|整|正)*$")
});

fn unit(s: &str) -> Unit {
    match s {
        "千" => Unit::Thousand,
        "万" => Unit::TenThousand,
        "十万" => Unit::HundredThousand,
        "百万" => Unit::Million,
        "千万" => Unit::TenMillion,
        "亿" => Unit::HundredMillion,
        "万亿" => Unit::Trillion,
        _ => Unit::One,
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Capital,
    Par,
    Statutory,
}

impl Anchor {
    fn reason(self) -> &'static str {
        match self {
            Self::Capital => "注册资本属于公开基准",
            Self::Par => "票面金额属于公开基准",
            Self::Statutory => "法定标准属于公开基准",
        }
    }
}

pub(crate) fn anchor_label(label: &str) -> bool {
    anchor(label).is_some()
}

fn anchor(prefix: &str) -> Option<Anchor> {
    if prefix.contains("注册资本") || prefix.contains("注册资金") {
        Some(Anchor::Capital)
    } else if prefix.contains("面值") || prefix.contains("每股面额") {
        Some(Anchor::Par)
    } else if ["法定费率", "法定税率", "法定利率", "法定收费标准"]
        .iter()
        .any(|x| prefix.contains(x))
    {
        Some(Anchor::Statutory)
    } else {
        None
    }
}

pub(crate) fn decimal(s: &str) -> Result<Decimal> {
    if let Some((mantissa, _)) = s.split_once(['E', 'e']) {
        Decimal::from_str_exact(mantissa).map_err(|_| Error::Amount)?;
        Decimal::from_scientific(s).map_err(|_| Error::Amount)
    } else {
        Decimal::from_str_exact(s).map_err(|_| Error::Amount)
    }
}

fn scan_line(
    line: &str,
    base: usize,
    ctx: Context,
    header: Option<Unit>,
    strict: bool,
    out: &mut Vec<Amount>,
) -> Result<()> {
    let mut dates = DATE.find_iter(line).peekable();
    let mut tags = crate::ner::PLACEHOLDER.find_iter(line).peekable();
    let mut prev = 0;
    for c in TOKEN.captures_iter(line) {
        let whole = c.get(0).unwrap();
        let mut range = whole.range();
        let number = c.name("num").or_else(|| c.name("upper")).unwrap();
        let is_upper = c.name("upper").is_some();
        let mut after = &line[range.end..];
        let mut accounting = false;
        if let Some(open) = c.name("open") {
            if c.name("close").is_some() {
                accounting = true;
            } else if after.starts_with([')', '）']) {
                // 带元的括注通常是解释文字，纯数值括号表示会计负数。
                if c.name("end").is_none() && !is_upper {
                    range.end += after.chars().next().unwrap().len_utf8();
                    after = &line[range.end..];
                    accounting = true;
                } else if open.start() == range.start {
                    range.start = open.end();
                }
            } else if open.start() == range.start {
                range.start = open.end();
            }
        } else if let Some(close) = c.name("close") {
            range.end = close.start();
            after = &line[range.end..];
        }
        // 用完整金额区间判交。代号也截断前缀，避免从无编号的实体前继承公开锚点。
        while let Some(tag) = tags.next_if(|m| m.end() <= range.start) {
            prev = prev.max(tag.end());
        }
        if tags.peek().is_some_and(|m| m.start() < range.end) {
            continue;
        }
        let before = &line[prev..whole.start()];
        prev = whole.end();
        while dates.peek().is_some_and(|m| m.end() <= number.start()) {
            dates.next();
        }
        if dates.peek().is_some_and(|m| m.start() < number.end()) {
            continue;
        }
        let before = before
            .rsplit(['，', '。', '；', ';', ',', '！', '？'])
            .next()
            .unwrap_or_default()
            .trim();
        let reason = anchor(before).or_else(|| match ctx {
            Context::ConfirmedColumn { label, .. } => anchor(label),
            _ => None,
        });
        if matches!(ctx, Context::UnselectedColumn) && reason.is_none() {
            continue;
        }
        let yi = c.name("yi");
        let jiao = c.name("jiao");
        let suffix = if jiao.is_some() || c.name("yuan").is_some() {
            "元"
        } else {
            c.name("end").map_or("", |m| m.as_str())
        };
        let rate = matches!(suffix, "%" | "％" | "‰");
        let statutory = matches!(reason, Some(Anchor::Statutory));
        let cur = c
            .name("cur")
            .or_else(|| c.name("inside"))
            .map_or("", |m| m.as_str());
        let power = if yi.is_some() {
            Some(Unit::TenThousand)
        } else {
            c.name("unit").map(|m| unit(m.as_str()))
        };
        let explicit = !cur.is_empty() || !suffix.is_empty() || is_upper;
        if !is_upper
            && (power.is_some() || matches!(suffix, "元" | "圆"))
            && PARTIAL.is_match(after)
        {
            return Err(Error::Amount);
        }
        if is_upper
            && !number.as_str().contains(['元', '圆', '圓'])
            && cur.is_empty()
            && !LABEL.is_match(before)
            && reason.is_none()
        {
            continue;
        }
        let after = after.trim_start_matches([' ', '　']);
        if (!statutory && (rate || (EXCLUDE.is_match(before) && !matches!(suffix, "元" | "圆"))))
            || (!is_upper && suffix.is_empty() && COUNT.is_match(after))
            || before.contains("汇率")
            || before.contains("兑换率")
            || before.ends_with("兑")
            || before.ends_with("兑换")
            || after.starts_with("兑")
            || (!explicit
                && CALENDAR.is_match(number.as_str())
                && !LABEL.is_match(before)
                && !matches!(ctx, Context::ConfirmedColumn { .. }))
            || after.starts_with(['=', '＝'])
            || (before.ends_with(['=', '＝']) && reason.is_none() && !LABEL.is_match(before))
        {
            continue;
        }
        let alone = line[..range.start].trim().is_empty() && line[range.end..].trim().is_empty();
        let column = matches!(ctx, Context::ConfirmedColumn { .. }) && alone;
        let labeled = LABEL.is_match(before);
        let accounting_amount = accounting && number.as_str().contains([',', '.']);
        if let Context::ConfirmedColumn { label, .. } = ctx
            && EXCLUDE.is_match(label.trim())
            && !statutory
        {
            continue;
        }
        let bare_year =
            number.len() == 4 && matches!(number.as_str().parse::<u16>(), Ok(1900..=2199));
        if !explicit
            && reason.is_none()
            && !labeled
            && !column
            && !accounting_amount
            && (!(alone && (header.is_some() || accounting)) || bare_year)
        {
            continue;
        }
        if !explicit
            && (after.starts_with(['.', '/', '-', ':']) || before.ends_with(['.', '/', '-']))
        {
            continue;
        }
        if !is_upper
            && (before.ends_with(['e', 'E'])
                && line[..range.start]
                    .chars()
                    .rev()
                    .nth(1)
                    .is_some_and(|c| c.is_ascii_digit())
                || after.starts_with(['e', 'E'])
                    && after[1..]
                        .trim_start_matches(['+', '-'])
                        .starts_with(|c: char| c.is_ascii_digit()))
        {
            return Err(Error::Amount);
        }
        let effective = power.unwrap_or_else(|| {
            if explicit {
                Unit::One
            } else if let Context::ConfirmedColumn { unit: u, .. } = ctx {
                u
            } else {
                header.unwrap_or(Unit::One)
            }
        });
        let mut value = if is_upper {
            upper::parse(number.as_str())?
        } else {
            let raw = number.as_str();
            if strict && raw.contains(',') && !GROUPED.is_match(raw) {
                return Err(Error::Amount);
            }
            let mut digits = raw.replace(',', "");
            if digits.starts_with('.') {
                digits.insert(0, '0');
            }
            let n = decimal(&digits)?;
            if let Some(y) = yi {
                let rest = decimal(&y.as_str()['亿'.len_utf8()..])?;
                math::shift(n, 4)?.checked_add(rest).ok_or(Error::Amount)?
            } else if let Some(j) = jiao {
                let digits: String = j.as_str().chars().filter(char::is_ascii_digit).collect();
                n.checked_add(decimal(&format!("0.{digits}"))?)
                    .ok_or(Error::Amount)?
            } else {
                n
            }
        };
        let sign = c.name("sign").or_else(|| c.name("inner"));
        if c.name("sign").is_some() && c.name("inner").is_some() {
            return Err(Error::Amount);
        }
        if accounting || sign.is_some_and(|s| s.as_str() != "+") {
            value = -value;
        }
        let end = yi.or(jiao).unwrap_or(number).end();
        let span = number.start() - range.start..end - range.start;
        let raw = &line[range.clone()];
        let currency = if !cur.is_empty() { cur } else { suffix };
        out.push(Amount {
            range: base + range.start..base + range.end,
            original: raw.to_owned(),
            value,
            unit: effective,
            currency: currency.to_owned(),
            upper: is_upper,
            anchor_reason: reason.map(Anchor::reason),
            paired_group: None,
            span,
        });
    }
    Ok(())
}

/// 只读预览。偏移为 UTF-8 字节，value 保留显示单位和小数位。
pub fn detect(input: &str, context: Context) -> Result<Vec<Amount>> {
    scan(input, context, false)
}

pub(super) fn scan(input: &str, context: Context, strict: bool) -> Result<Vec<Amount>> {
    let mut hits = vec![];
    if context.formula(input) {
        return Ok(hits);
    }
    let mut header = None;
    let mut base = 0;
    for line in input.split_inclusive('\n') {
        let text = line.trim_end_matches(['\r', '\n']);
        if let Some(c) = HEADER.captures(text) {
            header = Some(unit(c.name("unit").map_or("", |m| m.as_str())));
        } else if text.trim().is_empty() || text.contains("单位：") || text.contains("单位:") {
            header = None;
        }
        if text.chars().any(|ch| ('０'..='９').contains(&ch)) {
            // 只折叠数字及数字标点，句间中文逗号保留为上下文分隔符。
            let mut folded = String::with_capacity(text.len());
            let mut offsets = vec![];
            for (at, ch) in text.char_indices() {
                offsets.resize(folded.len() + 1, at);
                offsets[folded.len()] = at;
                let mapped = match ch {
                    '０'..='９' | '．' | '－' | '＋' => {
                        char::from_u32(ch as u32 - 0xfee0).unwrap()
                    }
                    '，' if folded.ends_with(|c: char| c.is_ascii_digit())
                        && text[at + ch.len_utf8()..].starts_with(|c: char| {
                            c.is_ascii_digit() || ('０'..='９').contains(&c)
                        }) =>
                    {
                        ','
                    }
                    _ => ch,
                };
                folded.push(mapped);
            }
            offsets.resize(folded.len() + 1, text.len());
            let first = hits.len();
            scan_line(&folded, 0, context, header, strict, &mut hits)?;
            for hit in &mut hits[first..] {
                let start = offsets[hit.range.start];
                let end = offsets[hit.range.end];
                hit.span = offsets[hit.range.start + hit.span.start] - start
                    ..offsets[hit.range.start + hit.span.end] - start;
                hit.range = base + start..base + end;
                hit.original = text[start..end].to_owned();
            }
        } else {
            scan_line(text, base, context, header, strict, &mut hits)?;
        }
        base += line.len();
    }
    let mut group = 0;
    for i in 1..hits.len() {
        let (previous, next) = hits.split_at_mut(i);
        let (a, b) = (&mut previous[i - 1], &mut next[0]);
        if a.upper == b.upper || a.paired_group.is_some() {
            continue;
        }
        let gap = &input[a.range.end..b.range.start];
        if gap.len() > 96 || !PAIR.is_match(gap) {
            continue;
        }
        let arabic = if a.upper { &*b } else { &*a };
        if !["", "人民币", "元", "圆", "¥", "￥", "CNY", "RMB"]
            .contains(&arabic.currency.to_uppercase().as_str())
        {
            continue;
        }
        if math::shift(a.value, a.unit as u32)? != math::shift(b.value, b.unit as u32)? {
            if strict && (gap.contains("大写") || gap.contains("小写")) {
                return Err(Error::Amount);
            }
            continue;
        }
        group += 1;
        a.paired_group = Some(group);
        b.paired_group = Some(group);
        let reason = a.anchor_reason.or(b.anchor_reason);
        a.anchor_reason = reason;
        b.anchor_reason = reason;
    }
    Ok(hits)
}
