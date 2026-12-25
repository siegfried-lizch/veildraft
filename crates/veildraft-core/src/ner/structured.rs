//! L1 校验码、上下文与联系方式。
use super::{Hit, pattern};
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn valid_date(s: &[u8]) -> bool {
    let number = |part: &[u8]| part.iter().fold(0u32, |n, c| 10 * n + u32::from(c - b'0'));
    let y = number(&s[..4]);
    let m = number(&s[4..6]);
    let d = number(&s[6..]);
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let last = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    y != 0 && (1..=last).contains(&d)
}

pub(super) fn valid_id(s: &[u8]) -> bool {
    const WEIGHTS: [usize; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    if s.len() != 18 || !s[..17].iter().all(u8::is_ascii_digit) || !valid_date(&s[6..14]) {
        return false;
    }
    let sum: usize = s
        .iter()
        .zip(WEIGHTS)
        .map(|(c, w)| usize::from(c - b'0') * w)
        .sum();
    b"10X98765432"[sum % 11] == s[17].to_ascii_uppercase()
}

pub(super) fn valid_uscc(s: &[u8]) -> bool {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKLMNPQRTUWXY";
    const WEIGHTS: [usize; 17] = [
        1, 3, 9, 27, 19, 26, 16, 17, 20, 29, 25, 13, 8, 24, 10, 30, 28,
    ];
    if s.len() != 18 || s.iter().all(|c| *c == s[0]) || !s[2..8].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let mut sum = 0;
    for (c, w) in s.iter().zip(WEIGHTS) {
        let Some(value) = ALPHABET.iter().position(|&a| a == c.to_ascii_uppercase()) else {
            return false;
        };
        sum += value * w;
    }
    ALPHABET[(31 - sum % 31) % 31] == s[17].to_ascii_uppercase()
}

pub(super) fn luhn(s: &[u8]) -> bool {
    if !(13..=19).contains(&s.len())
        || !s.iter().all(u8::is_ascii_digit)
        || s.iter().all(|&c| c == s[0])
    {
        return false;
    }
    let sum: usize = s
        .iter()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let d = usize::from(c - b'0');
            if i % 2 == 0 {
                d
            } else {
                (2 * d) / 10 + (2 * d) % 10
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| pattern("[a-zA-Z0-9]+"));
static ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?:对公|收款|付款|结算|银行|开户|基本)(?:银行)?[账帐](?:号|户号?)[: \t]*$")
});
static SERIAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?:流水号|订单号|(?:合同|协议)(?:编号|号码?)(?:为|是)?|交易编号|订单编号)[: \t]*$")
});
static CONTACT: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    vec![
        (
            "tel",
            pattern(r"\+86[ -](?:0?[1-9][0-9]{1,2})[ -][0-9]{3,4}[ -]?[0-9]{4}(?-u:\b)"),
        ),
        ("tel", pattern(r"(?-u:\b)0[0-9]{2,3}-[0-9]{7,8}(?-u:\b)")),
        (
            "email",
            pattern(r"[A-Za-z0-9_.%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+"),
        ),
        (
            "case",
            // 法〔2015〕137号及配套代字表。兼容旧案的庭别和“字第”，
            // 限定类型代字，避免把年份加普通公文号当成案号。全角由 L0 折叠。
            pattern(concat!(
                r"\([ \t]*[0-9]{4}[ \t]*\)[ \t]*(?:\p{Han}{1,3}[ \t]*[0-9]{0,5}[ \t]*",
                r"(?:刑(?:辖|初|终|监|申|抗|再|没|核|医[解复监]?|止[调核]?|更[监备]?|他)",
                r"|民(?:辖[终监]?|初|终|监|申|抗|再|撤|特监?|催|督监?|破|算|他)",
                r"|行(?:辖终?|初|终|监|申|抗|再|审复?|他|赔(?:初|终|监|申|抗|再))",
                r"|赔(?:辖终?|他)|法赔|委赔[监提再]?|司救[刑民行赔执访他]",
                r"|认[台港澳复他]|请[台港澳][送调]|[台港澳]请[送调]|[请助]移[管赃]",
                r"|协外认|协他|[协请]外[送调移引]|司惩复?|财保|行保复?|证保",
                r"|执[恢保异复监协他]?|破申?|强清申?|诉前调|民诉前调|民保令",
                r"|知(?:民|行)(?:初|终|申|再)|[民刑行][一二三四五六七八九十][初终申再]",
                r"|民提|刑提|行提|民抗提|民再申|民监申|行再申|民申复|民裁|经[初终再])",
                r"[ \t]*(?:字[ \t]*)?(?:第[ \t]*)?",
                // 旧式最高院案号可省法院代字，此时强制要求“字第”。
                r"|[民刑行经][一二三四五六七八九十]?[初终提申抗再][ \t]*字[ \t]*第[ \t]*)",
                r"[0-9]+[ \t]*号",
            )),
        ),
    ]
});

fn structured(token: &str, before: &str) -> Option<&'static str> {
    let s = token.as_bytes();
    let digits = s.iter().all(u8::is_ascii_digit);
    let before = &before[before.ceil_char_boundary(before.len().saturating_sub(128))..];
    if digits && (8..=32).contains(&s.len()) && ACCOUNT.is_match(before) {
        Some("account")
    } else if valid_id(s) {
        Some("id")
    } else if valid_uscc(s) {
        Some("uscc")
    } else if digits && s.len() == 11 && s[0] == b'1' && (b'3'..=b'9').contains(&s[1]) {
        Some("mobile")
    } else if luhn(s) && !SERIAL.is_match(before) {
        Some("card")
    } else {
        None
    }
}

pub(super) fn scan(text: &str, hits: &mut Vec<Hit>) {
    super::security::scan(text, hits);
    for m in TOKEN.find_iter(text) {
        if let Some(kind) = structured(m.as_str(), &text[..m.start()]) {
            hits.push(Hit::new(m.range(), kind));
        }
    }
    // 复制文档可能在编号内部插入不可见分隔符。沿用原校验规则，保留
    // 原始区间供精确还原，不拼接不同列、换行或普通空格两侧的数字。
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"[a-zA-Z0-9]+(?:[\u{200b}-\u{200f}\u{2060}\u{feff}\u{ad}]+[a-zA-Z0-9]+)+")
    });
    if text
        .chars()
        .any(|c| !c.is_whitespace() && crate::model::ignored(c))
    {
        for m in SPLIT.find_iter(text) {
            let token: String = m.as_str().chars().filter(char::is_ascii).take(33).collect();
            if let Some(kind) = structured(&token, &text[..m.start()]) {
                hits.push(Hit::new(m.range(), kind));
            }
        }
    }
    // 同跨度优先保留身份证、统一社会信用代码等已有校验结果。
    documents(text, hits);
    for (kind, re) in CONTACT.iter() {
        hits.extend(re.find_iter(text).map(|m| Hit::new(m.range(), kind)));
    }
}

// 证件种类和号码格式必须配对，只取紧跟字段的完整编号。
static DOCUMENT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?:(?<contract>合 *同|协 *议) *(?:编 *号|号 *码?)|",
        r"(?:(?<passport>护照)|(?<hk>港澳居民来往内地通行证|回乡证)|台湾居民来往大陆通行证|台胞证)",
        r"(?:编号|号码?|证件号码?)?) *(?:为|是)?[: \t]*(?:\r?\n *)?(?<value>(?:\[[0-9]{4}\]|〔[0-9]{4}〕|【[0-9]{4}】)?[A-Za-z0-9_/-]+(?:\.[A-Za-z0-9_/-]+)*)",
    ))
});
static PASSPORT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:[EGDSP][0-9]{8}|E[A-HJ-NP-Z][0-9]{7})$"));
static HK: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[HM][0-9]{8}(?:[0-9]{2})?$"));
static CONTRACT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:\[[0-9]{4}\]|〔[0-9]{4}〕|【[0-9]{4}】)?[A-Za-z0-9]+(?:[._/-][A-Za-z0-9]+)*$")
});

fn documents(text: &str, hits: &mut Vec<Hit>) {
    static CREDIT: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:签订的|合同|协议)编号(?:为|是)?[: ]*(\p{Han}{1,12}(?:综授|授信|借字|贷字|保字|字第) *[0-9]{4,16}(?:-[0-9]{1,6})? *号)",
        )
    });
    static DATE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^[0-9]{4}[-./][0-9]{1,2}[-./][0-9]{1,2}$"));
    for c in CREDIT.captures_iter(text) {
        hits.push(Hit::new(c.get(1).unwrap().range(), "contract"));
    }
    for c in DOCUMENT.captures_iter(text) {
        let m = c.name("value").unwrap();
        let value = m.as_str();
        let kind = if c.name("contract").is_some() {
            if !(5..=48).contains(&value.len())
                || value.bytes().filter(u8::is_ascii_digit).count() < 3
                || !CONTRACT.is_match(value)
                || DATE.is_match(value)
                || text[m.end()..].starts_with(['%', '元', '条', '款', '万', '亿'])
                || (value.contains('.') && !value.bytes().any(|b| b.is_ascii_alphabetic()))
            {
                continue;
            }
            "contract"
        } else if c.name("passport").is_some() {
            if !PASSPORT.is_match(value) {
                continue;
            }
            "passport"
        } else {
            let valid = if c.name("hk").is_some() {
                HK.is_match(value)
            } else {
                value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit())
            };
            if !valid {
                continue;
            }
            "permit"
        };
        hits.push(Hit::new(m.range(), kind));
    }
}
