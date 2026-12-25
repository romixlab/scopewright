//! What a person reads beside a field: its name in words, its doc comment, and the unit and the range of its type.

use eventfull_module_api::misleads;
use ww_numeric::{NumericAnyTypeOwned, NumericBaseType, NumericValue, SubTypeKindOwned};
use ww_self::units::{NumBounds, Wrapper, bounds_of, storage_of, wrapper_of};
use ww_self::{ApiBundleOwned, GenericArgOwned, TypeOwned};

/// A part of a name with none of them is an abbreviation.
const VOWELS: [char; 12] = ['a', 'e', 'i', 'o', 'u', 'y', 'A', 'E', 'I', 'O', 'U', 'Y'];

/// What the type of a number, a quantity or a text says of its values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hint {
    /// The unit a number without one is in: "ms"; empty for none.
    pub unit: String,
    /// The values it takes, with their unit: "1 to 5000 ms", or how long a text may be: "up to 64 bytes"; empty
    /// where the type sets no useful limit.
    pub range: String,
    /// The least number it takes, without its unit; empty where the type sets none that is of use.
    pub least: String,
    /// The greatest number it takes, as [Self::least].
    pub most: String,
}

/// The name of a field in words: "Decimal mark" for `decimal_mark`.
pub fn words(name: &str) -> String {
    let spaced = name.strip_prefix("r#").unwrap_or(name).replace('_', " ");
    let mut chars = spaced.trim().chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// The name of a variant in words: "No parity" for `NoParity`. A part without a vowel is an abbreviation, and those beside
/// each other are one: "CRLF" for `CrLf`.
pub fn label(name: &str) -> String {
    let mut text = String::new();
    let mut after_short = false;
    for part in capitalised(name.strip_prefix("r#").unwrap_or(name)) {
        let short = part.chars().count() == 1 || part.is_ascii() && !part.contains(VOWELS);
        if !text.is_empty() && !(short && after_short) {
            text.push(' ');
        }
        if short {
            text.push_str(&part.to_uppercase());
        } else if text.is_empty() || part.chars().filter(|c| c.is_uppercase()).count() > 1 {
            text.push_str(&part);
        } else {
            text.push_str(&part.to_lowercase());
        }
        after_short = short;
    }
    text
}

/// The parts of `name`, each from its first capital on; capitals beside each other are of one part.
fn capitalised(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for c in name.chars() {
        match parts.last_mut() {
            Some(part) if !c.is_uppercase() || part.ends_with(char::is_uppercase) => part.push(c),
            _ => parts.push(c.to_string()),
        }
    }
    parts
}

/// The doc comment `lines` as a person reads it: without the space after each `///`, the lines of a paragraph joined,
/// and without the characters that mislead.
pub fn docs(lines: &[String]) -> String {
    let mut text = String::new();
    for line in lines.iter().flat_map(|line| line.split('\n')) {
        let line = line.trim();
        if line.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str("\n\n");
            }
            continue;
        }
        if !text.is_empty() && !text.ends_with('\n') {
            // an item of a list starts a line of its own
            text.push(if line.starts_with("- ") { '\n' } else { ' ' });
        }
        text.extend(line.chars().filter(|c| !misleads(*c)));
    }
    text.truncate(text.trim_end().len());
    text
}

impl Hint {
    /// What `ty` says of its values.
    pub(super) fn of(ty: &TypeOwned, model: &ApiBundleOwned) -> Self {
        let unit = unit_of(ty, model);
        let ends = ends_of(ty, model);
        let range = ends.as_ref().map(|ends| ends.text(&unit));
        let range = range.or_else(|| text_max(ty, model).map(|most| format!("up to {most} bytes")));
        let Ends { least, most } = ends.unwrap_or_default();
        Self {
            unit,
            range: range.unwrap_or_default(),
            least: least.unwrap_or_default(),
            most: most.unwrap_or_default(),
        }
    }
}

/// The most bytes of a text of type `ty`; `None` for one without a limit and for any other type.
fn text_max(ty: &TypeOwned, model: &ApiBundleOwned) -> Option<u32> {
    let most = ty.max_len(model).ok()??;
    super::is_string(ty, model).then_some(most)
}

/// The unit a plain number of type `ty` is in; empty for none.
fn unit_of(ty: &TypeOwned, model: &ApiBundleOwned) -> String {
    let fixed = ww_quantity::fixed_of(ty, model).map(|fixed| fixed.symbol());
    let unit = fixed.or_else(|| ww_quantity::unit_of(ty, model).map(|unit| unit.symbol()));
    let unit = unit.or_else(|| ww_quantity::count_of(ty, model)?.named_symbol());
    unit.unwrap_or_default().chars().filter(|c| !misleads(*c)).collect()
}

/// The least and the most value of a type, where it has them.
#[derive(Default)]
struct Ends {
    least: Option<String>,
    most: Option<String>,
}

impl Ends {
    fn whole((least, most): (i128, i128)) -> Self {
        Self { least: Some(least.to_string()), most: Some(most.to_string()) }
    }

    /// The bounds a type declares, and those of the number it stores where it declares none.
    fn within(bounds: &NumBounds, stored: Self) -> Self {
        Self {
            least: bounds.min.map(|end| end.to_string()).or(stored.least),
            most: bounds.max.map(|end| end.to_string()).or(stored.most),
        }
    }

    /// "1 to 5000 ms"; empty without an end.
    fn text(&self, unit: &str) -> String {
        let text = match (&self.least, &self.most) {
            (Some(least), Some(most)) => format!("{least} to {most} {unit}"),
            (Some(least), None) => format!("from {least} {unit}"),
            (None, Some(most)) => format!("up to {most} {unit}"),
            (None, None) => String::new(),
        };
        text.trim_end().to_owned()
    }
}

/// The ends of the values of `ty`; `None` for a type without a range a person can use.
fn ends_of(ty: &TypeOwned, model: &ApiBundleOwned) -> Option<Ends> {
    if let Some(wrapper) = wrapper_of(ty, model) {
        return ends_in(&wrapper, model);
    }
    match ty.get_in_line(model).ok()? {
        TypeOwned::NumericAny(NumericAnyTypeOwned::Base(base)) => whole(base).map(Ends::whole),
        TypeOwned::NumericAny(NumericAnyTypeOwned::SubType { kind: SubTypeKindOwned::ValidRange { start, end }, .. }) => {
            Some(Ends { least: Some(number(start)), most: Some(number(end)) })
        }
        // the bounds of a `Quantity<U, B>` are its second argument
        TypeOwned::Struct(item) if ww_quantity::unit_of(ty, model).is_some() => match item.instance_of.as_ref()?.args.get(1)? {
            GenericArgOwned::Type(bounds) => Some(Ends::within(&bounds_of(bounds, model).ok()?, Ends::default())),
            _ => None,
        },
        _ => None,
    }
}

/// [ends_of] a number in a type of its own: a scaled one, an index, a sequence number.
fn ends_in(wrapper: &Wrapper<'_>, model: &ApiBundleOwned) -> Option<Ends> {
    let stored = |storage| storage_of(storage, model).ok().and_then(|base| whole(&base)).map(Ends::whole).unwrap_or_default();
    match wrapper {
        Wrapper::Fixed { storage, bounds, .. } | Wrapper::Index { storage, bounds, .. } => {
            Some(Ends::within(&bounds_of(bounds, model).ok()?, stored(storage)))
        }
        Wrapper::IndexFrom1 { storage, bounds, .. } => {
            let from_one = Ends { least: Some("1".to_owned()), ..stored(storage) };
            Some(Ends::within(&bounds_of(bounds, model).ok()?, from_one))
        }
        Wrapper::Seq { storage, .. } => Some(stored(storage)),
        Wrapper::Coded { .. } | Wrapper::Point { .. } => None,
    }
}

fn number(value: &NumericValue) -> String {
    value.to_i128().map_or_else(|| value.to_f64().to_string(), |whole| whole.to_string())
}

/// The bits of a whole number and whether it has a sign; `None` for a type whose ends say nothing to a person.
fn bits_of(base: &NumericBaseType) -> Option<(u32, bool)> {
    Some(match base {
        NumericBaseType::Nibble => (4, false),
        NumericBaseType::U8 => (8, false),
        NumericBaseType::U16 => (16, false),
        NumericBaseType::U32 | NumericBaseType::UNib32 => (32, false),
        NumericBaseType::I8 => (8, true),
        NumericBaseType::I16 => (16, true),
        NumericBaseType::I32 => (32, true),
        NumericBaseType::UB(bits) => (u32::from(bits.0), false),
        NumericBaseType::IB(bits) => (u32::from(bits.0), true),
        _ => return None,
    })
}

/// The ends of a whole number of at most 32 bits. Those of a wider one say nothing to a person.
fn whole(base: &NumericBaseType) -> Option<(i128, i128)> {
    let (bits, signed) = bits_of(base)?;
    if !(1..=32).contains(&bits) {
        return None;
    }
    Some(if signed {
        let half = 1_i128 << (bits - 1);
        (-half, half - 1)
    } else {
        (0, (1_i128 << bits) - 1)
    })
}
