//! 财务大写以元为基准，支持到分。按四位一组读写。
use crate::{Error, Result};
use rust_decimal::Decimal;

const DIGITS: [char; 10] = ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'];
const GROUPS: [&str; 4] = ["", "万", "亿", "万亿"];

fn digit(ch: char) -> Result<u32> {
    DIGITS
        .iter()
        .position(|&d| d == ch)
        .map(|i| i as u32)
        .ok_or(Error::Amount)
}

fn group(s: &str) -> Result<u32> {
    let mut total = 0;
    let mut last = 10000;
    let mut pending = None;
    for ch in s.chars() {
        let unit = match ch {
            '仟' => 1000,
            '佰' => 100,
            '拾' => 10,
            '零' if pending.is_none() => continue,
            _ if pending.is_none() => {
                pending = Some(digit(ch)?);
                continue;
            }
            _ => return Err(Error::Amount),
        };
        if unit >= last {
            return Err(Error::Amount);
        }
        let coefficient = match pending.take() {
            Some(d) => d,
            None if total == 0 && unit == 10 => 1,
            _ => return Err(Error::Amount),
        };
        total += coefficient * unit;
        last = unit;
    }
    Ok(total + pending.unwrap_or_default())
}

pub(super) fn parse(raw: &str) -> Result<Decimal> {
    let text = raw
        .replace(['圆', '圓'], "元")
        .replace('萬', "万")
        .replace('億', "亿")
        .replace('貳', "贰")
        .replace('陸', "陆")
        .replace('〇', "零");
    let (mut head, tail) = text.split_once('元').unwrap_or(("零", &text));
    if head.is_empty() {
        return Err(Error::Amount);
    }
    let mut value = Decimal::ZERO;
    for i in (1..=3).rev() {
        if let Some((part, rest)) = head.split_once(GROUPS[i]) {
            let n = group(part)?;
            if n == 0 {
                return Err(Error::Amount);
            }
            value += Decimal::from(n) * Decimal::from(10000u64.pow(i as u32));
            head = rest;
        }
    }
    value += Decimal::from(group(head)?);
    let tail = tail.strip_suffix(['整', '正']).unwrap_or(tail);
    let mut cents = 0;
    let mut last = 100;
    let mut chars = tail.chars();
    while let Some(ch) = chars.next() {
        if ch == '零' && chars.as_str().starts_with(DIGITS) {
            continue;
        }
        let unit = match chars.next() {
            Some('角') => 10,
            Some('分') => 1,
            _ => return Err(Error::Amount),
        };
        if unit >= last {
            return Err(Error::Amount);
        }
        cents += digit(ch)? * unit;
        last = unit;
    }
    value += Decimal::new(i64::from(cents), 2);
    value.rescale(2);
    Ok(value)
}

pub(super) fn render(value: Decimal) -> Result<String> {
    let mut amount = value.abs();
    amount.rescale(2);
    if amount != value.abs() || amount.scale() != 2 {
        return Err(Error::Amount);
    }
    let cents = amount.mantissa();
    let mut whole = cents / 100;
    let mut parts = [0; 4];
    for part in &mut parts {
        *part = (whole % 10000) as usize;
        whole /= 10000;
    }
    if whole != 0 {
        return Err(Error::Amount);
    }
    let mut s = String::new();
    let mut zero = false;
    for i in (0..4).rev() {
        if parts[i] == 0 {
            zero = !s.is_empty();
            continue;
        }
        for (place, suffix) in [(1000, "仟"), (100, "佰"), (10, "拾"), (1, "")] {
            let n = parts[i] / place % 10;
            if n == 0 {
                zero = !s.is_empty();
                continue;
            }
            if zero {
                s.push('零');
            }
            zero = false;
            s.push(DIGITS[n]);
            s.push_str(suffix);
        }
        s.push_str(GROUPS[i]);
        zero = false;
    }
    if s.is_empty() {
        s.push('零');
    }
    s.push('元');
    if cents % 100 == 0 {
        s.push('整');
    } else {
        let jiao = (cents / 10 % 10) as usize;
        let fen = (cents % 10) as usize;
        if jiao != 0 {
            s.push(DIGITS[jiao]);
            s.push('角');
        } else if cents >= 100 {
            s.push('零');
        }
        if fen != 0 {
            s.push(DIGITS[fen]);
            s.push('分');
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2048))]
        #[test]
        fn upper_round_trip(cents in 0..1_000_000_000_000_000_000i64) {
            let x = Decimal::new(cents,2);
            prop_assert_eq!(parse(&render(x).unwrap()).unwrap(),x);
        }
    }
}
