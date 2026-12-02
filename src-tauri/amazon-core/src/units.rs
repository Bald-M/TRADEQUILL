//! 单位换算。内部统一用 cm / g 存储，按需换成 in / lb / oz；换算常量只在这里定义。

use rust_decimal::Decimal;

use crate::error::CoreError;

/// 1 in = 2.54 cm。
pub const CM_PER_INCH: Decimal = Decimal::from_parts(254, 0, 0, false, 2);
/// 1 lb = 453.592 g。
pub const G_PER_POUND: Decimal = Decimal::from_parts(453_592, 0, 0, false, 3);
/// 1 oz = 28.3495 g。
pub const G_PER_OUNCE: Decimal = Decimal::from_parts(283_495, 0, 0, false, 4);
/// 1 kg = 1000 g。
pub const G_PER_KG: Decimal = Decimal::from_parts(1000, 0, 0, false, 0);
/// FBA 体积重：in³ ÷ 139 = lb。
pub const FBA_DIM_DIVISOR_IN3_PER_LB: Decimal = Decimal::from_parts(139, 0, 0, false, 0);

/// 长度，内部以 cm 存储。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Length {
    cm: Decimal,
}

impl Length {
    pub fn from_cm(cm: Decimal) -> Self {
        Self { cm }
    }

    pub fn from_inches(inches: Decimal) -> Self {
        Self {
            cm: inches * CM_PER_INCH,
        }
    }

    pub fn cm(self) -> Decimal {
        self.cm
    }

    pub fn inches(self) -> Decimal {
        self.cm / CM_PER_INCH
    }
}

/// 重量，内部以 g 存储。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Weight {
    g: Decimal,
}

impl Weight {
    pub fn from_g(g: Decimal) -> Self {
        Self { g }
    }

    pub fn from_kg(kg: Decimal) -> Self {
        Self { g: kg * G_PER_KG }
    }

    pub fn from_pounds(pounds: Decimal) -> Self {
        Self {
            g: pounds * G_PER_POUND,
        }
    }

    pub fn from_ounces(ounces: Decimal) -> Self {
        Self {
            g: ounces * G_PER_OUNCE,
        }
    }

    pub fn g(self) -> Decimal {
        self.g
    }

    pub fn kg(self) -> Decimal {
        self.g / G_PER_KG
    }

    pub fn pounds(self) -> Decimal {
        self.g / G_PER_POUND
    }

    pub fn ounces(self) -> Decimal {
        self.g / G_PER_OUNCE
    }
}

/// 包装尺寸（长、宽、高）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimensions {
    pub length: Length,
    pub width: Length,
    pub height: Length,
}

impl Dimensions {
    pub fn volume_cm3(self) -> Decimal {
        self.length.cm() * self.width.cm() * self.height.cm()
    }

    pub fn volume_in3(self) -> Decimal {
        self.length.inches() * self.width.inches() * self.height.inches()
    }

    /// FBA 体积重：in³ ÷ 139，单位 lb。
    pub fn fba_dimensional_weight(self) -> Weight {
        Weight::from_pounds(self.volume_in3() / FBA_DIM_DIVISOR_IN3_PER_LB)
    }

    /// 头程体积重：cm³ ÷ 渠道除数，单位 kg；不计抛的渠道返回 `None`。
    pub fn freight_volumetric_weight(self, divisor: FreightDivisor) -> Option<Weight> {
        match divisor {
            FreightDivisor::Cm3PerKg(d) => Some(Weight::from_kg(self.volume_cm3() / d)),
            FreightDivisor::NotVolumetric => None,
        }
    }
}

/// 头程渠道的体积重除数，来自报价记录（常见 5000 / 6000 / 7000，或不计抛），不写死。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreightDivisor {
    Cm3PerKg(Decimal),
    NotVolumetric,
}

impl FreightDivisor {
    /// 按报价记录里的除数建立；除数必须为正。
    pub fn cm3_per_kg(divisor: Decimal) -> Result<Self, CoreError> {
        if divisor <= Decimal::ZERO {
            return Err(CoreError::InvalidFreightDivisor(divisor));
        }
        Ok(Self::Cm3PerKg(divisor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn constants_match_spec() {
        assert_eq!(CM_PER_INCH, d("2.54"));
        assert_eq!(G_PER_POUND, d("453.592"));
        assert_eq!(G_PER_OUNCE, d("28.3495"));
        assert_eq!(FBA_DIM_DIVISOR_IN3_PER_LB, d("139"));
    }

    #[test]
    fn length_round_trips() {
        assert_eq!(Length::from_inches(d("1")).cm(), d("2.54"));
        assert_eq!(Length::from_inches(d("12.5")).inches(), d("12.5"));
        let cm = d("30.48");
        assert_eq!(Length::from_cm(cm).inches(), d("12"));
        let odd = d("17.3");
        assert_eq!(
            Length::from_inches(Length::from_cm(odd).inches())
                .cm()
                .round_dp(10),
            odd
        );
    }

    #[test]
    fn weight_round_trips() {
        assert_eq!(Weight::from_pounds(d("1")).g(), d("453.592"));
        assert_eq!(Weight::from_ounces(d("1")).g(), d("28.3495"));
        assert_eq!(Weight::from_kg(d("1.2")).g(), d("1200"));
        assert_eq!(Weight::from_pounds(d("2.75")).pounds(), d("2.75"));
        assert_eq!(Weight::from_ounces(d("5.5")).ounces(), d("5.5"));
        assert_eq!(Weight::from_g(d("750")).kg(), d("0.75"));
        let g = d("123.4");
        assert_eq!(
            Weight::from_pounds(Weight::from_g(g).pounds())
                .g()
                .round_dp(10),
            g
        );
        assert_eq!(
            Weight::from_ounces(Weight::from_g(g).ounces())
                .g()
                .round_dp(10),
            g
        );
    }

    #[test]
    fn fba_dimensional_weight_uses_139() {
        let dims = Dimensions {
            length: Length::from_inches(d("10")),
            width: Length::from_inches(d("8")),
            height: Length::from_inches(d("6")),
        };
        // 480 in³ ÷ 139 = 3.4532... lb
        assert_eq!(
            dims.fba_dimensional_weight().pounds().round_dp(6),
            d("3.453237")
        );
    }

    #[test]
    fn freight_volumetric_weight_uses_quote_divisor() {
        let dims = Dimensions {
            length: Length::from_cm(d("50")),
            width: Length::from_cm(d("40")),
            height: Length::from_cm(d("30")),
        };
        let by = |n: &str| {
            dims.freight_volumetric_weight(FreightDivisor::cm3_per_kg(d(n)).unwrap())
                .unwrap()
                .kg()
        };
        assert_eq!(by("6000"), d("10"));
        assert_eq!(by("5000"), d("12"));
        assert_eq!(by("7000").round_dp(4), d("8.5714"));
        assert_eq!(
            dims.freight_volumetric_weight(FreightDivisor::NotVolumetric),
            None
        );
        assert_eq!(
            FreightDivisor::cm3_per_kg(d("0")),
            Err(CoreError::InvalidFreightDivisor(d("0")))
        );
    }
}
