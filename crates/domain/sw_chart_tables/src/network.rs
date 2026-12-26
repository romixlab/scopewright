//! S-parameters and Smith charts from a table: which columns are the parts of which parameter.
//!
//! A network analyser writes a column of frequencies and two columns for each parameter: `S21 (dB)` and `S21 (°)`, or
//! `Re(S21)` and `Im(S21)`. The name says the ports and the part, the unit says the part where the name does not.

use crate::chart::column_input;
use crate::names::{Likeness, likeness, plain};
use crate::roles::numbers;
use eventfull_dataset::{Column, Columns, ConditionValue, Conditions, TableSource};
use serde_json::{Map, Value, json};
use ve_chart_doc::{Field, Kind, Takes};

/// The kinds of a network.
pub(crate) const KINDS: [&str; 2] = [SWEEP, SMITH];
const SWEEP: &str = "s_parameters";
const SMITH: &str = "smith";

/// Their inputs that a Touchstone file has and a table has not.
const OF_FILE: [&str; 3] = ["touchstone", "parameters", "at"];

/// The most curves that a new chart begins with; a person adds others.
const FIRST_MAX: usize = 9;

/// The reference resistance where no condition of the table tells one, in ohms.
const REFERENCE: f64 = 50.0;

/// What a condition with the reference resistance is called, as [plain] writes it.
const REFERENCES: [&str; 5] = ["reference", "referenceimpedance", "referenceresistance", "systemimpedance", "z0"];

/// The part of a complex number that a column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Real,
    Imaginary,
    Magnitude,
    Decibels,
    Degrees,
}

/// Two parts that make the whole, the most exact pair first.
const PAIRS: [[Part; 2]; 3] = [
    [Part::Real, Part::Imaginary],
    [Part::Magnitude, Part::Degrees],
    [Part::Decibels, Part::Degrees],
];

/// The words that name a part. `dB mag` is in decibels, so those come before the magnitude.
const PART_WORDS: [(Part, &[&str]); 5] = [
    (Part::Decibels, &["db", "logmag"]),
    (Part::Degrees, &["phase", "ang", "angle", "arg", "deg", "degrees", "phi", "\u{3c6}"]),
    (Part::Real, &["re", "real"]),
    (Part::Imaginary, &["im", "imag", "imaginary"]),
    (Part::Magnitude, &["mag", "magnitude", "abs", "linmag"]),
];

/// Words beside those that say nothing more about a curve.
const SILENT: [&str; 5] = ["lin", "linear", "log", "of", "in"];
/// Words that say the phase is in radians.
const RADIANS: [&str; 2] = ["rad", "radians"];
/// The units of a phase.
const ANGLES: [&str; 4] = ["\u{b0}", "deg", "rad", "mrad"];

impl Part {
    /// The field of a curve that takes it.
    const fn field(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Imaginary => "imaginary",
            Self::Magnitude => "magnitude",
            Self::Decibels => "decibels",
            Self::Degrees => "degrees",
        }
    }
}

/// The columns of one S-parameter.
struct Curve<'c> {
    /// `S21`, and what else the names of its columns say: `S21 before`.
    name: String,
    /// To the first port, from the second.
    ports: [usize; 2],
    parts: Vec<(Part, &'c Column)>,
}

impl<'c> Curve<'c> {
    fn part(&self, wanted: Part) -> Option<&'c Column> {
        self.parts.iter().find(|(part, _)| *part == wanted).map(|(_, column)| *column)
    }

    /// The two columns that make it.
    fn pair(&self) -> Option<[(Part, &'c Column); 2]> {
        PAIRS.iter().find_map(|[a, b]| Some([(*a, self.part(*a)?), (*b, self.part(*b)?)]))
    }

    fn is_reflection(&self) -> bool {
        self.ports[0] == self.ports[1]
    }
}

/// Whether `kind` is one of a network.
pub(crate) fn is_of_network(kind: &Kind) -> bool {
    KINDS.contains(&kind.name)
}

/// Whether a chart of `kind` of a table has a use for `field`.
pub(crate) fn is_of_table(kind: &Kind, field: &Field) -> bool {
    !is_of_network(kind) || !OF_FILE.contains(&field.name())
}

/// Whether a chart of `kind` of a table cannot do without `field`, which one of a file can.
pub(crate) fn is_needed(kind: &Kind, field: &Field) -> bool {
    match kind.name {
        SWEEP => ["frequency", "curves"].contains(&field.name()),
        SMITH => field.name() == "traces",
        _ => false,
    }
}

/// What a table with `columns` lacks for `kind`, one of a network.
pub(crate) fn off(kind: &Kind, columns: &Columns) -> Option<String> {
    let fields = curve_fields(kind);
    if frequency(kind, &fields, columns).is_none() {
        return Some("it needs a column of frequencies, in Hz or with frequency in its name.".to_owned());
    }
    if !curves(kind, &fields, columns).is_empty() {
        return None;
    }
    let name = if kind.name == SMITH {
        "a reflection, such as S11"
    } else {
        "an S-parameter, such as S21"
    };
    Some(format!(
        "it needs two columns of {name}: in dB or as a magnitude with its phase, or its real and imaginary part."
    ))
}

/// The inputs of a new chart of `kind`, one of a network, of the table `source`.
pub(crate) fn inputs(input: &mut Map<String, Value>, kind: &Kind, source: &dyn TableSource) {
    let fields = curve_fields(kind);
    let reference = reference(source.conditions());
    let is_smith = kind.name == SMITH;
    let across = frequency(kind, &fields, source.columns());
    let of_curve = |curve: &Curve<'_>| {
        let mut entry = Map::from_iter([("name".to_owned(), json!(curve.name))]);
        if let Some(across) = across.filter(|_| is_smith) {
            entry.insert("frequency".to_owned(), json!(across.name));
        }
        if !is_smith && curve.is_reflection() {
            entry.insert("reference".to_owned(), json!(reference));
        }
        for (part, column) in curve.pair().into_iter().flatten() {
            if let Some(field) = field(&fields, part.field()) {
                entry.insert(field.name().to_owned(), column_input(field, column, None));
            }
        }
        Value::Object(entry)
    };
    let curves: Vec<Value> = curves(kind, &fields, source.columns()).iter().take(FIRST_MAX).map(of_curve).collect();
    if is_smith {
        input.insert("reference".to_owned(), json!(reference));
    } else if let Some(across) = across {
        input.insert("frequency".to_owned(), json!(across.name));
    }
    if !curves.is_empty() {
        input.insert(list_of(kind).to_owned(), Value::Array(curves));
    }
}

/// The field of `kind` that lists its curves.
fn list_of(kind: &Kind) -> &'static str {
    if kind.name == SMITH { "traces" } else { "curves" }
}

/// What each curve of `kind` takes.
fn curve_fields(kind: &Kind) -> Vec<Field> {
    let list = kind.fields().find(|field| field.name() == list_of(kind)).map(|field| field.takes());
    match list {
        Some(Takes::List(of)) => match *of {
            Takes::Fields(fields) => fields,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn field<'f>(fields: &'f [Field], name: &str) -> Option<&'f Field> {
    fields.iter().find(|field| field.name() == name)
}

/// The column of frequencies: by its unit, else by its name.
fn frequency<'c>(kind: &Kind, fields: &[Field], columns: &'c Columns) -> Option<&'c Column> {
    let own = kind.fields().find(|field| field.name() == "frequency");
    let field = own.or_else(|| field(fields, "frequency").copied())?;
    let fit = |column: &Column| {
        let unit = column.unit.symbol();
        let (is_told, likeness) = (!unit.is_empty(), likeness(&column.name, &field));
        let fits = field.takes_unit(unit) && (is_told || likeness > Likeness::None);
        fits.then_some((likeness, is_told))
    };
    let fitting = numbers(columns)
        .enumerate()
        .filter_map(|(at, column)| Some(((fit(column)?, core::cmp::Reverse(at)), column)));
    fitting.max_by_key(|(fit, _)| *fit).map(|(_, column)| column)
}

/// The curves of `kind` whose two parts are there, in the order of their columns; of a Smith chart the reflections alone.
fn curves<'c>(kind: &Kind, fields: &[Field], columns: &'c Columns) -> Vec<Curve<'c>> {
    let mut found: Vec<Curve<'c>> = Vec::new();
    for column in numbers(columns) {
        let Some((name, ports, part)) = read(column, fields) else {
            continue;
        };
        let at = found.iter().position(|curve| curve.name == name).unwrap_or(found.len());
        if at == found.len() {
            found.push(Curve { name, ports, parts: Vec::new() });
        }
        // of two columns of one part the first one
        if let Some(curve) = found.get_mut(at).filter(|curve| curve.part(part).is_none()) {
            curve.parts.push((part, column));
        }
    }
    found.retain(|curve| curve.pair().is_some() && (kind.name != SMITH || curve.is_reflection()));
    found
}

/// The curve that `column` is of, its ports, and which part it holds; `None` where its name and unit do not say all.
fn read(column: &Column, fields: &[Field]) -> Option<(String, [usize; 2], Part)> {
    let (ports, rest) = parameter(&column.name)?;
    let lower = rest.to_lowercase();
    let words: Vec<&str> = lower.split(|sign: char| !sign.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let part = part(column, &words)?;
    if !field(fields, part.field())?.takes_unit(column.unit.symbol()) {
        return None;
    }
    let is_known = |word: &str| {
        let is_part = PART_WORDS.iter().any(|(_, names)| names.contains(&word));
        is_part || SILENT.contains(&word) || RADIANS.contains(&word)
    };
    let [to, from] = ports;
    let comma = if to > 9 || from > 9 { "," } else { "" };
    let mut name = format!("S{to}{comma}{from}");
    for word in words.iter().filter(|word| !is_known(word)) {
        name.push(' ');
        name.push_str(word);
    }
    Some((name, ports, part))
}

/// Which part `column` holds, whose name has `words` beside the parameter.
fn part(column: &Column, words: &[&str]) -> Option<Part> {
    let unit = column.unit.symbol();
    let has = |names: &[&str]| words.iter().any(|word| names.contains(word));
    let named = PART_WORDS.iter().find(|(_, names)| has(names)).map(|(part, _)| *part);
    let part = match unit {
        "dB" => Part::Decibels,
        unit if ANGLES.contains(&unit) => Part::Degrees,
        // without a unit it would be taken as in degrees
        "" if has(&RADIANS) => return None,
        _ if column.name.contains('|') => named.unwrap_or(Part::Magnitude),
        _ if column.name.contains('\u{2220}') => named.unwrap_or(Part::Degrees),
        _ => named?,
    };
    // a loss is counted the other way; only an imaginary part is turned round by its name
    let is_turned = column.name.trim_start().starts_with(['-', '\u{2212}']);
    (!is_turned || part == Part::Imaginary).then_some(part)
}

/// The ports of the S-parameter that `name` has in it, and the rest of the name: `S21`, `S2,1`, `S2_1`, `S(2,1)`.
fn parameter(name: &str) -> Option<([usize; 2], String)> {
    name.char_indices().filter(|(_, sign)| matches!(sign, 'S' | 's')).find_map(|(at, _)| {
        let (before, own) = name.split_at(at);
        // the end of a word such as `pass21` is none
        if before.chars().next_back().is_some_and(char::is_alphanumeric) {
            return None;
        }
        let (ports, after) = ports(own.get(1..)?)?;
        Some((ports, format!("{before} {after}")))
    })
}

/// The two ports that `text` begins with, and what follows them.
fn ports(text: &str) -> Option<([usize; 2], &str)> {
    let text = text.strip_prefix('_').unwrap_or(text);
    if let Some(inner) = text.strip_prefix(['(', '[']) {
        let (inside, after) = inner.split_once([')', ']'])?;
        let (to, from) = inside.split_once(',')?;
        return Some((pair(to.trim(), from.trim())?, after));
    }
    let (first, after) = digits(text);
    let parted = after.strip_prefix(',').or_else(|| after.strip_prefix('_').filter(|_| first.len() == 1));
    if let Some((second, after)) = parted.map(digits).filter(|(second, _)| !second.is_empty()) {
        return Some((pair(first, second)?, after));
    }
    let (to, from) = first.split_at_checked(1).filter(|_| first.len() == 2)?;
    Some((pair(to, from)?, after))
}

/// The digits that `text` begins with, and what follows them.
fn digits(text: &str) -> (&str, &str) {
    let end = text.find(|sign: char| !sign.is_ascii_digit()).unwrap_or(text.len());
    text.split_at(end)
}

fn pair(to: &str, from: &str) -> Option<[usize; 2]> {
    let ports = [to.parse().ok()?, from.parse().ok()?];
    ports.iter().all(|port| *port > 0).then_some(ports)
}

/// The reference resistance that `conditions` tell, else the usual one, in ohms.
fn reference(conditions: &Conditions) -> f64 {
    let told = conditions.iter().find_map(|condition| match &condition.value {
        ConditionValue::Number { value, unit } if REFERENCES.contains(&plain(&condition.name).as_str()) => {
            // a unit of its own sign, or none
            let is_ohm = unit.is_none() || ["\u{3a9}", "\u{2126}", "ohm", "Ohm"].contains(&unit.symbol());
            (is_ohm && *value > 0.0).then_some(*value)
        }
        _ => None,
    });
    told.unwrap_or(REFERENCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: &str, columns: Vec<Column>) -> Vec<(String, [Part; 2])> {
        let kind = Kind::named(kind).expect("a kind");
        let columns = Columns::new(columns).expect("columns");
        let curves = curves(kind, &curve_fields(kind), &columns);
        curves
            .iter()
            .map(|curve| (curve.name.clone(), curve.pair().expect("a pair").map(|(part, _)| part)))
            .collect()
    }

    #[test]
    fn the_ports_are_read_in_the_ways_they_are_written() {
        for (name, ports, rest) in [
            ("S21", [2, 1], " "),
            ("dB(S(2,1))", [2, 1], "dB( )"),
            ("s_21_dB", [2, 1], " _dB"),
            ("S2_1 re", [2, 1], "  re"),
            ("S10,2", [10, 2], " "),
            ("S[1, 12]", [1, 12], " "),
            ("S21re", [2, 1], " re"),
        ] {
            assert_eq!(parameter(name), Some((ports, rest.to_owned())), "{name}");
        }
        for none in ["pass21", "S2", "S213", "S01", "S(2)", "S", "speed", "s \u{e9}1", "S\u{e9}"] {
            assert_eq!(parameter(none), None, "{none}");
        }
    }

    #[test]
    fn names_and_units_say_the_part() {
        let part_of = |name: &str, unit: &str| {
            let fields = curve_fields(Kind::named(SWEEP).expect("a kind"));
            read(&Column::number(name, unit), &fields).map(|(_, _, part)| part)
        };
        for (name, unit, part) in [
            ("S21", "dB", Part::Decibels),
            ("S21 mag", "dB", Part::Decibels),
            ("dB(S21)", "", Part::Decibels),
            ("S21 phase", "rad", Part::Degrees),
            ("S21", "\u{b0}", Part::Degrees),
            ("Re(S21)", "", Part::Real),
            ("-Im(S21)", "", Part::Imaginary),
            ("|S21|", "", Part::Magnitude),
        ] {
            assert_eq!(part_of(name, unit), Some(part), "{name} in {unit}");
        }
        for (name, unit) in [("S21", ""), ("S21", "MPa"), ("S21 phase rad", ""), ("-S21", "dB"), ("gain", "dB")] {
            assert_eq!(part_of(name, unit), None, "{name} in {unit}");
        }
    }

    #[test]
    fn a_curve_has_two_parts_and_the_rest_of_its_name() {
        let columns = || {
            vec![
                Column::number("f", "GHz"),
                Column::number("S11 dB", "dB"),
                Column::number("S11 deg", "\u{b0}"),
                Column::number("S11 re", ""),
                Column::number("S11 im", ""),
                Column::number("S21 warm", "dB"),
                Column::number("S21 warm phase", "\u{b0}"),
                Column::number("S22", "dB"),
            ]
        };
        let own = ("S11".to_owned(), [Part::Real, Part::Imaginary]);
        let warm = ("S21 warm".to_owned(), [Part::Decibels, Part::Degrees]);
        assert_eq!(found(SWEEP, columns()), [own.clone(), warm]);
        assert_eq!(found(SMITH, columns()), [own], "only what comes back");
    }

    #[test]
    fn a_table_that_lacks_something_says_what() {
        let off = |kind: &str, columns: Vec<Column>| off(Kind::named(kind).expect("a kind"), &Columns::new(columns).expect("columns"));
        let through = || vec![Column::number("S21", "dB"), Column::number("S21 phase", "\u{b0}")];
        assert!(off(SWEEP, through()).expect("off").contains("frequencies"));
        let with = |name: &str, unit: &str| through().into_iter().chain([Column::number(name, unit)]).collect::<Vec<_>>();
        assert_eq!(off(SWEEP, with("x", "MHz")), None);
        assert_eq!(off(SWEEP, with("Frequency", "")), None);
        assert!(off(SMITH, with("x", "MHz")).expect("off").contains("S11"));
    }

    #[test]
    fn the_reference_is_a_condition_of_the_table() {
        use eventfull_dataset::Condition;
        let of = |condition| reference(&Conditions::new(vec![condition]).expect("conditions"));
        assert_eq!(of(Condition::number("Z0", 75.0, "\u{3a9}")), 75.0);
        assert_eq!(of(Condition::number("reference", -10.0, "dBm")), REFERENCE);
        assert_eq!(of(Condition::text("reference", "short")), REFERENCE);
    }
}
