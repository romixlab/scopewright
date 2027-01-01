//! What an analysis script reads and makes.

use crate::{Steps, Value};
use core::fmt;
use sw_api_types::SessionTime;
use sw_items::script::ScriptItemOwned;
use ww_quantity::{DynQuantity, parse_quantity, same_quantity};
use ww_si::Count;
use ww_si::units::Sample;

/// Most tracks one analysis makes.
pub const TRACKS_MAX: usize = 32;
/// Most values or items on one of them.
pub const MADE_MAX: usize = 1_000_000;
/// Longest symbol of a unit of a made track, in bytes.
pub const UNIT_MAX: usize = 64;

/// Counts work as steps of the script, before it is done; `false` when the script ends instead.
pub type Spend<'s> = &'s dyn Fn(Steps) -> bool;

/// A span of a series in four numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// The least value.
    pub min: f64,
    /// The greatest value.
    pub max: f64,
    /// The mean over the time.
    pub mean: f64,
    /// The samples in the span.
    pub count: Count<Sample, u64>,
    /// One standard deviation of the samples; `None` for one sample, and where the series does not tell.
    pub deviation: Option<f64>,
}

/// How far the samples lie from a mean that a script put on a track (TL-387).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    /// Where the mean is.
    pub at: SessionTime,
    /// The mean itself: another value put at the same time has no spread.
    pub mean: f64,
    /// One standard deviation of the samples it is the mean of.
    pub deviation: f64,
}

/// A crossing of a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    /// When.
    pub at: SessionTime,
    /// Whether the value went up.
    pub rising: bool,
}

/// The series an analysis reads. Each function works over a whole span, so a script loops over spans, not samples.
///
/// What a function reads it counts with its [Spend]. Once that says `false` it stops, and what it gives is of no use.
pub trait Samples: Send + Sync {
    /// From the first sample to the last; `None` for an empty series.
    fn span(&self) -> Option<(SessionTime, SessionTime)>;

    /// The symbol of its unit: `V`.
    fn unit(&self) -> &str;

    /// The series from `from` up to `to`; `None` without a sample there.
    fn stats(&self, from: SessionTime, to: SessionTime, spend: Spend<'_>) -> Option<Stats>;

    /// At most `max` crossings of `level` from `from` up to `to`, in time order. One in a hole of the series is at the
    /// first sample after it.
    fn edges(&self, span: (SessionTime, SessionTime), level: f64, max: usize, spend: Spend<'_>) -> Vec<Edge>;
}

/// What a made track holds.
#[derive(Debug, Clone, PartialEq)]
pub enum MadeData {
    /// Values over time.
    Series {
        /// The symbol of their unit.
        unit: String,
        /// The values, in time order.
        points: Vec<(SessionTime, f64)>,
        /// The spreads of those that are means the app computed, in time order; never one for another value.
        spread: Vec<Spread>,
    },
    /// Items, each with its start and end, in time order.
    Items(Vec<((SessionTime, SessionTime), ScriptItemOwned)>),
}

/// A track an analysis made.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeTrack {
    /// Its name.
    pub name: String,
    /// What it holds.
    pub data: MadeData,
}

/// Why the settings given to an analysis do not fit those its script names.
#[derive(Debug)]
pub enum SettingsError {
    /// They are no JSON.
    Json(serde_json::Error),
    /// They are JSON, but no object of settings by name.
    NoObject,
    /// The script names no such setting.
    Unknown {
        /// The setting.
        key: String,
        /// Those the script names, in its order.
        known: Vec<String>,
    },
    /// A setting is of another kind than the script's own value of it.
    Kind {
        /// The setting.
        key: String,
        /// What the script takes: `a number`.
        wants: String,
    },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "the settings are no JSON: {error}"),
            Self::NoObject => f.write_str("the settings are an object by name, such as {\"level\": \"1.65 V\"}"),
            Self::Unknown { key, known } if known.is_empty() => write!(f, "no setting `{key}`: the script names none"),
            Self::Unknown { key, known } => write!(f, "no setting `{key}`: the script names {}", known.join(", ")),
            Self::Kind { key, wants } => write!(f, "the setting `{key}` is {wants}"),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::NoObject | Self::Unknown { .. } | Self::Kind { .. } => None,
        }
    }
}

/// The settings a script named, `defaults`, with those of the JSON object `given` in their place; an empty text gives
/// none.
///
/// # Errors
///
/// [SettingsError] for a text that is no JSON object, a setting the script does not name and one of another kind.
pub fn settings(defaults: &Value, given: &str) -> Result<Value, SettingsError> {
    if given.trim().is_empty() {
        return Ok(defaults.clone());
    }
    let Value::Map(given) = Value::from_json(serde_json::from_str(given).map_err(SettingsError::Json)?) else {
        return Err(SettingsError::NoObject);
    };
    let none = Vec::new();
    let named = match defaults {
        Value::Map(named) => named,
        _ => &none,
    };
    merged(named, given, "").map(Value::Map)
}

/// `named` with the values of `given` in their place, `path` before each name of an error.
fn merged(named: &[(String, Value)], given: Vec<(String, Value)>, path: &str) -> Result<Vec<(String, Value)>, SettingsError> {
    let mut all = named.to_vec();
    for (name, value) in given {
        let key = format!("{path}{name}");
        let Some((_, held)) = all.iter_mut().find(|(known, _)| *known == name) else {
            let known = named.iter().map(|(name, _)| format!("{path}{name}")).collect();
            return Err(SettingsError::Unknown { key, known });
        };
        *held = replaced(held, value, key)?;
    }
    Ok(all)
}

/// `given` in the place of `held`, the value of setting `key`.
fn replaced(held: &Value, given: Value, key: String) -> Result<Value, SettingsError> {
    let wants = match (held, given) {
        // a setting without a value of its own takes any
        (Value::Unit, given) => return Ok(given),
        (Value::Map(named), Value::Map(given)) => return merged(named, given, &format!("{key}.")).map(Value::Map),
        (Value::Quantity(held), Value::Text(text)) => match read_as(held, &text) {
            Some(quantity) => return Ok(Value::quantity(quantity)),
            None => a_quantity(held),
        },
        (Value::Text(held), Value::Text(text)) => match written_quantity(held) {
            Some(held) if read_as(&held, &text).is_none() => a_quantity(&held),
            _ => return Ok(Value::Text(text)),
        },
        #[expect(clippy::cast_precision_loss, reason = "a whole number given where the script takes any number")]
        (Value::Float(_), Value::Integer(whole)) => return Ok(Value::Float(whole as f64)),
        (Value::Flag(_), given @ Value::Flag(_))
        | (Value::Integer(_), given @ Value::Integer(_))
        | (Value::Float(_), given @ Value::Float(_))
        | (Value::List(_), given @ Value::List(_)) => return Ok(given),
        (Value::Text(held), _) => written_quantity(held).map_or_else(|| "a text".to_owned(), |held| a_quantity(&held)),
        (held, _) => kind_of(held).to_owned(),
    };
    Err(SettingsError::Kind { key, wants })
}

/// The quantity `text` writes; none for a text that is no number with a unit.
fn written_quantity(text: &str) -> Option<DynQuantity> {
    parse_quantity(text.trim(), None).ok().filter(|quantity| !quantity.symbol().is_empty())
}

/// The quantity `text` writes, when it is of the kind of `held`.
fn read_as(held: &DynQuantity, text: &str) -> Option<DynQuantity> {
    written_quantity(text).filter(|read| same_quantity(&read.unit, &held.unit))
}

fn a_quantity(like: &DynQuantity) -> String {
    format!("a number with its unit, such as \"{}\"", crate::decimal::written(like))
}

/// What a setting that holds `value` takes.
const fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Unit => "any value",
        Value::Flag(_) => "true or false",
        Value::Integer(_) => "a whole number",
        Value::Float(_) => "a number",
        Value::Text(_) => "a text",
        Value::Bytes(_) => "the script's own bytes",
        Value::List(_) => "a list",
        Value::Map(_) => "an object by name",
        Value::Quantity(_) => "a number with its unit",
        Value::Time(_) => "the script's own time",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named() -> Value {
        Value::Map(vec![
            ("level".to_owned(), Value::Text("1.65 V".to_owned())),
            ("count".to_owned(), Value::Integer(3)),
            ("part".to_owned(), Value::Float(0.5)),
        ])
    }

    fn refused(given: &str) -> String {
        settings(&named(), given).expect_err("it does not fit").to_string()
    }

    #[test]
    fn a_given_setting_takes_the_place_of_the_scripts() {
        assert_eq!(settings(&named(), "").expect("none given"), named(), "the script's own stay");
        let Value::Map(all) = settings(&named(), r#"{"level": "900 mV", "part": 1}"#).expect("they fit") else {
            panic!("settings by name");
        };
        assert_eq!(all[0].1, Value::Text("900 mV".to_owned()));
        assert_eq!(all[1].1, Value::Integer(3), "one not given stays");
        assert_eq!(all[2].1, Value::Float(1.0), "a whole number is a number");
    }

    #[test]
    fn a_setting_the_script_does_not_name_is_refused_with_its_name() {
        let why = refused(r#"{"leevl": "1 V"}"#);
        assert!(why.contains("`leevl`") && why.contains("level, count, part"), "{why}");
        let why = settings(&Value::Unit, r#"{"level": 1}"#).expect_err("it names none").to_string();
        assert!(why.contains("`level`"), "{why}");
    }

    #[test]
    fn a_setting_of_another_kind_is_refused_with_its_name() {
        for given in [r#"{"level": "2 s"}"#, r#"{"level": "high"}"#, r#"{"level": 2}"#] {
            let why = refused(given);
            assert!(why.contains("`level`") && why.contains("1.65 V"), "{given}: {why}");
        }
        assert!(refused(r#"{"count": 1.5}"#).contains("`count` is a whole number"));
    }

    #[test]
    fn settings_that_are_no_object_are_refused() {
        assert!(matches!(settings(&named(), "{"), Err(SettingsError::Json(_))));
        assert!(matches!(settings(&named(), "[1]"), Err(SettingsError::NoObject)));
    }
}
