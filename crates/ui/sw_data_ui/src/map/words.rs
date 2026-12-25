//! The numbers, the names and the sentences of a map.

use eventfull_dataset::{GridSource, Unit};
use eventfull_dataset_view::{CellPlaces, Map, MapCell, Shown};
use sw_panels::shown_name;

/// The figures a number is shown with at most.
const FIGURES: i32 = 6;

/// `v` with six figures at most and no zeros at its end: `0.375`, `93.2318`, `1.5e12`.
pub(super) fn number(v: f64) -> String {
    if v.is_infinite() {
        return if v > 0.0 { "infinite" } else { "\u{2212}infinite" }.to_owned();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    let exponent = v.abs().log10().floor() as i32;
    let text = if (-5..=8).contains(&exponent) {
        let decimals = usize::try_from(FIGURES - 1 - exponent).unwrap_or(0);
        trimmed(&format!("{v:.decimals$}"))
    } else {
        let text = format!("{v:.5e}");
        text.split_once('e').map_or(text.clone(), |(mantissa, e)| format!("{}e{e}", trimmed(mantissa)))
    };
    text.replace('-', "\u{2212}")
}

/// `text` without the zeros after its last decimal.
fn trimmed(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text.to_owned()
    }
}

/// `text` with the unit behind it.
pub(super) fn with_unit(text: &str, unit: &Unit) -> String {
    if unit.is_none() {
        text.to_owned()
    } else {
        format!("{text} {}", shown_name(unit.symbol()))
    }
}

/// `8 to 9 V`, or `8 V` where both ends read the same.
pub(super) fn span((low, high): (f64, f64), unit: &Unit) -> String {
    let (low, high) = (number(low), number(high));
    if low == high {
        with_unit(&low, unit)
    } else {
        with_unit(&format!("{low} to {high}"), unit)
    }
}

/// A name with its unit, as an axis is titled: `load current (A)`.
pub(super) fn titled(name: &str, unit: &Unit) -> String {
    let name = shown_name(name);
    if unit.is_none() {
        name
    } else {
        format!("{name} ({})", shown_name(unit.symbol()))
    }
}

/// What the numbers shown are called: `S21, phase`.
pub(super) fn quantity(grid: &dyn GridSource, shown: Shown) -> String {
    let name = shown_name(&grid.quantity().name);
    match shown {
        Shown::Value => name,
        Shown::Imaginary => format!("{name}, imaginary part"),
        Shown::Magnitude => format!("{name}, magnitude"),
        Shown::Phase => format!("{name}, phase"),
    }
}

/// How many places the cells `cells` of an axis cover.
fn places(cells: &[CellPlaces]) -> u64 {
    cells.iter().map(|cell| u64::from(cell.count())).sum()
}

/// What `map` holds and what it lacks: `1 of 312 cells is missing.`
pub(super) fn cells(map: &Map) -> String {
    let total = places(&map.across.cells) * places(&map.up.cells);
    let (missing, infinite) = (map.missing.get(), map.infinite.get());
    if total == 0 {
        return "No cell lies in this part of the grid. \"Show all\" brings the cells back.".to_owned();
    }
    if missing == total {
        return format!("All {total} cells here are missing.");
    }
    let mut text = match missing {
        0 => format!("None of {total} cells is missing"),
        1 => format!("1 of {total} cells is missing (hatched)"),
        _ => format!("{missing} of {total} cells are missing (hatched)"),
    };
    match infinite {
        0 => {}
        1 => text.push_str(", 1 is infinite"),
        _ => text.push_str(&format!(", {infinite} are infinite")),
    }
    if map.range.is_none() {
        text.push_str(", and none has a finite number");
    }
    text.push('.');
    text
}

/// The cell under the pointer with its places: `91.3 % at load current 0.25 A, input voltage 8 V`. A block of several
/// says its least and its greatest number and how many cells it is. `across` and `up` are the names of the axes.
pub(super) fn cell(map: &Map, cell: &MapCell, (across, up): (&str, &str)) -> String {
    let count = cell.count().get();
    let value = match (cell.ends, cell.value) {
        (Some(ends), _) => span(ends, &map.unit),
        (None, Some(value)) => number(value),
        (None, None) => "Missing".to_owned(),
    };
    let block = if count > 1 { format!(" in {count} cells") } else { String::new() };
    format!(
        "{value}{block} at {} {}, {} {}",
        shown_name(across),
        span(cell.across.values, &map.across.unit),
        shown_name(up),
        span(cell.up.values, &map.up.unit)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_keep_six_figures() {
        for (v, text) in [
            (0.0, "0"),
            (12.0, "12"),
            (0.375, "0.375"),
            (93.231_84, "93.2318"),
            (-0.1 - 0.2, "\u{2212}0.3"),
            (1_234_567.0, "1234567"),
            (1.5e12, "1.5e12"),
            (2e-9, "2e\u{2212}9"),
            (f64::NEG_INFINITY, "\u{2212}infinite"),
        ] {
            assert_eq!(number(v), text);
        }
    }

    #[test]
    fn a_unit_that_hides_its_end_is_written_out() {
        assert_eq!(span((1.0, 1.0), &Unit::from("V\u{202e}")), "1 V\\u{202e}");
        assert_eq!(titled("gain", &Unit::none()), "gain");
    }
}
