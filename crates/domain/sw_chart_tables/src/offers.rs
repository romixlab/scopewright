//! Which kinds of charts a table has.

use crate::names::field_title;
use crate::network;
use crate::roles::{needed, numbers};
use eventfull_dataset::Columns;
use ve_chart_doc::{Field, FieldUnit, Kind};

/// The kinds that a table is offered are those of the sciences, and those of a network.
const GROUP: &str = "science";

/// The units across a spectrum: a wavelength, or a wavenumber.
pub(crate) const WAVELENGTHS: [&str; 5] = ["nm", "\u{b5}m", "\u{3bc}m", "um", "\u{c5}"];
/// The ways to write the unit of a wavenumber.
pub(crate) const WAVENUMBERS: [&str; 4] = ["cm\u{207b}\u{b9}", "1/cm", "cm^-1", "cm-1"];

/// A kind of chart, and whether a table has it.
#[derive(Debug, Clone)]
pub struct Offer {
    /// The kind.
    pub kind: &'static Kind,
    /// Why the table lacks it, as a sentence that goes on after a name; `None` where its columns fit.
    pub off: Option<String>,
}

/// Every kind of chart of the sciences and of a network, with whether a table with `columns` has it.
pub fn offers_of(columns: &Columns) -> Vec<Offer> {
    let kinds = ve_chart_doc::kinds().iter().filter(|kind| kind.group == GROUP || network::is_of_network(kind));
    kinds.map(|kind| Offer { kind, off: off(kind, columns) }).collect()
}

/// What a table with `columns` lacks for `kind`.
fn off(kind: &Kind, columns: &Columns) -> Option<String> {
    if network::is_of_network(kind) {
        return network::off(kind, columns);
    }
    let count = numbers(columns).count();
    let least = if kind.name == "spectrum" { 2 } else { 1 };
    if count < least {
        return Some(match (count, least) {
            (0, 1) => "it has no column of numbers.".to_owned(),
            (_, least) => format!("it needs {least} columns of numbers, one across and one up."),
        });
    }
    if kind.name == "spectrum" && !numbers(columns).any(|column| is_across(column.unit.symbol())) {
        return Some("it needs a column of wavelengths in nm or of wavenumbers in cm\u{207b}\u{b9}.".to_owned());
    }
    let (lacks, _) = needed(kind, columns).into_iter().find(|(_, column)| column.is_none())?;
    Some(lack(&lacks))
}

/// Whether a column in `unit` can go across a spectrum. One without a unit can: what it is, a person says.
pub(crate) fn is_across(unit: &str) -> bool {
    unit.is_empty() || WAVELENGTHS.contains(&unit) || WAVENUMBERS.contains(&unit)
}

fn lack(field: &Field) -> String {
    let unit = match field.unit() {
        FieldUnit::Of(unit) => format!(" in {unit}"),
        FieldUnit::None | FieldUnit::OfValues => String::new(),
    };
    let text = field.text();
    let about = text.split_once(". ").map_or(text.trim_end_matches('.'), |(first, _)| first);
    format!("no free column of numbers{unit} fits \u{201c}{}\u{201d}: {about}.", field_title(field))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::Column;

    fn offered(columns: Vec<Column>) -> Vec<&'static str> {
        let offers = offers_of(&Columns::new(columns).expect("columns"));
        offers.into_iter().filter(|offer| offer.off.is_none()).map(|offer| offer.kind.name).collect()
    }

    #[test]
    fn a_table_is_offered_what_its_columns_fit() {
        let sweep = offered(vec![Column::number("E", "V"), Column::number("I", "mA")]);
        assert!(sweep.contains(&"voltammogram") && sweep.contains(&"fit"), "{sweep:?}");
        for kind in ["impedance", "chromatogram", "decay", "spectrum", "gamma_spectrum"] {
            assert!(!sweep.contains(&kind), "{kind}: {sweep:?}");
        }
        assert!(offered(vec![Column::label("board")]).is_empty());
    }

    #[test]
    fn a_kind_that_is_off_says_what_it_lacks() {
        let columns = Columns::new(vec![Column::number("E", "V"), Column::number("I", "mA")]).expect("columns");
        let offers = offers_of(&columns);
        let why = |kind: &str| offers.iter().find(|offer| offer.kind.name == kind).and_then(|offer| offer.off.clone());
        let impedance = why("impedance").expect("off");
        assert!(impedance.contains("in Hz") && impedance.contains("Frequency"), "{impedance}");
        assert!(why("spectrum").expect("off").contains("wavelengths"));
        assert!(offers.iter().any(|offer| offer.kind.name == "diffraction" && offer.off.is_some()));
    }
}
