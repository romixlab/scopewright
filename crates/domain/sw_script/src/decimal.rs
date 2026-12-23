//! Quantities as decimal numbers: a sum without a float's error, and whole numbers for a device.

use ww_quantity::{DynQuantity, DynUnit, Prefix, float_number, parse_quantity, whole_number};

/// The prefixes a fraction is made whole with, the largest first.
const SMALLER: [Prefix; 4] = [Prefix::Milli, Prefix::Micro, Prefix::Nano, Prefix::Pico];

/// A decimal number: `digits * 10^power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    digits: i128,
    power: i32,
}

impl Decimal {
    /// `quantity` in its unit, exact; `None` for one no decimal holds.
    #[must_use]
    pub fn of(quantity: &DynQuantity) -> Option<Self> {
        let prefix = i32::from(quantity.prefix.si()?.si_pow10()?);
        let number = match quantity.value.to_i128() {
            Some(digits) => Self { digits, power: 0 },
            None => Self::parse(&printed(quantity.value.to_f64()))?,
        };
        Some(Self { power: number.power + prefix, ..number })
    }

    /// A number as Rust prints it: digits with at most one point, no exponent.
    fn parse(text: &str) -> Option<Self> {
        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
        let power = -i32::try_from(part.len()).ok()?;
        Some(Self { digits: format!("{whole}{part}").parse().ok()?, power })
    }

    /// Its digits at `power`, which is not above its own.
    #[must_use]
    pub fn at(self, power: i32) -> Option<i128> {
        let by = u32::try_from(self.power.checked_sub(power)?).ok()?;
        10_i128.checked_pow(by)?.checked_mul(self.digits)
    }

    /// `self` and `other` added; `None` when the sum has too many digits.
    #[must_use]
    pub fn plus(self, other: Self) -> Option<Self> {
        let power = self.power.min(other.power);
        Some(Self { digits: self.at(power)?.checked_add(other.at(power)?)?, power })
    }

    /// The number below zero that it is above it.
    #[must_use]
    pub fn negated(self) -> Self {
        Self { digits: -self.digits, ..self }
    }

    /// The number as a quantity in `unit`: the nearest float where it is no whole one.
    #[must_use]
    pub fn quantity(self, unit: &DynUnit) -> Option<DynQuantity> {
        let number = if self.power >= 0 {
            whole_number(self.at(0)?)
        } else {
            float_number(format!("{}e{}", self.digits, self.power).parse().ok()?)
        };
        Some(DynQuantity::new(Prefix::Unit, number, unit.clone()))
    }
}

/// `value` as text; one read from a text is stored as the shortest float that prints as that text.
fn printed(value: f64) -> String {
    let single = value as f32;
    if f64::from(single) == value {
        single.to_string()
    } else {
        value.to_string()
    }
}

/// `quantity` as text for a command: a whole number in the largest prefix that makes it one, `5500 mV` for 5.5 V.
///
/// A dongle's firmware reads whole numbers of 32 bits only. What no prefix makes whole keeps its fraction.
#[must_use]
pub fn sent(quantity: &DynQuantity) -> String {
    whole(quantity).unwrap_or_else(|| quantity.to_string())
}

fn whole(quantity: &DynQuantity) -> Option<String> {
    if quantity.value.to_i128().is_some() {
        return None;
    }
    let number = Decimal::of(quantity)?;
    SMALLER.into_iter().find_map(|prefix| {
        let digits = i32::try_from(number.at(i32::from(prefix.si_pow10()?))?).ok()?;
        let text = DynQuantity::new(prefix, whole_number(digits.into()), quantity.unit.clone()).to_string();
        // a unit may take no prefix: then its text does not read back as the same number
        let read = Decimal::of(&parse_quantity(&text, None).ok()?)?;
        (read.plus(number.negated())?.digits == 0).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent_as(text: &str) -> String {
        sent(&parse_quantity(text, None).expect("a quantity"))
    }

    #[test]
    fn a_fraction_goes_out_as_a_whole_number() {
        assert_eq!(sent_as("5.5 V"), "5500 mV");
        assert_eq!(sent_as("3.3 V"), "3300 mV");
        assert_eq!(sent_as("-0.25 mA"), "-250 µA");
        assert_eq!(sent_as("5 V"), "5 V", "a whole number stays");
    }

    #[test]
    fn a_fraction_no_prefix_makes_whole_stays() {
        assert_eq!(sent_as("5000.0000001 V"), parse_quantity("5000.0000001 V", None).expect("a quantity").to_string());
    }
}
