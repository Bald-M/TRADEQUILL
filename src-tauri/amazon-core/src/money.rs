//! 带币种的定点金额。人民币和美元互换只按参数快照里生效的汇率换算，并在明细里记录用的哪条汇率。

use std::fmt;

use rust_decimal::Decimal;

use crate::calc::{Breakdown, BreakdownLine, Calculation};
use crate::error::CoreError;
use crate::params::{ParamKey, ParamSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Currency {
    Cny,
    Usd,
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cny => "CNY",
            Self::Usd => "USD",
        })
    }
}

/// 金额：定点小数加币种。不同币种不能直接相加减。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money {
    pub amount: Decimal,
    pub currency: Currency,
}

impl Money {
    pub fn new(amount: Decimal, currency: Currency) -> Self {
        Self { amount, currency }
    }

    pub fn checked_add(self, other: Self) -> Result<Self, CoreError> {
        self.same_currency(other)?;
        Ok(Self::new(self.amount + other.amount, self.currency))
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, CoreError> {
        self.same_currency(other)?;
        Ok(Self::new(self.amount - other.amount, self.currency))
    }

    pub fn times(self, factor: Decimal) -> Self {
        Self::new(self.amount * factor, self.currency)
    }

    fn same_currency(self, other: Self) -> Result<(), CoreError> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(CoreError::CurrencyMismatch {
                left: self.currency,
                right: other.currency,
            })
        }
    }
}

/// 汇率参数所在的参数表。
pub const EXCHANGE_RATE_TABLE: &str = "exchange_rate";

/// 美元兑人民币汇率的参数键，值为 1 USD 兑多少 CNY。
pub fn exchange_rate_key() -> ParamKey {
    ParamKey::new(EXCHANGE_RATE_TABLE, "USD_CNY")
}

/// 按快照日期生效的汇率换算币种；同币种原样返回，明细为空。
pub fn convert_money(
    money: Money,
    target: Currency,
    params: &ParamSnapshot,
) -> Result<Calculation<Money>, CoreError> {
    let mut breakdown = Breakdown {
        as_of: params.as_of(),
        lines: Vec::new(),
    };
    if money.currency == target {
        return Ok(Calculation {
            result: money,
            breakdown,
        });
    }

    let key = exchange_rate_key();
    let (rate, reference) = params.number(&key)?;
    if rate <= Decimal::ZERO {
        return Err(CoreError::InvalidParamValue {
            key,
            reason: format!("汇率必须为正，实际为 {rate}"),
        });
    }
    let amount = match (money.currency, target) {
        (Currency::Usd, Currency::Cny) => money.amount * rate,
        (Currency::Cny, Currency::Usd) => money.amount / rate,
        _ => unreachable!("同币种已提前返回"),
    };
    let result = Money::new(amount, target);
    breakdown.lines.push(BreakdownLine {
        item: "汇率".into(),
        value: rate,
        unit: "CNY/USD".into(),
        params: vec![reference.clone()],
    });
    breakdown.lines.push(BreakdownLine {
        item: format!("{} {} 换算为 {}", money.amount, money.currency, target),
        value: amount,
        unit: target.to_string(),
        params: vec![reference],
    });
    Ok(Calculation { result, breakdown })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::tests::date;
    use crate::params::{ParamRecord, ParamSource, ParamStatus, ParamValue};

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn rate(id: &str, value: &str, from: &str, to: Option<&str>) -> ParamRecord {
        ParamRecord {
            id: id.into(),
            version: 1,
            key: exchange_rate_key(),
            value: ParamValue::Number(d(value)),
            effective_from: date(from),
            effective_to: to.map(date),
            status: ParamStatus::Active,
            source: ParamSource {
                document: None,
                entered_by: "录入人".into(),
                confirmed_by: Some("确认人".into()),
                confirmed_at: None,
            },
        }
    }

    #[test]
    fn money_arithmetic_requires_same_currency() {
        let usd = Money::new(d("1.50"), Currency::Usd);
        let cny = Money::new(d("10"), Currency::Cny);
        assert_eq!(
            usd.checked_add(usd),
            Ok(Money::new(d("3.00"), Currency::Usd))
        );
        assert_eq!(usd.checked_sub(usd).unwrap().amount, d("0"));
        assert_eq!(usd.times(d("3")).amount, d("4.50"));
        assert_eq!(
            usd.checked_add(cny),
            Err(CoreError::CurrencyMismatch {
                left: Currency::Usd,
                right: Currency::Cny,
            })
        );
    }

    #[test]
    fn decimal_avoids_float_drift() {
        let a = Money::new(d("0.1"), Currency::Usd);
        let b = Money::new(d("0.2"), Currency::Usd);
        assert_eq!(a.checked_add(b).unwrap().amount, d("0.3"));
    }

    #[test]
    fn converts_with_rate_effective_on_snapshot_date() {
        let records = vec![
            rate("h1", "7.10", "2026-01-01", Some("2026-07-01")),
            rate("h2", "7.25", "2026-07-01", None),
        ];
        let usd = Money::new(d("10"), Currency::Usd);

        let first = ParamSnapshot::resolve(&records, date("2026-06-30"));
        let converted = convert_money(usd, Currency::Cny, &first).unwrap();
        assert_eq!(converted.result, Money::new(d("71.00"), Currency::Cny));
        assert_eq!(converted.breakdown.as_of, date("2026-06-30"));
        assert!(converted
            .breakdown
            .lines
            .iter()
            .all(|line| line.params.len() == 1 && line.params[0].id == "h1"));

        let second = ParamSnapshot::resolve(&records, date("2026-07-01"));
        let converted = convert_money(usd, Currency::Cny, &second).unwrap();
        assert_eq!(converted.result.amount, d("72.50"));
        assert_eq!(converted.breakdown.lines[0].params[0].id, "h2");

        let back = convert_money(converted.result, Currency::Usd, &second).unwrap();
        assert_eq!(back.result, Money::new(d("10"), Currency::Usd));
    }

    #[test]
    fn same_currency_needs_no_rate() {
        let snapshot = ParamSnapshot::resolve(&[], date("2026-01-01"));
        let cny = Money::new(d("5"), Currency::Cny);
        let same = convert_money(cny, Currency::Cny, &snapshot).unwrap();
        assert_eq!(same.result, cny);
        assert!(same.breakdown.lines.is_empty());
    }

    #[test]
    fn missing_expired_or_invalid_rate_is_an_error() {
        let usd = Money::new(d("1"), Currency::Usd);
        let empty = ParamSnapshot::resolve(&[], date("2026-01-01"));
        assert!(matches!(
            convert_money(usd, Currency::Cny, &empty),
            Err(CoreError::MissingParam { .. })
        ));

        let expired = [rate("h1", "7.1", "2026-01-01", Some("2026-02-01"))];
        let later = ParamSnapshot::resolve(&expired, date("2026-03-01"));
        assert!(matches!(
            convert_money(usd, Currency::Cny, &later),
            Err(CoreError::ExpiredParam { .. })
        ));

        let zero = [rate("h1", "0", "2026-01-01", None)];
        let snapshot = ParamSnapshot::resolve(&zero, date("2026-01-01"));
        assert!(matches!(
            convert_money(usd, Currency::Cny, &snapshot),
            Err(CoreError::InvalidParamValue { .. })
        ));
    }
}
