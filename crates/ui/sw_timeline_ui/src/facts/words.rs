//! What a lane holds in words a person uses: what its items are, or the unit and the rate of its numbers. Never the name of
//! a type in code, which stands in the card of the line.

use eventfull_timeline::widget::{HeadFact, HeadFacts};
use eventfull_view::inspect::words::{facts_line, item_type_name, kind_name, unit_symbol};
use std::collections::BTreeMap;
use sw_api::sw_api_types::eventfull_core::ItemsOwned;
use sw_capture::Clock;
use sw_capture::eventfull_store::{FieldFacts, LaneTrack, Store, TrackFacts, TrackShape, Tracks};
use sw_decode::OUTPUT_DIMENSION;
use sw_describe::Describers;
use sw_items::sound::SoundSourceOwned;
use ww_tape::TrackDefOwned;

use super::apart::source_of;

/// The dimension that names the bus a track's items are of.
const BUS_DIMENSION: &str = "bus";
/// What a series says of its channels where it has one, as every lane of a number has.
const ONE_CHANNEL: &str = "1 ch";
/// Between two facts of a line.
pub(super) const BETWEEN: &str = " \u{b7} ";

/// What a lane says by what it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Words {
    /// What it holds: `I2C transactions`, `A`. Two lanes of one name that say the same here are told apart by their sources.
    pub(super) what: String,
    /// What follows, such as a rate.
    pub(super) more: Vec<String>,
    /// The card over the line; its text is made of the rest.
    pub(super) card: HeadFacts,
}

/// What the words of a lane are read from.
pub(super) struct Reader<'a> {
    pub(super) store: &'a Store,
    pub(super) tracks: &'a Tracks,
    /// Tell what the items of each type are.
    pub(super) describers: &'a Describers,
    /// The units that only the values of a lane tell.
    pub(super) units: &'a BTreeMap<LaneTrack, String>,
}

impl Reader<'_> {
    /// What the lane of `facts` says; `None` while its run does not read.
    pub(super) fn words(&self, facts: &TrackFacts) -> Option<Words> {
        if let Some(field) = self.tracks.field(facts.lane()) {
            return Some(self.of_field(facts, field));
        }
        let described = self.store.described(facts.run).ok()?;
        let def = described.track_by_id(facts.id)?;
        let sound = || sw_sound::source_of(described.run.as_ref()?);
        match &def.items {
            ItemsOwned::Numbers { .. } => Some(match sound() {
                Some(source) => of_sound(&source),
                None => self.of_numbers(facts, def, self.tracks.clock_of(facts, &described).as_deref()),
            }),
            ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. } => {
                let holds = self.describers.of(item.krate.crate_id.as_str(), item.path.as_str()).and_then(|told| told.holds());
                Some(holds.map_or_else(|| self.of_items(facts, def), |holds| of_described(facts, (holds.text, holds.hover))))
            }
            _ => Some(self.of_items(facts, def)),
        }
    }

    /// The lane of a number in the items of a track: whose number it is where its own name is only `value`, and its unit. Items
    /// that are the number say the unit, else their source.
    fn of_field(&self, facts: &TrackFacts, field: &FieldFacts) -> Words {
        let items = field.stored();
        let output = items.dimensions.iter().find(|(name, _)| name == OUTPUT_DIMENSION).map(|(_, output)| output);
        let owner = output.or_else(|| items.path.last().filter(|_| !field.path.is_empty()));
        let unit = self.units.get(&facts.lane()).filter(|unit| !unit.is_empty());
        let what = owner.or(unit).cloned().or_else(|| source_of(facts, self));
        Words {
            what: what.unwrap_or_else(|| "numbers".to_owned()),
            more: unit.cloned().into_iter().collect(),
            card: HeadFacts {
                note: format!("A number in each item of {}.", items.display),
                ..HeadFacts::default()
            },
        }
    }

    /// A series of numbers no file says more of: its unit, else its source, then its rate and its channels.
    fn of_numbers(&self, facts: &TrackFacts, def: &TrackDefOwned, clock: Option<&Clock>) -> Words {
        let line = facts_line(def, clock);
        let mut told: Vec<&str> = line.split(BETWEEN).collect();
        // the last says how a number is stored
        told.pop();
        told.retain(|fact| *fact != ONE_CHANNEL);
        let unit = facts.values.as_ref().and_then(|values| values.unit.as_ref()).map(unit_symbol);
        let what = unit.filter(|unit| !unit.is_empty()).or_else(|| source_of(facts, self));
        let what = what.unwrap_or_else(|| if told.is_empty() { "numbers".to_owned() } else { String::new() });
        Words {
            what,
            more: told.into_iter().map(str::to_owned).collect(),
            card: stored_as(def),
        }
    }

    /// Items of a type the app says nothing of: their kind, and their source.
    fn of_items(&self, facts: &TrackFacts, def: &TrackDefOwned) -> Words {
        Words {
            what: kind_name(def).to_owned(),
            more: source_of(facts, self).into_iter().collect(),
            card: stored_as(def),
        }
    }
}

/// What a lane says while its run does not read and nothing was said of it before.
pub(super) fn unread(facts: &TrackFacts) -> Words {
    let what = match facts.kind {
        TrackShape::Events { .. } => "events",
        TrackShape::Series { .. } | TrackShape::Grid { .. } => "numbers",
    };
    Words { what: what.to_owned(), ..Words::default() }
}

/// A sound: what its file or its sound card said.
fn of_sound(source: &SoundSourceOwned) -> Words {
    Words {
        what: sw_sound::facts_text(source),
        more: Vec::new(),
        card: HeadFacts {
            title: "Sound".to_owned(),
            rows: rows(sw_sound::source_text(source).file),
            note: "As the file or the sound card said it.".to_owned(),
            ..HeadFacts::default()
        },
    }
}

/// Items of a type the app describes as `text` and, on hover, `hover`, and their bus where the lane's name lacks it.
fn of_described(facts: &TrackFacts, (text, hover): (&str, &str)) -> Words {
    let bus = facts.dimensions.iter().find(|(name, _)| name == BUS_DIMENSION);
    let what = match bus.filter(|(_, bus)| !facts.path.contains(bus)) {
        Some((_, bus)) => format!("{text}{BETWEEN}{bus}"),
        None => text.to_owned(),
    };
    Words {
        what,
        more: Vec::new(),
        card: HeadFacts { note: hover.to_owned(), ..HeadFacts::default() },
    }
}

/// The card of a lane whose type the app does not know: the type, for the person who made it.
fn stored_as(def: &TrackDefOwned) -> HeadFacts {
    HeadFacts {
        rows: rows([("stored as".to_owned(), item_type_name(def))]),
        ..HeadFacts::default()
    }
}

/// `named`, name and value each, as a card's rows.
pub(super) fn rows(named: impl IntoIterator<Item = (String, String)>) -> Vec<HeadFact> {
    named.into_iter().map(|(name, value)| HeadFact { name, value, unit: String::new() }).collect()
}
