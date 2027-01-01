//! The numbers of a panel and of a device, in the unit of the device's item.
//!
//! A number of a panel has the unit that its text gives it, `(mV)10`. An item has the unit of its type. Two units of one
//! quantity convert; a panel that writes volts for an ampere is told so.

use sw_tree::value;
use ww_panel::{Number, PanelOwned};
use ww_quantity::{
    DynCount, DynQuantity, DynUnit, coded_of, count_of, fixed_of, is_any_quantity, parse_point_in, parse_quantity, point_of, unit_of,
};
use ww_self::{ApiBundleOwned, TypeOwned, ValueOwned};
use ww_si::Secs;

/// What the numbers of a type measure.
#[derive(Debug, Clone, PartialEq)]
pub enum Measure {
    /// A number without a unit.
    Plain,
    /// A count of the things with this symbol, which may be empty.
    Count(String),
    /// A quantity in this unit, without a prefix.
    Unit(DynUnit),
    /// A point on a scale with its own zero, such as `°C`.
    Point(String),
}

impl Measure {
    /// What `ty` measures; `None` for a type that is no number, or whose unit comes with each value.
    pub fn of(ty: &TypeOwned, model: &ApiBundleOwned) -> Option<Self> {
        if let TypeOwned::Option { some_ty } = ty {
            return Self::of(some_ty, model);
        }
        if matches!(ty, TypeOwned::NumericAny(_)) {
            return Some(Self::Plain);
        }
        if is_any_quantity(ty, model) {
            return None;
        }
        if let Some((origin, _)) = point_of(ty, model) {
            return Some(Self::Point(origin.symbol));
        }
        let unit = coded_of(ty, model)
            .map(|coded| coded.linear.unit)
            .or_else(|| fixed_of(ty, model).map(|fixed| fixed.unit))
            .or_else(|| unit_of(ty, model));
        if let Some(unit) = unit {
            return Some(Self::Unit(unit));
        }
        count_of(ty, model).map(|count| Self::Count(count.named_symbol().unwrap_or_default()))
    }

    /// The symbol after a number, empty for none.
    pub fn symbol(&self) -> String {
        match self {
            Self::Plain => String::new(),
            Self::Count(symbol) | Self::Point(symbol) => symbol.clone(),
            Self::Unit(unit) => unit.symbol(),
        }
    }

    /// The constant `number` of `panel` in this unit.
    ///
    /// # Errors
    ///
    /// Why it is none, in words: it has no unit where the item has one, or one of another quantity.
    pub fn constant(&self, panel: &PanelOwned, number: &Number) -> Result<f64, String> {
        let symbol = symbol_of(panel, number);
        let has_unit = !symbol.is_empty();
        match self {
            Self::Plain | Self::Count(_) if has_unit => Err(format!("{} {symbol} has a unit, the item has none", written(number))),
            Self::Plain | Self::Count(_) => Ok(number.to_f64()),
            Self::Point(own) if own == symbol => Ok(number.to_f64()),
            Self::Point(own) => Err(format!("{} {symbol} is not on the scale of the item, {own}", written(number))),
            Self::Unit(unit) => {
                if !has_unit && !unit.symbol().is_empty() {
                    return Err(format!("{} has no unit, the item is in {}", written(number), unit.symbol()));
                }
                let quantity = parse_quantity(&format!("{} {symbol}", written(number)), Some(unit))?;
                let (Some(si), Some(factor)) = (quantity.to_si_f64(), unit.factor()) else {
                    return Err(format!("{symbol} does not convert to {}", unit.symbol()));
                };
                Ok(si / factor)
            }
        }
    }
}

/// The symbol of the unit of `number`, empty for none.
fn symbol_of<'p>(panel: &'p PanelOwned, number: &Number) -> &'p str {
    let unit = number.unit.and_then(|unit| panel.units.get(usize::from(unit.get())));
    unit.map_or("", |unit| unit.symbol.as_str())
}

/// The digits of `number` as its text had them, without the unit: `-2.50`.
pub fn written(number: &Number) -> String {
    let decimals = usize::from(number.decimals.get());
    let digits = format!("{:0>width$}", number.digits.unsigned_abs(), width = decimals + 1);
    let (whole, part) = digits.split_at(digits.len() - decimals);
    let sign = if number.digits < 0 { "-" } else { "" };
    if part.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{part}")
    }
}

/// `number` of `panel` with its unit, as a person types it: `10 mV`.
pub fn with_unit(panel: &PanelOwned, number: &Number) -> String {
    format!("{} {}", written(number), symbol_of(panel, number)).trim_end().to_owned()
}

/// The time that `number` of `panel` is; `None` for one that is no time.
pub fn time(panel: &PanelOwned, number: &Number) -> Option<Secs<f64>> {
    let unit = parse_quantity("1 s", None).ok()?.unit;
    Secs::try_new(Measure::Unit(unit).constant(panel, number).ok()?).ok()
}

/// The number that `value`, of type `ty`, is in the unit of its [Measure]; `None` for a value that is none.
pub fn number(value: &ValueOwned, ty: &TypeOwned, model: &ApiBundleOwned) -> Option<f64> {
    match (value, ty) {
        (ValueOwned::Option(value), TypeOwned::Option { some_ty }) => number(value.as_deref()?, some_ty, model),
        (ValueOwned::Numeric(number), _) => Some(number.to_f64()),
        _ => DynQuantity::from_value(value, ty, model)
            .map(|quantity| quantity.to_f64())
            .or_else(|| DynCount::from_value(value, ty, model).map(|count| count.value.to_f64())),
    }
}

/// How many decimals a number of `ty` has in its own unit: 3 for one that is stored in millivolts. `None` for a type
/// that does not say.
pub fn decimals(ty: &TypeOwned, model: &ApiBundleOwned) -> Option<u8> {
    if let TypeOwned::Option { some_ty } = ty {
        return decimals(some_ty, model);
    }
    let point = point_of(ty, model).map(|(_, coordinate)| coordinate);
    let fixed = fixed_of(point.as_ref().unwrap_or(ty), model)?;
    if fixed.storage.is_float() {
        return None;
    }
    let power = fixed.prefix.si()?.si_pow10()?;
    u8::try_from(-i16::from(power).min(0)).ok()
}

/// A value of type `ty` from what a person typed: `3.3`, `3300 mV`. A number alone is in the unit of the item.
///
/// # Errors
///
/// Why the item does not take it, in words.
pub fn typed(text: &str, ty: &TypeOwned, model: &ApiBundleOwned) -> Result<ValueOwned, String> {
    if let TypeOwned::Option { some_ty } = ty {
        return typed(text, some_ty, model).map(|value| ValueOwned::Option(Some(Box::new(value))));
    }
    if matches!(ty.get_in_line(model), Ok(TypeOwned::String)) {
        return Ok(ValueOwned::String(text.to_owned()));
    }
    if let Some(point) = parse_point_in(text, ty, model) {
        return point;
    }
    if let Some(Measure::Unit(unit)) = Measure::of(ty, model) {
        return parse_quantity(text, Some(&unit))?.to_value(ty, model);
    }
    if count_of(ty, model).is_some() {
        return ww_quantity::stored_number(text, ty, model).unwrap_or_else(|| Err(format!("{text} is no count")));
    }
    // a number with a fraction is written with one, also when it is whole
    match (value::parse(text, ty, model), value::parse(&format!("{text}.0"), ty, model)) {
        (Ok(value), _) | (_, Ok(value)) => Ok(value),
        (Err(why), _) => Err(why.to_string()),
    }
}

/// `number` with `digits` significant digits, else with `decimals` decimals, else with four significant digits.
pub fn shown(number: f64, digits: Option<u8>, decimals: Option<u8>) -> String {
    /// The digits of a number of which nothing is known.
    const DIGITS: u8 = 4;
    if !number.is_finite() {
        return number.to_string();
    }
    let places = match (digits, decimals) {
        (None, Some(decimals)) => usize::from(decimals),
        (digits, _) => places(number, digits.unwrap_or(DIGITS)),
    };
    format!("{number:.places$}")
}

/// How many decimals give `number` this many significant `digits`.
fn places(number: f64, digits: u8) -> usize {
    let mut whole = number.abs();
    let mut places = usize::from(digits).saturating_sub(1);
    while whole >= 10.0 && places > 0 {
        whole /= 10.0;
        places -= 1;
    }
    // below one, each zero after the point is no significant digit
    while whole > 0.0 && whole < 1.0 && places < 12 {
        whole *= 10.0;
        places += 1;
    }
    places
}

#[cfg(test)]
mod tests {
    use super::{Measure, shown, written};
    use ww_panel::{Count, Number, PanelOwned, UnitIndex};
    use ww_quantity::DynUnit;

    fn number(digits: i32, decimals: u8, unit: Option<u8>) -> Number {
        Number {
            digits,
            decimals: Count::new(decimals),
            unit: unit.map(UnitIndex::new),
        }
    }

    /// A panel whose units are mV, A and °C, in this order.
    fn panel() -> PanelOwned {
        let text = r#"panel p title="Units" words=1 {
    uses {
        device d api="a"
    }
    field a label="Part" to="d.a" max=(mV)10
    field b label="Part" to="d.b" max=(A)10
    field c label="Part" to="d.c" max=(°C)10
}
"#;
        let mut file = crate::file::PanelFile::default();
        file.take(text.as_bytes());
        let panel = file.panel().unwrap_or_else(|| panic!("{:?}", file.trouble()));
        assert_eq!(panel.units.iter().map(|unit| unit.symbol.as_str()).collect::<Vec<_>>(), ["mV", "A", "°C"]);
        (**panel).clone()
    }

    #[test]
    fn a_number_is_written_as_its_text_had_it() {
        for (digits, decimals, text) in [(250, 2, "2.50"), (-5, 2, "-0.05"), (24, 0, "24"), (0, 1, "0.0")] {
            assert_eq!(written(&number(digits, decimals, None)), text);
        }
    }

    #[test]
    fn a_constant_converts_to_the_unit_of_the_item_or_says_why_not() {
        let panel = panel();
        let volt = Measure::Unit(DynUnit::from_name("Volt").expect("a unit of ww_si"));
        let millivolts = volt.constant(&panel, &number(2500, 0, Some(0))).expect("mV are V");
        assert!((millivolts - 2.5).abs() < 1e-9, "{millivolts}");
        volt.constant(&panel, &number(10, 0, Some(1))).expect_err("an ampere is no volt");
        let why = volt.constant(&panel, &number(10, 0, None)).expect_err("10 of what");
        assert_eq!(why, "10 has no unit, the item is in V");
        assert_eq!(Measure::Plain.constant(&panel, &number(10, 0, None)), Ok(10.0));
        Measure::Plain.constant(&panel, &number(10, 0, Some(0))).expect_err("the item has no unit");
        let celsius = Measure::Point("°C".to_owned());
        assert_eq!(celsius.constant(&panel, &number(70, 0, Some(2))), Ok(70.0));
        celsius.constant(&panel, &number(70, 0, Some(1))).expect_err("another scale");
    }

    #[test]
    fn a_number_shows_the_digits_it_is_asked_for() {
        assert_eq!(shown(5.0213, Some(4), Some(3)), "5.021");
        assert_eq!(shown(12.3456, Some(4), None), "12.35");
        assert_eq!(shown(0.012_345, Some(3), None), "0.0123");
        assert_eq!(shown(5.0, None, Some(3)), "5.000");
        assert_eq!(shown(1234.5, None, None), "1234");
        assert_eq!(shown(0.0, None, None), "0.000");
    }
}
