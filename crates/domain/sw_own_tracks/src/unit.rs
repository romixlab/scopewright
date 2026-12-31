//! The unit of a track: fixed by its first value, and every later value converts to it.

use crate::LogError;
use sw_capture_api::NAME_MAX;
use ww_quantity::{DynQuantity, parse_quantity, same_quantity};
use ww_si::exact_units::Unit as _;
use ww_si::units::Ratio;
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Prefix, SIExprOwned};

/// A unit the timeline shows values in.
#[derive(Clone, Debug)]
pub struct Unit {
    /// As a track is made with it: `V`; empty for plain numbers.
    text: String,
    /// One of it; `None` for plain numbers.
    one: Option<DynQuantity>,
    prefix: Prefix,
    si: SIExprOwned,
}

impl Unit {
    /// No unit: plain numbers.
    pub fn plain() -> Self {
        Self {
            text: String::new(),
            one: None,
            prefix: Prefix::Unit,
            si: SIExprOwned::from(Ratio::EXPR),
        }
    }

    /// The unit `text` names: `V`, `mV`; plain numbers when it is empty.
    ///
    /// # Errors
    ///
    /// [LogError::NoUnit] where the timeline has none of that name.
    pub fn read(text: &str) -> Result<Self, LogError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::plain());
        }
        let refused = |_why: String| LogError::NoUnit(text.to_owned());
        let one = parse_quantity(&format!("1 {text}"), None).map_err(refused)?;
        // a point such as 1 °C is no unit: numbers on it do not scale
        let scales = one.origin.is_none() && one.value.to_f64() == 1.0 && one.to_si_f64().is_some();
        let (prefix, _) = one.si_parts().map_err(refused)?;
        match one.unit.to_si_expr() {
            Some(si) if scales && text.len() <= NAME_MAX => Ok(Self { text: text.to_owned(), one: Some(one), prefix, si }),
            _ => Err(LogError::NoUnit(text.to_owned())),
        }
    }

    /// The unit of `quantity` without its prefix: V for 3300 mV, K for a temperature in °C.
    ///
    /// # Errors
    ///
    /// [LogError::NoUnit] where the timeline has no name for it, as for V².
    pub fn of(quantity: &DynQuantity) -> Result<Self, LogError> {
        let symbol = quantity.unit.named_symbol().unwrap_or_default();
        let unit = Self::read(&symbol)?;
        let same = unit.one.as_ref().is_none_or(|one| same_quantity(&one.unit, &quantity.unit));
        if same { Ok(unit) } else { Err(LogError::NoUnit(symbol)) }
    }

    /// Its symbol; empty for plain numbers.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `quantity` as a number of this unit; `None` when it does not convert.
    pub fn number(&self, quantity: &DynQuantity) -> Option<f64> {
        let quantity = &as_written(quantity);
        let Some(one) = &self.one else {
            return quantity.dimensionless();
        };
        if !same_quantity(&one.unit, &quantity.unit) {
            return None;
        }
        if quantity.origin.is_none() && one.unit == quantity.unit && one.prefix == quantity.prefix {
            return Some(quantity.value.to_f64());
        }
        Some(rounded(quantity.to_si_f64()? / one.to_si_f64()?))
    }

    /// Whether values in `other` go on a track of this unit as they are.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self.text == other.text
    }

    /// How many of this unit one of `other` is; `None` when they do not convert.
    pub(crate) fn scale_of(&self, other: &Self) -> Option<f64> {
        match (&self.one, &other.one) {
            (None, None) => Some(1.0),
            (_, Some(one)) => self.number(one),
            (Some(_), None) => None,
        }
    }

    /// `number` of this unit as the command API takes it.
    pub(crate) fn quantity(&self, number: f64) -> AnyQuantityOwned {
        AnyQuantityOwned {
            prefix: self.prefix,
            value: NumericValue::F64(number),
            unit: self.si.clone(),
        }
    }
}

/// `quantity` with a number of 32 bits as the decimal it is written with: 3.3, not 3.299999952316284.
fn as_written(quantity: &DynQuantity) -> DynQuantity {
    let mut quantity = quantity.clone();
    if let NumericValue::F32(number) = quantity.value {
        quantity.value = NumericValue::F64(number.to_string().parse().unwrap_or(f64::from(number)));
    }
    quantity
}

/// `number` to 15 digits, all an f64 keeps for sure: 3300 mV is 3.3 V, not 3.3000000000000003 V.
fn rounded(number: f64) -> f64 {
    format!("{number:.14e}").parse().unwrap_or(number)
}

#[cfg(test)]
mod tests {
    use super::Unit;
    use crate::LogError;
    use ww_quantity::{DynQuantity, parse_quantity};

    fn quantity(text: &str) -> DynQuantity {
        parse_quantity(text, None).expect("a quantity")
    }

    #[test]
    fn a_prefix_is_no_part_of_the_unit() {
        let volts = Unit::of(&quantity("3300 mV")).expect("a unit");
        assert_eq!(volts.text(), "V");
        assert_eq!(volts.number(&quantity("3300 mV")), Some(3.3));
        assert_eq!(volts.number(&quantity("5 V")), Some(5.0));
        assert_eq!(volts.number(&quantity("3.3 V")), Some(3.3), "a number that is read as 32 bits");
    }

    #[test]
    fn another_quantity_does_not_convert() {
        let volts = Unit::read("V").expect("a unit");
        assert_eq!(volts.number(&quantity("1 A")), None);
        assert_eq!(volts.scale_of(&Unit::plain()), None);
        assert_eq!(volts.scale_of(&Unit::read("mV").expect("a unit")), Some(0.001));
    }

    #[test]
    fn a_text_that_is_no_unit_is_refused() {
        assert_eq!(Unit::read("volts").err(), Some(LogError::NoUnit("volts".to_owned())));
        assert_eq!(Unit::read(" ").expect("plain").text(), "");
    }
}
