//! What each lane's head says on its facts line (TL-320): a result lane its settings, a lane of a type the app knows
//! what its items are, an imported sound what its file said, any other numbers their unit and rate. No line names a type of
//! the code. Lanes of one name begin with what their sources tell them apart by.

mod apart;
mod units;
mod words;

use eventfull_timeline::widget::{ComputedOver, HeadFacts, Timeline};
use eventfull_view::decode::Decoders;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_capture::eventfull_store::{LaneTrack, Store, TrackFacts, Tracks};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_describe::Describers;
use sw_jobs::heads::Head;

use words::{BETWEEN, Reader, Words};

/// The facts a timeline was given, so that only what changed is given again.
#[derive(Debug, Default)]
pub(crate) struct Facts {
    /// Tell what the items of each type are.
    describers: Arc<Describers>,
    /// Read the units that only an item tells.
    decoders: Arc<Decoders>,
    /// The version of the tracks [Self::known] was read at.
    version: Option<u64>,
    /// What the lanes of the tracks say by their items.
    known: BTreeMap<LaneTrack, Words>,
    /// The unit of each lane of a number whose item was read, empty for a plain number.
    units: BTreeMap<LaneTrack, String>,
    /// The lanes of numbers whose item was not read yet.
    unread: Vec<LaneTrack>,
    /// What the result lanes said when last given.
    results: Vec<Head>,
    /// What each lane's head was given.
    given: BTreeMap<LaneTrack, HeadFacts>,
}

impl Facts {
    /// The facts of a timeline whose items `describers` tell, none given yet.
    pub(crate) fn new(describers: Arc<Describers>) -> Self {
        Self { describers, ..Self::default() }
    }

    /// The facts of a timeline over the session of `commands`, none given yet.
    pub(crate) fn of_session(commands: &Commands) -> Self {
        Self {
            describers: Arc::clone(commands.describers()),
            decoders: Arc::new(commands.item_decoders()),
            ..Self::default()
        }
    }

    /// `last`, those of the timeline that `timeline` goes on for: its heads say at its first frame what the last one's said,
    /// and all is read again once its tracks are. Without them, [Self::of_session] of `commands`.
    pub(crate) fn going_on(last: Option<Self>, timeline: &mut Timeline, commands: &Commands) -> Self {
        let Some(last) = last else { return Self::of_session(commands) };
        for (lane, facts) in &last.given {
            timeline.set_head_facts(*lane, Some(facts.clone()));
        }
        Self { version: None, ..last }
    }

    /// Gives `timeline`, over `store`, what its lanes say, `results` those of the result lanes, and the span a result
    /// lane covers alone, outside which it is drawn as not computed (TL-361); whether a lane says
    /// something new, so that it is drawn again. A lane that went needs no such frame.
    pub(crate) fn give(&mut self, timeline: &mut Timeline, store: &Store, results: &[Head]) -> bool {
        let tracks = Arc::clone(timeline.tracks());
        let is_new = self.version != Some(tracks.version());
        if is_new {
            self.version = Some(tracks.version());
            // a track may have got its first item since
            self.units.retain(|lane, unit| !unit.is_empty() && tracks.field(*lane).is_some());
            let fields = tracks.facts().map(|track| track.lane()).filter(|lane| tracks.field(*lane).is_some());
            self.unread = fields.filter(|lane| !self.units.contains_key(lane)).collect();
        }
        let is_told = self.read_units(timeline, (store, &tracks));
        if !is_new && !is_told && self.results == results {
            return false;
        }
        if is_new || is_told {
            self.known = self.read(store, &tracks);
        }
        let computed = results.iter().filter_map(computed_over).collect();
        timeline.set_computed_over(computed);
        self.results = results.to_vec();
        let now = self.said(store, &tracks);
        let gone = self.given.keys().filter(|lane| !now.contains_key(lane));
        for lane in gone {
            timeline.set_head_facts(*lane, None);
        }
        let news = news(&self.given, &now);
        let is_changed = !news.is_empty();
        for (lane, facts) in news {
            timeline.set_head_facts(lane, Some(facts.clone()));
        }
        self.given = now;
        is_changed
    }

    /// Reads the units of the lanes that `timeline` draws a value on for the first time; whether there were any.
    fn read_units(&mut self, timeline: &Timeline, (store, tracks): (&Store, &Tracks)) -> bool {
        let drawn = units::drawn(timeline, self.unread.iter());
        if drawn.is_empty() {
            return false;
        }
        self.unread.retain(|lane| !drawn.contains(lane));
        self.units.extend(units::read(store, &self.decoders, (tracks, drawn)));
        true
    }

    /// What the lanes of `tracks` say by their items. One whose run does not read now says what it said before.
    fn read(&self, store: &Store, tracks: &Tracks) -> BTreeMap<LaneTrack, Words> {
        let reader = self.reader(store, tracks);
        let words = |track: &TrackFacts| {
            let before = || self.known.get(&track.lane()).cloned();
            reader.words(track).or_else(before).unwrap_or_else(|| words::unread(track))
        };
        tracks.facts().map(|track| (track.lane(), words(track))).collect()
    }

    /// What the head of each lane says: what the lane is known to hold or how it was made, after what tells it from the others
    /// of its name.
    fn said(&self, store: &Store, tracks: &Tracks) -> BTreeMap<LaneTrack, HeadFacts> {
        let mut words = self.known.clone();
        words.extend(self.results.iter().map(|head| (LaneTrack::from(head.track), of_result(head))));
        let mut apart = apart::apart(&words, &self.reader(store, tracks));
        let said = |(lane, words): (LaneTrack, Words)| {
            let text = line(apart.remove(&lane).unwrap_or_default(), &words);
            (lane, HeadFacts { text, ..words.card })
        };
        words.into_iter().map(said).collect()
    }

    fn reader<'a>(&'a self, store: &'a Store, tracks: &'a Tracks) -> Reader<'a> {
        Reader { store, tracks, describers: &self.describers, units: &self.units }
    }
}

/// The lanes that say something in `now` which they did not say in `given`.
fn news<'n>(given: &BTreeMap<LaneTrack, HeadFacts>, now: &'n BTreeMap<LaneTrack, HeadFacts>) -> Vec<(LaneTrack, &'n HeadFacts)> {
    let said = now.iter().filter(|(lane, facts)| given.get(lane) != Some(facts));
    said.map(|(lane, facts)| (*lane, facts)).collect()
}

/// The line of a head: what tells the lane apart, what it holds and what follows, each once.
fn line(apart: Vec<String>, words: &Words) -> String {
    let mut told: Vec<&str> = Vec::new();
    for fact in apart.iter().chain([&words.what]).chain(&words.more) {
        if !fact.is_empty() && !told.contains(&fact.as_str()) {
            told.push(fact);
        }
    }
    told.join(BETWEEN)
}

/// What a result lane says: its settings.
fn of_result(head: &Head) -> Words {
    Words {
        what: head.text.clone(),
        more: Vec::new(),
        card: HeadFacts {
            title: head.title.clone(),
            rows: words::rows(head.rows.iter().cloned()),
            note: head.note.clone(),
            ..HeadFacts::default()
        },
    }
}

/// The span the lane of `head` covers alone, with its words; `None` for one over its whole track.
fn computed_over(head: &Head) -> Option<(LaneTrack, ComputedOver)> {
    let (span, text) = head.over.as_ref()?;
    let span = TickSpan::new(Tick(span.start.raw()), Tick(span.end.raw()))?;
    Some((head.track.into(), ComputedOver { span, text: text.clone() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::TrackId;

    fn saying(lanes: &[(u64, &str)]) -> BTreeMap<LaneTrack, HeadFacts> {
        let said = |text: &str| HeadFacts { text: text.to_owned(), ..HeadFacts::default() };
        lanes.iter().map(|(track, text)| (LaneTrack::from(TrackId(*track)), said(text))).collect()
    }

    #[test]
    fn a_lane_that_went_is_no_news() {
        let given = saying(&[(1, "A"), (2, "V")]);
        assert!(news(&given, &saying(&[(1, "A")])).is_empty(), "the other says what it said");
        assert!(news(&given, &BTreeMap::new()).is_empty(), "nothing is left to say");
        let now = saying(&[(1, "mA"), (2, "V"), (3, "W")]);
        let told: Vec<_> = news(&given, &now).into_iter().map(|(_, facts)| facts.text.as_str()).collect();
        assert_eq!(told, ["mA", "W"], "one says something else, and one is new");
    }

    #[test]
    fn a_line_says_each_fact_once() {
        let words = Words {
            what: "A".to_owned(),
            more: vec!["1 kS/s".to_owned(), "left".to_owned()],
            ..Words::default()
        };
        assert_eq!(line(vec!["left".to_owned(), String::new()], &words), "left \u{b7} A \u{b7} 1 kS/s");
    }
}
