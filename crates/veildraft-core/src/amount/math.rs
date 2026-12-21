//! 先在显示的最小单位上运算，避免 Decimal 自动降精度或除法二次舍入。
use crate::{Error, Result};
use rust_decimal::Decimal;

fn decimal(mantissa: i128, scale: u32) -> Result<Decimal> {
    Decimal::try_from_i128_with_scale(mantissa, scale).map_err(|_| Error::Amount)
}

/// 将小数点向右移动，超出 Decimal 范围时拒绝导出。
pub(super) fn shift(value: Decimal, places: u32) -> Result<Decimal> {
    let extra = places.saturating_sub(value.scale());
    let n = value
        .mantissa()
        .checked_mul(10_i128.pow(extra))
        .ok_or(Error::Amount)?;
    decimal(n, value.scale().saturating_sub(places))
}

fn rounded_ratio(value: Decimal, numerator: Decimal, denominator: Decimal) -> Result<Decimal> {
    let units = decimal(value.mantissa(), 0)?;
    let product = units.checked_mul(numerator).ok_or(Error::Amount)?;
    // 整数乘法和取余均须精确；截去余数后才做整除，半数远离零。
    let rem = product.checked_rem(denominator).ok_or(Error::Amount)?;
    let mut result = product
        .checked_sub(rem)
        .and_then(|n| n.checked_div(denominator))
        .ok_or(Error::Amount)?;
    if rem.abs() * Decimal::TWO >= denominator {
        result = result
            .checked_add(if rem.is_sign_negative() {
                Decimal::NEGATIVE_ONE
            } else {
                Decimal::ONE
            })
            .ok_or(Error::Amount)?;
    }
    decimal(result.trunc().mantissa(), value.scale())
}

pub(super) fn convert(value: Decimal, k: Decimal, inverse: bool) -> Result<Decimal> {
    // 项目产生的系数恰有六位小数。历史系数允许尾零差异。
    let factor = k.normalize();
    if factor.scale() > 6
        || !(Decimal::new(113, 2)..=Decimal::new(189, 2)).contains(&factor)
        || factor == Decimal::new(15, 1)
    {
        return Err(Error::Invalid);
    }
    let n = decimal(factor.mantissa(), 0)?;
    let d = Decimal::from(10u32.pow(factor.scale()));
    if inverse {
        rounded_ratio(value, d, n)
    } else {
        let scaled = rounded_ratio(value, n, d)?;
        if rounded_ratio(scaled, d, n)? != value {
            return Err(Error::Amount);
        }
        Ok(scaled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rust_decimal::RoundingStrategy::MidpointAwayFromZero;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(10000))]
        #[test]
        fn reversible(m in any::<i64>(), q in 0..=18u32, f in 1130000..=1890000i64) {
            prop_assume!(f != 1500000);
            let x = Decimal::new(m, q);
            let k = Decimal::new(f,6);
            let y = convert(x,k,false).unwrap();
            prop_assert_eq!(y, (x*k).round_dp_with_strategy(q,MidpointAwayFromZero));
            prop_assert_eq!(y.scale(),q);
            prop_assert_eq!(convert(y,k,true).unwrap(),x);
            prop_assert_eq!((y/k).round_dp_with_strategy(q,MidpointAwayFromZero), x);
        }
    }

    #[test]
    fn boundaries() {
        for f in [1130000, 1499999, 1500001, 1890000] {
            for q in [0, 2, 28] {
                for m in [-50, 0, 50] {
                    let x = Decimal::new(m, q);
                    let k = Decimal::new(f, 6);
                    assert_eq!(convert(convert(x, k, false).unwrap(), k, true).unwrap(), x);
                }
            }
        }
        assert!(convert(Decimal::MAX, Decimal::new(189, 2), false).is_err());
        assert!(convert(Decimal::ONE, Decimal::new(15, 1), true).is_err());
    }
}
