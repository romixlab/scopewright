//! What the finished result of a check says.

use sw_api_types::SessionTime;
use sw_capture::{ClockPlace, Tick};
use sw_items::script::{FieldValueOwned, ScriptItemOwned, Verdict};
use sw_script_api::{CHECK_WORD_MAX, CheckFoundOwned, MESSAGE_MAX, ScriptErrorOwned, TextPlace};
use sw_session_host::calls::cut;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The field of an item that holds the value there.
const VALUE: &str = "value";
/// The field of an item that holds the limit it broke.
const LIMIT: &str = "limit";

/// The first place that is not as it should be, on the clock of its run.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    tick: i64,
    value: String,
    limit: String,
}

/// What a finished result says. Its run never changes, so it is read once.
#[derive(Clone, Debug, Default)]
pub(crate) struct Said {
    pub(crate) bad: Count<Item, u64>,
    pub(crate) first: Option<Place>,
    pub(crate) has_data: bool,
}

/// What the parts of a result say together, each with the place of its clock on the session's.
pub(crate) fn summed(parts: &[(Said, ClockPlace)]) -> CheckFoundOwned {
    let at = |(said, clock): &(Said, ClockPlace)| {
        let place = said.first.clone()?;
        Some((clock.to_session(Tick(place.tick)).0, place))
    };
    if let Some((first, place)) = parts.iter().filter_map(at).min_by_key(|(at, _)| *at) {
        return CheckFoundOwned::Bad {
            count: Count::new(parts.iter().map(|(said, _)| said.bad.get()).sum()),
            first: SessionTime::new(Nanos::new(first)),
            value: word(&place.value),
            limit: word(&place.limit),
        };
    }
    if parts.iter().any(|(said, _)| said.has_data) {
        CheckFoundOwned::Ok
    } else {
        CheckFoundOwned::Nothing
    }
}

impl Said {
    /// Takes the item `shown` at `tick`.
    pub(crate) fn take(&mut self, tick: i64, shown: &ScriptItemOwned) {
        if shown.verdict != Verdict::Bad {
            return;
        }
        self.bad = Count::new(self.bad.get().saturating_add(1));
        if self.first.as_ref().is_none_or(|first| tick < first.tick) {
            let field = |name: &str| shown.values.iter().find(|field| field.name.as_str() == name).map(|field| text(&field.value));
            self.first = Some(Place {
                tick,
                value: field(VALUE).unwrap_or_default(),
                limit: field(LIMIT).unwrap_or_default(),
            });
        }
    }
}

/// The value of a field in words, with its unit.
fn text(value: &FieldValueOwned) -> String {
    let with_unit = |value: String, unit: &str| if unit.is_empty() { value } else { format!("{value} {unit}") };
    match value {
        FieldValueOwned::Flag(true) => "yes".to_owned(),
        FieldValueOwned::Flag(false) => "no".to_owned(),
        FieldValueOwned::Integer { value, unit } => with_unit(value.to_string(), unit),
        FieldValueOwned::Number { value, unit } => with_unit(value.to_string(), unit),
        FieldValueOwned::Text(text) => text.to_string(),
        FieldValueOwned::Unknown(_) => "a value of a newer version".to_owned(),
    }
}

fn word(text: &str) -> MaxLen<String, CHECK_WORD_MAX> {
    MaxLen::new(cut(text, CHECK_WORD_MAX).to_owned()).expect("cut to CHECK_WORD_MAX")
}

/// The error of a script as its job says it, `line 3: why`, with its line.
pub(crate) fn error(text: &str) -> CheckFoundOwned {
    let placed = text.strip_prefix("line ").and_then(|rest| rest.split_once(": "));
    let placed = placed.and_then(|(line, why)| Some((line.parse().ok()?, why)));
    let (at, why) = placed.map_or((None, text), |(line, why)| (Some(TextPlace { line, column: 1 }), why));
    let message = MaxLen::new(cut(why, MESSAGE_MAX).to_owned()).expect("cut to MESSAGE_MAX");
    CheckFoundOwned::Error(ScriptErrorOwned { at, message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::script::ScriptFieldOwned;

    fn time(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    #[test]
    fn an_empty_result_passes_only_with_data() {
        let empty = Said::default();
        let full = Said { has_data: true, ..Said::default() };
        assert_eq!(summed(&[(empty.clone(), ClockPlace::SESSION)]), CheckFoundOwned::Nothing);
        assert_eq!(summed(&[(empty, ClockPlace::SESSION), (full, ClockPlace::SESSION)]), CheckFoundOwned::Ok);
    }

    #[test]
    fn the_first_bad_place_of_all_runs_is_told() {
        let item = |verdict, value: &str| ScriptItemOwned {
            title: MaxLen::new("too high".to_owned()).expect("short"),
            verdict,
            values: MaxLen::new(vec![ScriptFieldOwned {
                name: MaxLen::new(VALUE.to_owned()).expect("short"),
                value: FieldValueOwned::Text(MaxLen::new(value.to_owned()).expect("short")),
            }])
            .expect("few"),
            bytes: MaxLen::default(),
        };
        let (mut one, mut other) = (Said::default(), Said::default());
        one.take(5, &item(Verdict::Ok, "4 V"));
        one.take(50, &item(Verdict::Bad, "7 V"));
        one.take(30, &item(Verdict::Bad, "6 V"));
        other.take(10, &item(Verdict::Bad, "8 V"));
        let CheckFoundOwned::Bad { count, first, value, limit } =
            summed(&[(one, ClockPlace::SESSION), (other, ClockPlace::starting_at(Tick(100)))])
        else {
            panic!("bad");
        };
        assert_eq!((count.get(), first, value.as_str(), limit.as_str()), (3, time(30), "6 V", ""));
    }

    #[test]
    fn an_error_keeps_its_line() {
        let CheckFoundOwned::Error(at_line) = error("line 3: not a word it knows") else {
            panic!("an error");
        };
        assert_eq!(
            (at_line.at, at_line.message.as_str()),
            (Some(TextPlace { line: 3, column: 1 }), "not a word it knows")
        );
        let CheckFoundOwned::Error(other) = error("line up: the inputs") else {
            panic!("an error");
        };
        assert_eq!((other.at, other.message.as_str()), (None, "line up: the inputs"));
    }
}
