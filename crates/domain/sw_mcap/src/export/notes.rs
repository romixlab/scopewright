//! What is told in metadata records: the clock, the facts, the gaps.

use super::OWN;
use super::time::LogTimes;
use eventfull_export_module::Cell;
use eventfull_export_module::api::{Clock, FactOwned, LossKind, LossOwned, Place, RequestOwned, TrackOwned};
use eventfull_export_module::text::Wording;
use std::collections::BTreeMap;

/// A metadata record: its name and what it holds.
pub(super) type Note = (String, BTreeMap<String, String>);

/// The clock of the file.
pub(super) fn clock(clock: &Clock) -> Note {
    let zero = if clock.wall_zero.is_some() {
        "1970-01-01T00:00:00Z"
    } else {
        "start of the export"
    };
    let rate = clock.ticks_per_second;
    let mut told = BTreeMap::from([
        ("name".to_owned(), "session".to_owned()),
        ("zero".to_owned(), zero.to_owned()),
        ("unit".to_owned(), "ns".to_owned()),
        ("ticks_per_second".to_owned(), format!("{}/{}", rate.num, rate.den)),
    ]);
    if let Some(start) = LogTimes::of(clock).signed(clock.start) {
        told.insert("start".to_owned(), start.to_string());
    }
    (format!("{OWN}clock"), told)
}

/// The facts of the export and of `track`, the stretches not recorded among them. Their times are on the clock of the file.
pub(super) fn facts(request: &RequestOwned, track: &TrackOwned) -> Note {
    let words = Wording::of_export();
    let times = LogTimes::of(&track.clock);
    let mut told = BTreeMap::from([("Title".to_owned(), request.title.clone())]);
    for fact in &request.facts {
        add(&mut told, fact, words.text(Cell::from(&fact.value)));
    }
    for fact in &track.facts {
        let text = match Cell::from(&fact.value) {
            Cell::Time(tick) => times.signed(tick).map(|at| format!("{at} ns")),
            cell => words.text(cell),
        };
        add(&mut told, fact, text);
    }
    (format!("{OWN}facts"), told)
}

/// Adds `fact`, which `text` tells, under its name: with a number where another has that name.
fn add(told: &mut BTreeMap<String, String>, fact: &FactOwned, text: Option<String>) {
    let mut value = text.unwrap_or_else(|| "not recorded".to_owned());
    if !fact.unit.is_empty() {
        value.push(' ');
        value.push_str(&fact.unit);
    }
    let mut name = fact.name.clone();
    let mut number = 2_u32;
    while told.contains_key(&name) {
        name = format!("{} {number}", fact.name);
        number += 1;
    }
    told.insert(name, value);
}

/// That the facts are left out, as the settings say.
pub(super) fn left_out(request: &RequestOwned, track: &TrackOwned) -> Option<LossOwned> {
    let has_any = !request.facts.is_empty() || !track.facts.is_empty();
    has_any.then(|| LossOwned {
        place: Place::Export,
        kind: LossKind::NotHeld,
        text: "The facts of the export are left out, as set: also which stretches were not recorded.".to_owned(),
    })
}
