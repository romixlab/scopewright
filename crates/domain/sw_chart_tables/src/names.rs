//! Names: of kinds and fields as a person reads them, and of columns as they are compared.

use ve_chart_doc::{Field, Kind};

/// The other names that a column of a role goes by, plain as [plain] makes them.
const ALSO: [(&str, &[&str]); 19] = [
    ("amount", &["concentration", "conc", "c", "mass", "dose"]),
    ("angle", &["2theta", "2θ", "twotheta"]),
    ("computed", &["model", "calculated", "fitted"]),
    ("counts", &["count", "intensity", "n"]),
    ("current", &["i"]),
    ("frequency", &["f", "freq"]),
    ("imaginary", &["z''", "im", "imz", "zim", "reactance"]),
    ("intensity", &["counts", "abundance", "signal"]),
    ("length", &["duration", "livetime", "realtime", "dt"]),
    ("mz", &["masscharge", "mass"]),
    ("potential", &["e", "voltage", "u", "v"]),
    ("rate", &["scanrate", "sweeprate"]),
    ("real", &["z'", "re", "rez", "zre", "resistance"]),
    ("reference", &["referenceelectrode"]),
    ("response", &["absorbance", "signal", "area", "peakarea"]),
    ("signal", &["absorbance", "response", "intensity", "counts"]),
    ("start", &["t", "time", "begin"]),
    ("time", &["t", "retentiontime", "rt"]),
    ("x", &["wavelength", "wavenumber", "ramanshift", "shift"]),
];

/// The kinds whose title is not their name with a capital: the same words as on a chart of a file.
const TITLES: [(&str, &str); 2] = [("s_parameters", "S-parameters"), ("smith", "Smith chart")];

/// How well a name says what a field is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Likeness {
    /// Not at all.
    None,
    /// The name of the field is a part of it.
    Part,
    /// It is another word for it.
    Word,
    /// It is the name of the field.
    Name,
}

/// `name` for a comparison: small letters and digits, and the marks of `Z''`.
pub(crate) fn plain(name: &str) -> String {
    let mut out = String::new();
    for sign in name.chars().flat_map(char::to_lowercase) {
        match sign {
            '\'' | '\u{2032}' => out.push('\''),
            '"' | '\u{2033}' => out.push_str("''"),
            sign if sign.is_alphanumeric() => out.push(sign),
            _ => {}
        }
    }
    out
}

/// How well `name` says what `field` is.
pub(crate) fn likeness(name: &str, field: &Field) -> Likeness {
    let (name, own) = (plain(name), plain(field.name()));
    if name == own {
        return Likeness::Name;
    }
    let also = ALSO.iter().find(|(field, _)| *field == own);
    if also.is_some_and(|(_, words)| words.contains(&name.as_str())) {
        return Likeness::Word;
    }
    // `x` is a part of too many words
    if own.len() > 2 && name.contains(&own) {
        Likeness::Part
    } else {
        Likeness::None
    }
}

/// The name of `kind` as a person reads it: `Mass spectrum`.
pub fn kind_title(kind: &Kind) -> String {
    if let Some((_, title)) = TITLES.iter().find(|(name, _)| *name == kind.name) {
        return (*title).to_owned();
    }
    first_upper(&kind.name.replace('_', " "))
}

/// The name of `field` as a person reads it: `Dead time`.
pub fn field_title(field: &Field) -> String {
    first_upper(&field.name().replace('_', " "))
}

fn first_upper(text: &str) -> String {
    let mut signs = text.chars();
    signs.next().map_or_else(String::new, |first| first.to_uppercase().chain(signs).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: &str, name: &str) -> Field {
        let kind = Kind::named(kind).expect("a kind");
        kind.fields().find(|field| field.name() == name).expect("its field")
    }

    #[test]
    fn a_name_is_compared_by_its_letters() {
        assert_eq!(plain("m/z"), "mz");
        assert_eq!(plain("-Z\u{2033}"), "z''");
        assert_eq!(plain("Scan rate"), "scanrate");
    }

    #[test]
    fn a_column_is_like_its_field_by_name_by_word_and_by_part() {
        let of = |name, field: &Field| likeness(name, field);
        let real = field("impedance", "real");
        assert_eq!(of("Real", &real), Likeness::Name);
        assert_eq!(of("Z'", &real), Likeness::Word);
        assert_eq!(of("Z''", &real), Likeness::None);
        assert_eq!(of("Cell potential", &field("voltammogram", "potential")), Likeness::Part);
        assert_eq!(of("maximum", &field("fit", "x")), Likeness::None);
    }

    #[test]
    fn a_title_has_a_capital_and_spaces() {
        assert_eq!(kind_title(Kind::named("mass_spectrum").expect("a kind")), "Mass spectrum");
        assert_eq!(kind_title(Kind::named("s_parameters").expect("a kind")), "S-parameters");
        assert_eq!(field_title(&field("decay", "dead_time")), "Dead time");
    }
}
