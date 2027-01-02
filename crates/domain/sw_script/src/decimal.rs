//! Quantities as decimal numbers: arithmetic without a float's error, their text for a person, and whole numbers for
//! a device.

use ww_quantity::{Dim, DimOwned, DynQuantity, DynUnit, Prefix, UnitExpr, float_number, parse_quantity, same_quantity, whole_number};
use ww_si::Magnitude;
use ww_si::ww_numeric::NumericValue;

/// The prefixes a number goes out with, the preferred first: the first that makes it a whole number of 32 bits.
const SENT: [Prefix; 9] = [
    Prefix::Unit,
    Prefix::Milli,
    Prefix::Micro,
    Prefix::Nano,
    Prefix::Pico,
    Prefix::Kilo,
    Prefix::Mega,
    Prefix::Giga,
    Prefix::Tera,
];
/// The power of ten of a nanosecond.
pub const NANO: i32 = -9;
/// The prefixes a person writes a quantity with.
const WRITTEN: [Prefix; 9] = [
    Prefix::Pico,
    Prefix::Nano,
    Prefix::Micro,
    Prefix::Milli,
    Prefix::Unit,
    Prefix::Kilo,
    Prefix::Mega,
    Prefix::Giga,
    Prefix::Tera,
];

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
        let number = Self::number(&quantity.value)?;
        Some(Self { power: number.power.checked_add(prefix)?, ..number })
    }

    /// `value` as a person wrote it, exact; `None` for one with too many digits, and for no number.
    fn number(value: &NumericValue) -> Option<Self> {
        match value.to_i128() {
            Some(digits) => Some(Self { digits, power: 0 }),
            None => Self::parse(&printed(value.to_f64())),
        }
    }

    /// A number as Rust prints it: digits with at most one point, no exponent.
    fn parse(text: &str) -> Option<Self> {
        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
        let power = i32::try_from(part.len()).ok()?.checked_neg()?;
        Some(Self { digits: format!("{whole}{part}").parse().ok()?, power })
    }

    /// The same number without zeros at its end.
    fn trimmed(self) -> Self {
        if self.digits == 0 {
            return Self { digits: 0, power: 0 };
        }
        let mut number = self;
        while number.digits % 10 == 0 {
            let Some(power) = number.power.checked_add(1) else { break };
            number = Self { digits: number.digits / 10, power };
        }
        number
    }

    /// Its digits at `power`; `None` where it is no whole number there.
    #[must_use]
    pub fn at(self, power: i32) -> Option<i128> {
        let number = self.trimmed();
        if number.digits == 0 {
            return Some(0);
        }
        let by = u32::try_from(number.power.checked_sub(power)?).ok()?;
        10_i128.checked_pow(by)?.checked_mul(number.digits)
    }

    /// `self` and `other` added; `None` when the sum has too many digits.
    #[must_use]
    pub fn plus(self, other: Self) -> Option<Self> {
        let power = self.power.min(other.power);
        Some(Self { digits: self.at(power)?.checked_add(other.at(power)?)?, power })
    }

    /// The number below zero that it is above it.
    #[must_use]
    pub fn negated(self) -> Option<Self> {
        Some(Self { digits: self.digits.checked_neg()?, ..self })
    }

    /// `self` times `other`; `None` when the product has too many digits.
    #[must_use]
    pub fn times(self, other: Self) -> Option<Self> {
        let (a, b) = (self.trimmed(), other.trimmed());
        Some(Self {
            digits: a.digits.checked_mul(b.digits)?,
            power: a.power.checked_add(b.power)?,
        })
    }

    /// `self` over `other`; `None` where no decimal holds it: a third, or anything over zero.
    #[must_use]
    pub fn over(self, other: Self) -> Option<Self> {
        let (a, b) = (self.trimmed(), other.trimmed());
        let mut digits = a.digits;
        let mut power = a.power.checked_sub(b.power)?;
        // ends: each round makes the digits longer, and an i128 holds 38 of them
        while digits.checked_rem(b.digits)? != 0 {
            digits = digits.checked_mul(10)?;
            power = power.checked_sub(1)?;
        }
        Some(Self { digits: digits.checked_div(b.digits)?, power })
    }

    /// The nearest float; `None` past the largest one.
    #[must_use]
    pub fn to_f64(self) -> Option<f64> {
        format!("{}e{}", self.digits, self.power).parse().ok().filter(|value: &f64| value.is_finite())
    }

    /// The number as a quantity in `unit`: the nearest float where it is no whole one.
    #[must_use]
    pub fn quantity(self, unit: &DynUnit) -> Option<DynQuantity> {
        let number = match self.at(0) {
            Some(digits) => whole_number(digits),
            None => float_number(self.to_f64()?),
        };
        Some(DynQuantity::new(Prefix::Unit, number, unit.clone()))
    }

    /// The power of ten of its first digit; `None` for zero.
    fn leading(self) -> Option<i32> {
        let length = i32::try_from(self.digits.unsigned_abs().checked_ilog10()?).ok()?;
        length.checked_add(self.power)
    }

    /// Its digits with a point where one belongs; for a number near one.
    fn text(self) -> String {
        let number = self.trimmed();
        let sign = if number.digits < 0 { "-" } else { "" };
        let digits = number.digits.unsigned_abs().to_string();
        let Ok(after) = usize::try_from(number.power.unsigned_abs()) else {
            return digits;
        };
        if number.power >= 0 {
            return format!("{sign}{digits}{}", "0".repeat(after));
        }
        // at least one digit stands before the point
        let digits = format!("{digits:0>width$}", width = after.saturating_add(1));
        let (whole, part) = digits.split_at(digits.len().saturating_sub(after));
        format!("{sign}{whole}.{part}")
    }
}

/// `value` as text; one read from a text is stored as the shortest float that prints as that text.
fn printed(value: f64) -> String {
    let text = value.to_string();
    match text.parse::<f32>() {
        // the shortest text of a large whole f32 is another whole number
        Ok(single) if value.fract() != 0.0 && f64::from(single) == value => single.to_string(),
        _ => text,
    }
}

/// The number of `quantity` in its own unit, as a person wrote it: 3.3 for `3.3 V`, which is stored as the nearest f32.
///
/// # Errors
///
/// For NaN and infinity.
pub fn number_of(quantity: &DynQuantity) -> Result<f64, String> {
    // the number of a point of a scale counts from the scale's zero
    let exact = if quantity.origin.is_none() { in_own_unit(quantity) } else { None };
    exact.and_then(Decimal::to_f64).map_or_else(|| finite(quantity.to_f64()), Ok)
}

/// What a product or a quotient of quantities is.
#[derive(Debug, Clone, PartialEq)]
pub enum Worked {
    /// A plain number: the units cancel.
    Number(f64),
    /// A quantity.
    Quantity(DynQuantity),
}

/// `a` and `b` added, or `b` taken from `a` for a difference, in the unit of `a`.
///
/// # Errors
///
/// When they measure two things, or the result is past the largest number.
pub fn sum(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Result<DynQuantity, String> {
    if a.origin.is_some() || b.origin.is_some() {
        return points(a, b, is_minus);
    }
    if !same_quantity(&a.unit, &b.unit) {
        return Err(format!("{} is {}, {} is {}", written(a), kind_of(&a.unit), written(b), kind_of(&b.unit)));
    }
    exact_sum(a, b, is_minus).map_or_else(|| nearest_sum(a, b, is_minus), Ok)
}

fn exact_sum(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Option<DynQuantity> {
    let other = in_unit(b, &a.unit)?;
    let total = in_own_unit(a)?.plus(if is_minus { other.negated()? } else { other })?;
    kept(total, &a.unit, &[a, b])
}

/// The sum as a float, for numbers with more digits than a [Decimal] holds.
fn nearest_sum(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Result<DynQuantity, String> {
    let factor = a.unit.factor().ok_or_else(|| format!("{a} has a unit without a size"))?;
    let other = b.to_si_f64().ok_or_else(|| format!("{b} has a unit without a size"))? / factor;
    let total = a.to_f64() + if is_minus { -other } else { other };
    Ok(DynQuantity::new(Prefix::Unit, float_number(finite(total)?), a.unit.clone()))
}

/// The difference of two points of one scale, such as two temperatures in °C.
fn points(a: &DynQuantity, b: &DynQuantity, is_minus: bool) -> Result<DynQuantity, String> {
    if !is_minus || a.origin != b.origin {
        return Err(format!("{a} is a point of a scale: only the difference of two of them is a quantity"));
    }
    let plain = |point: &DynQuantity| DynQuantity { origin: None, ..point.clone() };
    sum(&plain(a), &plain(b), true)
}

/// `quantity` by `number`: times it, or over it for a quotient. It keeps its unit.
///
/// # Errors
///
/// For a division by zero, and a result past the largest number.
pub fn scaled(quantity: &DynQuantity, number: &NumericValue, is_over: bool) -> Result<DynQuantity, String> {
    refuse_point(quantity)?;
    if is_over {
        refuse_zero(quantity, number)?;
    }
    if let Some(scaled) = exact_scaled(quantity, number, is_over) {
        return Ok(scaled);
    }
    let (own, number) = (quantity.to_f64(), number.to_f64());
    let value = finite(if is_over { own / number } else { own * number })?;
    Ok(DynQuantity::new(Prefix::Unit, float_number(value), quantity.unit.clone()))
}

fn exact_scaled(quantity: &DynQuantity, number: &NumericValue, is_over: bool) -> Option<DynQuantity> {
    let (own, by) = (in_own_unit(quantity)?, Decimal::number(number)?);
    kept(if is_over { own.over(by)? } else { own.times(by)? }, &quantity.unit, &[quantity])
}

/// Refuses to divide `quantity` by zero.
fn refuse_zero(quantity: &DynQuantity, by: &NumericValue) -> Result<(), String> {
    if by.to_f64() == 0.0 {
        return Err(format!("{} is divided by zero", written(quantity)));
    }
    Ok(())
}

/// `a` times `b`, or `a` over `b` for a quotient, in the named unit of the result.
///
/// # Errors
///
/// When no named unit measures the result, for a division by zero, and for a result past the largest number.
pub fn product(a: &DynQuantity, b: &DynQuantity, is_over: bool) -> Result<Worked, String> {
    refuse_point(a)?;
    refuse_point(b)?;
    if is_over {
        refuse_zero(a, &b.value)?;
    }
    let dim = dim_of(a, b, is_over).ok_or_else(|| nameless(a, b, is_over))?;
    let exact = exact_product(a, b, is_over);
    let nearest = || nearest_product(a, b, is_over);
    if dim == DimOwned::from(Dim::ONE) {
        return exact.and_then(Decimal::to_f64).map_or_else(nearest, Ok).map(Worked::Number);
    }
    let unit = named(&dim).ok_or_else(|| nameless(a, b, is_over))?;
    let quantity = exact.and_then(|number| number.quantity(&unit));
    let nearest = || nearest().map(|number| DynQuantity::new(Prefix::Unit, float_number(number), unit));
    quantity.map_or_else(nearest, Ok).map(Worked::Quantity)
}

/// The dimension of the product or the quotient.
fn dim_of(a: &DynQuantity, b: &DynQuantity, is_over: bool) -> Option<DimOwned> {
    let (a, b) = a.unit.dim().zip(b.unit.dim())?;
    if is_over { a.checked_div(&b) } else { a.checked_mul(&b) }
}

/// The product or the quotient in the unit of SI.
fn exact_product(a: &DynQuantity, b: &DynQuantity, is_over: bool) -> Option<Decimal> {
    let (a, b) = coherent(a).zip(coherent(b))?;
    let (above, below) = if is_over { (b.below, b.above) } else { (b.above, b.below) };
    a.above.times(above)?.over(a.below.times(below)?)
}

/// The product or the quotient as a float, for one no decimal holds.
fn nearest_product(a: &DynQuantity, b: &DynQuantity, is_over: bool) -> Result<f64, String> {
    let both = a.to_si_f64().zip(b.to_si_f64());
    let (a, b) = both.ok_or_else(|| nameless(a, b, is_over))?;
    finite(if is_over { a / b } else { a * b })
}

fn nameless(a: &DynQuantity, b: &DynQuantity, is_over: bool) -> String {
    let word = if is_over { "divided by" } else { "times" };
    format!("`{}` {word} `{}` has no unit with a name", a.unit.symbol(), b.unit.symbol())
}

/// `number` over `quantity`: a frequency for a time.
///
/// # Errors
///
/// Those of [product].
pub fn inverse(number: NumericValue, quantity: &DynQuantity) -> Result<Worked, String> {
    finite(number.to_f64())?;
    let ratio = DynQuantity::new(Prefix::Unit, number, DynUnit::from_name("Ratio")?);
    product(&ratio, quantity, true)
}

/// `value`, when it is a number a script may go on with.
///
/// # Errors
///
/// For NaN and infinity.
pub fn finite(value: f64) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("the result is no number: it is too large or not defined".to_owned())
    }
}

fn refuse_point(quantity: &DynQuantity) -> Result<(), String> {
    match quantity.origin {
        Some(_) => Err(format!("{quantity} is a point of a scale: it has no product")),
        None => Ok(()),
    }
}

/// A number in the unit of SI: `above / below`.
struct Coherent {
    above: Decimal,
    below: Decimal,
}

fn coherent(quantity: &DynQuantity) -> Option<Coherent> {
    let (above, below) = ratio(quantity.unit.magnitude()?)?;
    Some(Coherent { above: in_own_unit(quantity)?.times(above)?, below })
}

fn ratio(magnitude: Magnitude) -> Option<(Decimal, Decimal)> {
    let (above, below) = magnitude.to_ratio()?;
    let whole = |digits: u128| Some(Decimal { digits: i128::try_from(digits).ok()?, power: 0 });
    Some((whole(above)?, whole(below)?))
}

/// `quantity` as an exact number of `unit`, which measures the same.
#[must_use]
pub fn in_unit(quantity: &DynQuantity, unit: &DynUnit) -> Option<Decimal> {
    let own = in_own_unit(quantity)?;
    if quantity.unit == *unit {
        return Some(own);
    }
    let (above, below) = ratio(quantity.unit.magnitude()?.checked_div(unit.magnitude()?).ok()?)?;
    own.times(above)?.over(below)
}

/// `quantity` as an exact number of its own unit, also with a prefix that is no power of ten, such as `Ki`.
fn in_own_unit(quantity: &DynQuantity) -> Option<Decimal> {
    Decimal::of(quantity).or_else(|| {
        let (above, below) = ratio(quantity.prefix.magnitude()?)?;
        Decimal { digits: quantity.value.to_i128()?, power: 0 }.times(above)?.over(below)
    })
}

/// `number` in `unit`, with the prefix of the first of `like` that makes it whole: times in ns stay exact beyond a
/// float's digits.
fn kept(number: Decimal, unit: &DynUnit, like: &[&DynQuantity]) -> Option<DynQuantity> {
    let whole = like.iter().filter(|quantity| quantity.unit == *unit && quantity.value.to_i128().is_some());
    let mut prefixes = whole.filter_map(|quantity| quantity.prefix.si());
    let same = prefixes.find_map(|prefix| {
        let digits = number.at(i32::from(prefix.si_pow10()?))?;
        Some(DynQuantity::new(prefix, whole_number(digits), unit.clone()))
    });
    same.or_else(|| number.quantity(unit))
}

/// The named unit of SI for `dim`: the one of the dimension's own quantity (a watt, no volt-ampere) before others. `None` where
/// none has a name.
#[must_use]
pub fn named(dim: &DimOwned) -> Option<DynUnit> {
    let units = ww_si::units::ALL.iter().copied().filter_map(|expr| match expr {
        UnitExpr::Named(def) => Some((expr, *def)),
        _ => None,
    });
    let fitting = units.filter(|(_, def)| !def.names.symbol.is_empty() && def.scale == Magnitude::ONE && DimOwned::from(def.dim) == *dim);
    fitting.min_by_key(|(_, def)| def.quantity.is_some()).map(|(expr, _)| DynUnit::Known(expr))
}

/// What `unit` measures, in words: "a voltage", "a current"; "a quantity in X" where nothing names it.
#[must_use]
pub fn kind_of(unit: &DynUnit) -> String {
    let own = match unit {
        // the text of a dimension's own quantity is empty
        DynUnit::Known(UnitExpr::Named(def)) => Some(def.quantity_expr().to_string()).filter(|name| !name.is_empty()),
        _ => None,
    };
    let of_dim = || {
        let dim = unit.dim()?;
        let all = ww_si::quantities::ALL.iter();
        let mut open = all.filter(|quantity| quantity.is_open_root() && DimOwned::from(quantity.dim) == dim);
        open.next().map(|quantity| quantity.name().to_string())
    };
    match own.or_else(of_dim) {
        // nobody says "electric current" at a bench
        Some(name) => with_article(name.strip_prefix("electric ").unwrap_or(&name)),
        None if unit.symbol().is_empty() => "a ratio".to_owned(),
        None => format!("a quantity in {}", unit.symbol()),
    }
}

fn with_article(name: &str) -> String {
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{article} {name}")
}

/// `quantity` as a person writes it: `3.3 V` for 3300 mV, `5 mA` for 0.005 A.
#[must_use]
pub fn written(quantity: &DynQuantity) -> String {
    short(quantity).unwrap_or_else(|| format!("{quantity:#}"))
}

fn short(quantity: &DynQuantity) -> Option<String> {
    let symbol = quantity.unit.symbol();
    if quantity.origin.is_some() || symbol.is_empty() {
        return None;
    }
    let number = in_own_unit(quantity)?;
    let power = match number.leading() {
        // 0.3 V stays 0.3 V
        None | Some(-1..=2) => 0,
        // nobody writes a kilosecond
        Some(3..) if symbol == "s" => 0,
        Some(leading) => leading.div_euclid(3).checked_mul(3)?,
    };
    let prefix = WRITTEN.into_iter().find(|prefix| prefix.si_pow10().map(i32::from) == Some(power))?;
    let one = DynQuantity::new(prefix, whole_number(1), quantity.unit.clone()).to_string();
    // a unit that takes no prefix writes another number than this 1
    let unit = one.strip_prefix('1').filter(|unit| !unit.starts_with(|c: char| c.is_ascii_digit()))?;
    let shown = Decimal { power: number.power.checked_sub(power)?, ..number };
    Some(format!("{}{unit}", shown.text()))
}

/// `quantity` as text for a command: a whole number of 32 bits, `5500 mV` for 5.5 V and `5 s` for 5000000000 ns.
///
/// A dongle's firmware reads no other number. What no prefix makes one goes out as it is.
#[must_use]
pub fn sent(quantity: &DynQuantity) -> String {
    whole(quantity).unwrap_or_else(|| quantity.to_string())
}

fn whole(quantity: &DynQuantity) -> Option<String> {
    // a point of a scale has its number in that scale only
    if quantity.origin.is_some() || quantity.value.to_i128().is_some_and(is_in_32_bits) {
        return None;
    }
    let number = Decimal::of(quantity)?;
    SENT.into_iter().find_map(|prefix| {
        let digits = number.at(i32::from(prefix.si_pow10()?)).filter(|digits| is_in_32_bits(*digits))?;
        let text = DynQuantity::new(prefix, whole_number(digits), quantity.unit.clone()).to_string();
        is_read_back(&text, &quantity.unit, number).then_some(text)
    })
}

/// Whether `text` reads as `number` of `unit`: a unit may take no prefix, and then it does not.
fn is_read_back(text: &str, unit: &DynUnit, number: Decimal) -> bool {
    let is_same = |read: &DynQuantity| Decimal::of(read).map(Decimal::trimmed) == Some(number.trimmed());
    parse_quantity(text, None).is_ok_and(|read| same_quantity(&read.unit, unit) && is_same(&read))
}

/// Whether an i32 or a u32 holds `digits`.
fn is_in_32_bits(digits: i128) -> bool {
    i32::try_from(digits).is_ok() || u32::try_from(digits).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quantity(text: &str) -> DynQuantity {
        parse_quantity(text, None).expect("a quantity")
    }

    #[test]
    fn a_large_whole_float_keeps_its_digits() {
        assert_eq!(printed(1_073_741_824.0), "1073741824", "an f32 prints it as 1073741800");
        assert_eq!(printed(f64::from(3.3_f32)), "3.3");
    }

    fn sent_as(text: &str) -> String {
        sent(&quantity(text))
    }

    fn worked(a: &str, b: &str, is_over: bool) -> String {
        match product(&quantity(a), &quantity(b), is_over).expect("it has a unit") {
            Worked::Number(number) => number.to_string(),
            Worked::Quantity(quantity) => written(&quantity),
        }
    }

    #[test]
    fn a_fraction_goes_out_as_a_whole_number() {
        assert_eq!(sent_as("5.5 V"), "5500 mV");
        assert_eq!(sent_as("3.3 V"), "3300 mV");
        assert_eq!(sent_as("-0.25 mA"), "-250 µA");
        assert_eq!(sent_as("5 V"), "5 V", "a whole number stays");
    }

    #[test]
    fn a_whole_number_past_32_bits_goes_out_in_a_larger_prefix() {
        assert_eq!(sent_as("5000000000 ns"), "5 s");
        assert_eq!(sent_as("5500000000 ns"), "5500 ms");
        assert_eq!(sent_as("5.5 GHz"), "5500000 kHz", "in hertz it is past 32 bits");
        assert_eq!(sent_as("-2500000000 ns"), "-2500 ms", "below the least i32");
        assert_eq!(sent_as("4000000000 ns"), "4000000000 ns", "a u32 holds it");
        assert_eq!(sent_as("5000000001 ns"), "5000000001 ns", "no prefix makes it one of 32 bits");
    }

    #[test]
    fn a_number_is_the_one_a_person_wrote() {
        let number = |text: &str| number_of(&quantity(text)).expect("a number");
        assert_eq!((number("3.3 V"), number("3.3 mV"), number("3300 mV")), (3.3, 0.0033, 3.3));
        let none = DynQuantity::new(Prefix::Unit, NumericValue::F32(f32::NAN), quantity("1 V").unit);
        number_of(&none).expect_err("NaN is no number");
    }

    #[test]
    fn a_fraction_no_prefix_makes_whole_stays() {
        assert_eq!(sent_as("5000.0000001 V"), quantity("5000.0000001 V").to_string());
    }

    #[test]
    fn a_quantity_is_written_as_a_person_writes_it() {
        let texts = [
            ("3300 mV", "3.3 V"),
            ("0.3 V", "0.3 V"),
            ("0.005 A", "5 mA"),
            ("-0.0125 A", "-12.5 mA"),
            ("4700000 Hz", "4.7 MHz"),
            ("5400 s", "5400 s"),
            ("0 mV", "0 V"),
            ("100 V", "100 V"),
        ];
        for (text, expected) in texts {
            assert_eq!(written(&quantity(text)), expected, "{text}");
        }
    }

    #[test]
    fn a_product_has_the_named_unit_of_its_dimension() {
        assert_eq!(worked("5 V", "2 A", false), "10 W");
        assert_eq!(worked("5 V", "1 kΩ", true), "5 mA");
        assert_eq!(worked("5 V", "2 A", true), "2.5 Ω");
        assert_eq!(worked("10 W", "3 V", true), format!("{} A", 10.0 / 3.0), "a third is the nearest float");
        assert_eq!(worked("5 V", "500 mV", true), "10", "two of one kind make a number");
        assert_eq!(worked("1 kHz", "2 ms", false), "2", "the units cancel");
    }

    #[test]
    fn a_product_without_a_unit_names_both() {
        let error = product(&quantity("5 V"), &quantity("5 V"), false).expect_err("no unit has V²");
        assert!(error.contains("`V` times `V`"), "{error}");
    }

    #[test]
    fn a_quantity_by_a_number_keeps_its_unit_and_its_prefix() {
        let scaled = |text: &str, number: f64, is_over: bool| scaled(&quantity(text), &NumericValue::F64(number), is_over);
        assert_eq!(scaled("5 mA", 3.0, false).expect("a current").to_string(), "15 mA");
        assert_eq!(scaled("3.3 V", 0.5, false).expect("a voltage").to_string(), "1.65 V");
        assert_eq!(scaled("1 V", 4.0, true).expect("a voltage").to_string(), "0.25 V");
        scaled("1 V", 0.0, true).expect_err("a division by zero");
        scaled("1 V", f64::INFINITY, false).expect_err("no number");
    }

    #[test]
    fn a_sum_in_another_unit_is_exact() {
        let total = sum(&quantity("1 s"), &quantity("1 min"), false).expect("two times");
        assert_eq!(total.to_string(), "61 s");
        let error = sum(&quantity("1 V"), &quantity("5 mA"), false).expect_err("two kinds");
        assert_eq!(error, "1 V is a voltage, 5 mA is a current");
    }

    #[test]
    fn the_largest_numbers_do_not_panic() {
        let most = Decimal { digits: i128::MIN, power: i32::MIN };
        assert_eq!(most.negated(), None, "i128 has no such number");
        assert_eq!(most.times(most), None, "too many digits");
        assert_eq!(most.over(Decimal { digits: 0, power: 0 }), None, "over zero");
        assert_eq!(
            Decimal { digits: i128::MIN, power: 0 }.over(Decimal { digits: -1, power: 0 }),
            None,
            "one too large"
        );
    }
}
