//! The unit of an area and of a derivative, from the units of a curve's two columns.

use eventfull_step_module::tables::NAME_MAX;

/// The digits of a power, by their place.
const RAISED: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
/// The minus of a power.
const RAISED_MINUS: char = '⁻';
/// The greatest power read from a unit; more is taken for a part of its name.
const POWER_MAX: i32 = 99;

/// The unit of a number in `a` times one in `b`: `V·s`; `counts/cm` for counts times 1/cm.
pub(crate) fn product(a: &str, b: &str) -> String {
    joined(a, b, 1)
}

/// The unit of the derivative of this order of a curve in `y` over an axis in `x`: `V/s²`.
pub(crate) fn derivative(y: &str, x: &str, order: usize) -> String {
    joined(y, x, -i32::try_from(order).unwrap_or(POWER_MAX))
}

fn joined(a: &str, b: &str, power: i32) -> String {
    if b.is_empty() || power == 0 {
        return a.to_owned();
    }
    let mut factors = Factors::of(a);
    for (name, own) in Factors::of(b).0 {
        factors.add(&name, own * power);
    }
    crate::words::cut(&factors.text(), NAME_MAX).to_owned()
}

/// A unit taken apart: `V·s/m²` is V, s and m with the powers 1, 1 and -2.
struct Factors(Vec<(String, i32)>);

impl Factors {
    /// The factors of `unit`. One that is written in another way is a single factor.
    fn of(unit: &str) -> Self {
        let mut factors = Self(Vec::new());
        let sides: Vec<&str> = unit.split('/').collect();
        let is_plain = sides.len() <= 2 && !unit.contains(['(', ')', ' ', '*']);
        let parts = || sides.iter().flat_map(|side| side.split('·'));
        if !is_plain || parts().any(str::is_empty) {
            if !unit.is_empty() {
                factors.add(unit, 1);
            }
            return factors;
        }
        for (side, sign) in sides.iter().zip([1, -1]) {
            for factor in side.split('·').filter(|factor| *factor != "1") {
                let (name, power) = powered(factor);
                factors.add(name, power * sign);
            }
        }
        factors
    }

    fn add(&mut self, name: &str, power: i32) {
        match self.0.iter_mut().find(|(known, _)| known == name) {
            Some((_, own)) => *own += power,
            None => self.0.push((name.to_owned(), power)),
        }
    }

    fn text(&self) -> String {
        let side = |sign: i32| -> Vec<String> {
            let of_side = self.0.iter().filter(|(_, power)| power * sign > 0);
            of_side.map(|(name, power)| written(name, power * sign)).collect()
        };
        let (above, below) = (side(1), side(-1));
        let bottom = if below.len() > 1 {
            format!("({})", below.join("·"))
        } else {
            below.concat()
        };
        match (above.is_empty(), below.is_empty()) {
            (_, true) => above.join("·"),
            (true, false) => format!("1/{bottom}"),
            (false, false) => format!("{}/{bottom}", above.join("·")),
        }
    }
}

/// A factor's name and its power: `cm⁻¹` and `cm^-1` are cm with -1.
fn powered(factor: &str) -> (&str, i32) {
    let whole = (factor, 1);
    let is_raised = |c: char| c == RAISED_MINUS || RAISED.contains(&c);
    let (name, power) = match factor.split_once('^') {
        Some((name, power)) => (name, power.to_owned()),
        None => {
            let name = factor.trim_end_matches(is_raised);
            let power = factor.strip_prefix(name).unwrap_or_default();
            (name, power.chars().filter_map(lowered).collect())
        }
    };
    match power.parse::<i32>() {
        Ok(power) if !name.is_empty() && power != 0 && (-POWER_MAX..=POWER_MAX).contains(&power) => (name, power),
        _ => whole,
    }
}

/// The plain sign of a raised one.
fn lowered(c: char) -> Option<char> {
    if c == RAISED_MINUS {
        return Some('-');
    }
    let digit = RAISED.iter().position(|raised| *raised == c)?;
    char::from_digit(u32::try_from(digit).ok()?, 10)
}

/// A factor with its power, above 0.
fn written(name: &str, power: i32) -> String {
    let name = if name.contains(['/', '·', ' ', '*']) {
        format!("({name})")
    } else {
        name.to_owned()
    };
    if power == 1 {
        return name;
    }
    let digits = power.to_string();
    let raised = digits.chars().filter_map(|c| RAISED.get(c.to_digit(10)? as usize));
    name.chars().chain(raised.copied()).collect()
}

#[cfg(test)]
mod tests {
    use super::{derivative, product};

    #[test]
    fn an_area_has_the_product_of_both_units() {
        for (y, x, area) in [
            ("V", "s", "V·s"),
            ("counts", "1/cm", "counts/cm"),
            ("counts", "cm⁻¹", "counts/cm"),
            ("counts", "cm^-1", "counts/cm"),
            ("", "1/cm", "1/cm"),
            ("V", "", "V"),
            ("1/s", "s", ""),
            ("m", "m", "m²"),
            ("arb. units", "nm", "(arb. units)·nm"),
        ] {
            assert_eq!(product(y, x), area, "{y} times {x}");
        }
    }

    #[test]
    fn a_derivative_has_the_quotient() {
        for (y, x, order, unit) in [
            ("V", "s", 1, "V/s"),
            ("V", "s", 2, "V/s²"),
            ("", "s", 2, "1/s²"),
            ("counts", "1/cm", 1, "counts·cm"),
            ("counts", "1/cm", 2, "counts·cm²"),
            ("1/s", "V", 1, "1/(s·V)"),
            ("V", "V", 1, ""),
            ("V", "s", 0, "V"),
        ] {
            assert_eq!(derivative(y, x, order), unit, "{y} by {x}, order {order}");
        }
    }

    #[test]
    fn a_unit_written_in_another_way_stays_whole() {
        assert_eq!(derivative("a/b/c", "s", 1), "(a/b/c)/s");
        assert_eq!(product("/", "s"), "(/)·s");
        assert_eq!(product("²", "s"), "²·s");
        assert!(product(&"µ".repeat(200), "s").len() <= 255);
    }
}
