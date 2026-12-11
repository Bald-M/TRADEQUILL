//! 6.2 竞争硬指标：三口径垄断系数、CPC、Amazon 自营。

use rust_decimal::Decimal;

use super::{invalid, line, non_negative, ratio, rule_number, RuleStatus};
use crate::calc::{Breakdown, Calculation};
use crate::error::CoreError;
use crate::money::{Currency, Money};
use crate::params::ParamSnapshot;

/// 一个口径下前 3 名与前 100 名的销量。
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub top3_units: Decimal,
    pub top100_units: Decimal,
}

/// 垄断系数按 Listing、品牌、卖家三个口径分别算。
#[derive(Debug, Clone, PartialEq)]
pub struct ConcentrationInput {
    pub listing: Share,
    pub brand: Share,
    pub seller: Share,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConcentrationBand {
    /// < 40%：优先
    Preferred,
    /// 40%–50%：可接受
    Acceptable,
    /// 50%–60%（不含 50%）：人工判断自身优势
    Review,
    /// > 60%：默认排除
    Exclude,
}

impl ConcentrationBand {
    fn status(self) -> RuleStatus {
        match self {
            Self::Preferred | Self::Acceptable => RuleStatus::Pass,
            Self::Review => RuleStatus::Review,
            Self::Exclude => RuleStatus::Exclude,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShareResult {
    pub ratio: Decimal,
    pub band: ConcentrationBand,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConcentrationResult {
    pub listing: ShareResult,
    pub brand: ShareResult,
    pub seller: ShareResult,
    /// 三个口径中最严重的结论
    pub status: RuleStatus,
}

pub fn concentration(
    input: &ConcentrationInput,
    params: &ParamSnapshot,
) -> Result<Calculation<ConcentrationResult>, CoreError> {
    let mut refs = Vec::new();
    let preferred_below = rule_number(params, "concentration_preferred_below", &mut refs)?;
    let acceptable_max = rule_number(params, "concentration_acceptable_max", &mut refs)?;
    let review_max = rule_number(params, "concentration_review_max", &mut refs)?;

    let mut lines = Vec::new();
    let mut evaluate = |name: &str, share: &Share| -> Result<ShareResult, CoreError> {
        let field = format!("{name}.top3_units");
        non_negative(&field, share.top3_units)?;
        if share.top3_units > share.top100_units {
            return Err(invalid(&field, "前 3 名销量不能大于前 100 名"));
        }
        let value = ratio(
            &format!("{name}.top100_units"),
            share.top3_units,
            share.top100_units,
        )?;
        let band = if value < preferred_below {
            ConcentrationBand::Preferred
        } else if value <= acceptable_max {
            ConcentrationBand::Acceptable
        } else if value <= review_max {
            ConcentrationBand::Review
        } else {
            ConcentrationBand::Exclude
        };
        lines.push(line(
            &format!("{name}口径垄断系数"),
            value,
            "比例",
            refs.clone(),
        ));
        Ok(ShareResult { ratio: value, band })
    };
    let listing = evaluate("Listing", &input.listing)?;
    let brand = evaluate("品牌", &input.brand)?;
    let seller = evaluate("卖家", &input.seller)?;
    let status = [&listing, &brand, &seller]
        .into_iter()
        .map(|r| r.band.status())
        .max()
        .unwrap_or(RuleStatus::Pass);

    Ok(Calculation {
        result: ConcentrationResult {
            listing,
            brand,
            seller,
            status,
        },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines,
        },
    })
}

/// 精准核心词建议竞价与售价，均为美元。
#[derive(Debug, Clone, PartialEq)]
pub struct CpcInput {
    pub price: Money,
    pub suggested_cpc: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CpcResult {
    /// CPC × 倍数
    pub cpc_multiple: Decimal,
    /// CPC × 倍数 < 售价
    pub within_price: bool,
    /// 售价低于低价线时才适用 CPC 上限
    pub low_price_cap_applies: bool,
    /// 不适用时为 true
    pub within_low_price_cap: bool,
    pub status: RuleStatus,
}

fn require_usd(field: &str, money: Money) -> Result<Decimal, CoreError> {
    if money.currency != Currency::Usd {
        return Err(invalid(
            field,
            format!("需要美元，实际为 {}", money.currency),
        ));
    }
    non_negative(field, money.amount)?;
    Ok(money.amount)
}

pub fn cpc(input: &CpcInput, params: &ParamSnapshot) -> Result<Calculation<CpcResult>, CoreError> {
    let price = require_usd("price", input.price)?;
    let cpc = require_usd("suggested_cpc", input.suggested_cpc)?;
    let mut lines = Vec::new();

    lines.push(line("建议 CPC", cpc, "USD", Vec::new()));
    let mut multiple_refs = Vec::new();
    let multiple = rule_number(params, "cpc_price_multiple", &mut multiple_refs)?;
    let cpc_multiple = cpc * multiple;
    let within_price = cpc_multiple < price;
    lines.push(line("CPC × 倍数", cpc_multiple, "USD", multiple_refs));

    let mut cap_refs = Vec::new();
    let low_price_below = rule_number(params, "cpc_low_price_below_usd", &mut cap_refs)?;
    let low_price_max = rule_number(params, "cpc_low_price_max_usd", &mut cap_refs)?;
    let low_price_cap_applies = price < low_price_below;
    let within_low_price_cap = !low_price_cap_applies || cpc <= low_price_max;
    if low_price_cap_applies {
        lines.push(line("低价品 CPC 上限", low_price_max, "USD", cap_refs));
    }

    let status = if within_price && within_low_price_cap {
        RuleStatus::Pass
    } else {
        RuleStatus::Exclude
    };
    Ok(Calculation {
        result: CpcResult {
            cpc_multiple,
            within_price,
            low_price_cap_applies,
            within_low_price_cap,
            status,
        },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines,
        },
    })
}

/// Top5 里 Amazon 自营的情况。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmazonRetailInput {
    /// Amazon Retail（自营）在 Top5 的个数
    pub retail_in_top5: u32,
    /// Amazon Basics 是否进入头部
    pub amazon_basics_in_head: bool,
    /// VC 卖家占头部位置的个数
    pub vc_in_head: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmazonRetailResult {
    pub status: RuleStatus,
    pub reasons: Vec<String>,
}

pub fn amazon_retail(
    input: &AmazonRetailInput,
    params: &ParamSnapshot,
) -> Result<Calculation<AmazonRetailResult>, CoreError> {
    let mut retail_refs = Vec::new();
    let review_min = rule_number(params, "amazon_retail_review_min", &mut retail_refs)?;
    let exclude_min = rule_number(params, "amazon_retail_exclude_min", &mut retail_refs)?;
    let mut vc_refs = Vec::new();
    let vc_review_min = rule_number(params, "vc_head_review_min", &mut vc_refs)?;

    let retail = Decimal::from(input.retail_in_top5);
    let vc = Decimal::from(input.vc_in_head);
    let mut status = RuleStatus::Pass;
    let mut reasons = Vec::new();
    if retail >= exclude_min {
        status = status.max(RuleStatus::Exclude);
        reasons.push(format!("Amazon 自营在 Top5 有 {retail} 个，默认排除"));
    } else if retail >= review_min {
        status = status.max(RuleStatus::Review);
        reasons.push(format!("Amazon 自营在 Top5 有 {retail} 个，需人工审查"));
    }
    if input.amazon_basics_in_head {
        status = status.max(RuleStatus::Exclude);
        reasons.push("Amazon Basics 进入头部，优先排除".into());
    }
    if vc >= vc_review_min {
        status = status.max(RuleStatus::Review);
        reasons.push(format!("VC 占 {vc} 个头部位置，需人工审查"));
    }

    Ok(Calculation {
        result: AmazonRetailResult { status, reasons },
        breakdown: Breakdown {
            as_of: params.as_of(),
            lines: vec![
                line("Amazon 自营 Top5 个数", retail, "个", retail_refs),
                line("VC 头部个数", vc, "个", vc_refs),
            ],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::ParamValue;
    use crate::selection::tests::{d, snapshot, snapshot_with};

    fn share(top3: &str) -> Share {
        Share {
            top3_units: d(top3),
            top100_units: d("100"),
        }
    }

    fn bands(listing: &str, brand: &str, seller: &str) -> (Vec<ConcentrationBand>, RuleStatus) {
        let input = ConcentrationInput {
            listing: share(listing),
            brand: share(brand),
            seller: share(seller),
        };
        let r = concentration(&input, &snapshot()).unwrap().result;
        (vec![r.listing.band, r.brand.band, r.seller.band], r.status)
    }

    #[test]
    fn concentration_boundaries() {
        use ConcentrationBand::*;
        let one = |v: &str| bands(v, "0", "0").0[0];
        assert_eq!(one("39.99"), Preferred);
        assert_eq!(one("40"), Acceptable);
        assert_eq!(one("50"), Acceptable);
        assert_eq!(one("50.01"), Review);
        assert_eq!(one("60"), Review);
        assert_eq!(one("60.01"), Exclude);
    }

    #[test]
    fn any_dimension_over_limit_excludes() {
        assert_eq!(bands("10", "10", "10").1, RuleStatus::Pass);
        assert_eq!(bands("10", "55", "10").1, RuleStatus::Review);
        assert_eq!(bands("10", "10", "61").1, RuleStatus::Exclude);
        assert_eq!(bands("45", "61", "55").1, RuleStatus::Exclude);
    }

    #[test]
    fn concentration_rejects_bad_shares() {
        let bad = |s: Share| {
            let input = ConcentrationInput {
                listing: s,
                brand: share("1"),
                seller: share("1"),
            };
            concentration(&input, &snapshot())
        };
        assert!(bad(Share {
            top3_units: d("0"),
            top100_units: d("0"),
        })
        .is_err());
        assert!(bad(Share {
            top3_units: d("101"),
            top100_units: d("100"),
        })
        .is_err());
    }

    #[test]
    fn concentration_threshold_is_a_param() {
        let params = snapshot_with("concentration_review_max", ParamValue::Number(d("0.70")));
        let input = ConcentrationInput {
            listing: share("65"),
            brand: share("0"),
            seller: share("0"),
        };
        let calc = concentration(&input, &params).unwrap();
        assert_eq!(calc.result.status, RuleStatus::Review);
        let reference = calc.breakdown.lines[0]
            .params
            .iter()
            .find(|r| r.key.key == "concentration_review_max")
            .unwrap();
        assert_eq!(reference.id, "concentration_review_max.new");
    }

    fn usd(v: &str) -> Money {
        Money::new(d(v), Currency::Usd)
    }

    fn cpc_status(price: &str, bid: &str) -> RuleStatus {
        let input = CpcInput {
            price: usd(price),
            suggested_cpc: usd(bid),
        };
        cpc(&input, &snapshot()).unwrap().result.status
    }

    #[test]
    fn cpc_times_ten_must_be_below_price() {
        assert_eq!(cpc_status("20", "1.99"), RuleStatus::Pass);
        assert_eq!(cpc_status("20", "2.00"), RuleStatus::Exclude);
        assert_eq!(cpc_status("10", "0.99"), RuleStatus::Pass);
        assert_eq!(cpc_status("10", "1.00"), RuleStatus::Exclude);
    }

    #[test]
    fn low_price_cap_takes_stricter_rule() {
        // 售价 $9.99 时 CPC × 10 < 售价已比 $1.20 更严。
        assert_eq!(cpc_status("9.99", "0.99"), RuleStatus::Pass);
        let input = CpcInput {
            price: usd("9.99"),
            suggested_cpc: usd("0.99"),
        };
        let r = cpc(&input, &snapshot()).unwrap().result;
        assert!(r.low_price_cap_applies && r.within_low_price_cap);
        // 把倍数调低后，$1.20 上限成为更严的一条。
        let params = snapshot_with("cpc_price_multiple", ParamValue::Number(d("5")));
        let check = |price: &str, bid: &str| {
            let input = CpcInput {
                price: usd(price),
                suggested_cpc: usd(bid),
            };
            cpc(&input, &params).unwrap().result
        };
        assert_eq!(check("9.99", "1.20").status, RuleStatus::Pass);
        let over = check("9.99", "1.21");
        assert!(over.within_price && !over.within_low_price_cap);
        assert_eq!(over.status, RuleStatus::Exclude);
        // 售价 $10 起不再适用上限。
        let at_ten = check("10", "1.21");
        assert!(!at_ten.low_price_cap_applies);
        assert_eq!(at_ten.status, RuleStatus::Pass);
    }

    #[test]
    fn cpc_requires_usd() {
        let input = CpcInput {
            price: Money::new(d("100"), Currency::Cny),
            suggested_cpc: usd("1"),
        };
        assert!(matches!(
            cpc(&input, &snapshot()),
            Err(CoreError::InvalidInput { .. })
        ));
    }

    fn retail(count: u32, basics: bool, vc: u32) -> RuleStatus {
        let input = AmazonRetailInput {
            retail_in_top5: count,
            amazon_basics_in_head: basics,
            vc_in_head: vc,
        };
        amazon_retail(&input, &snapshot()).unwrap().result.status
    }

    #[test]
    fn amazon_retail_boundaries() {
        assert_eq!(retail(0, false, 0), RuleStatus::Pass);
        assert_eq!(retail(1, false, 0), RuleStatus::Review);
        assert_eq!(retail(2, false, 0), RuleStatus::Exclude);
        assert_eq!(retail(0, true, 0), RuleStatus::Exclude);
        assert_eq!(retail(0, false, 1), RuleStatus::Pass);
        assert_eq!(retail(0, false, 2), RuleStatus::Review);
        assert_eq!(retail(2, false, 2), RuleStatus::Exclude);
    }
}
