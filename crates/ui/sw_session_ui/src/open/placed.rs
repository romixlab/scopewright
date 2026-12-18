//! Where the last drop on a sound lane placed its files (FILE-4), on the bottom bar: their name, a choice of the
//! place, and Keep. Another place moves them there: their runs are removed and the files opened again so. The
//! choice waits while a file is still read, and goes with Keep or the next drop.

use super::model::How;
use std::path::PathBuf;
use sw_api::sw_api_types::{RunId, SessionTime, TrackRef};
use sw_api::sw_session_api::{JobId, OntoStart};
use ve_dash::Item;
use ve_theme::Tone;
use ww_si::Index;
use ww_si::units::Entry;

/// Where a drop on a sound lane places its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// On the track, from the time under the pointer.
    At,
    /// On the track, right after its end.
    Append,
    /// On the track, at the time each file says it was made.
    FileTime,
    /// On a track of its own.
    NewTrack,
}

impl Place {
    /// Every place, in the order the choice lists them.
    pub const ALL: [Self; 4] = [Self::At, Self::Append, Self::FileTime, Self::NewTrack];

    /// Its words in the choice.
    pub const fn label(self) -> &'static str {
        match self {
            Self::At => "At drop time",
            Self::Append => "Append",
            Self::FileTime => "At file time",
            Self::NewTrack => "New track",
        }
    }
}

/// The label of the choice of a drop's place.
pub const PLACED: &str = "Placed";
/// The button that keeps a drop's files where they are.
pub const KEEP: &str = "Keep";

/// The start of the ids of the offer's bar items.
const PREFIX: &str = "open.place.";

/// A drop on a sound lane: where it placed its files, and those it placed.
pub(super) struct Offer {
    /// Its items' ids end in it; an answer to an older drop's finds no offer.
    key: u32,
    /// The track it was dropped on.
    track: TrackRef,
    /// The time under the pointer.
    at: SessionTime,
    /// Where its files are.
    place: Place,
    /// Each file opened, its run and the job that reads it.
    placed: Vec<(PathBuf, RunId, JobId)>,
    /// Its runs are being removed to be placed again.
    moving: bool,
}

impl Offer {
    /// The drop `key` on `track`, the pointer over `at`, placed as `place` says.
    pub(super) const fn new(key: u32, (track, at): (TrackRef, SessionTime), place: Place) -> Self {
        Self { key, track, at, place, placed: Vec::new(), moving: false }
    }

    /// Its key.
    pub(super) const fn key(&self) -> u32 {
        self.key
    }

    /// Where its files go, as an open says.
    pub(super) const fn how(&self) -> How {
        how(self.place, (self.track, self.at))
    }

    /// Counts `file` placed, as `run` read by `job`.
    pub(super) fn push(&mut self, file: PathBuf, run: RunId, job: JobId) {
        self.placed.push((file, run, job));
    }

    /// The bar's items: the files' name, the choice of their place, and Keep; none while nothing was placed. The
    /// choice waits while a job of `reading` reads one of them.
    pub(super) fn items(&self, reading: &[JobId]) -> Vec<Item> {
        let Some((first, ..)) = self.placed.first() else {
            return Vec::new();
        };
        let named = match self.placed.len() {
            1 => super::name(first),
            count => format!("{count} files"),
        };
        let id = |what: &str| format!("{PREFIX}{}.{what}", self.key);
        let labels = Place::ALL.map(Place::label);
        let selected = Place::ALL.iter().position(|place| *place == self.place).unwrap_or_default();
        let mut choice = Item::choice(id("choice"), PLACED, labels, selected);
        if self.moving {
            choice = choice.disabled_because(format!("{named} is being moved"));
        } else if self.placed.iter().any(|(_, _, job)| reading.contains(job)) {
            choice = choice.disabled_because(format!("{named} moves once it is read"));
        }
        vec![
            Item::text(format!("{named}:"))
                .id(id("file"))
                .tone(Tone::Accent)
                .hover(format!("Where the drop placed {named}: choose another place to move it there, Keep to leave it")),
            choice,
            Item::button(id("keep"), KEEP).hover(format!("Leave {named} where it is: the choice leaves the bar")),
        ]
    }

    /// Whether `clicked` is its Keep.
    pub(super) fn kept(&self, clicked: &str) -> bool {
        clicked == format!("{PREFIX}{}.keep", self.key)
    }

    /// Takes the choice of place `index` in `id`: the runs to remove before its files are placed again; none when
    /// `id` is no choice of its, or the place is the same.
    pub(super) fn choose(&mut self, id: &str, index: Index<Entry, u8>) -> Option<Vec<RunId>> {
        let place = *Place::ALL.get(usize::from(index.get()))?;
        if id != format!("{PREFIX}{}.choice", self.key) || place == self.place || self.moving {
            return None;
        }
        self.place = place;
        self.moving = true;
        Some(self.placed.iter().map(|(_, run, _)| *run).collect())
    }

    /// The runs were removed: the files to open again, at the new place.
    pub(super) fn moved(&mut self) -> Vec<PathBuf> {
        self.moving = false;
        self.placed.drain(..).map(|(file, ..)| file).collect()
    }

    /// A removal failed: the choice can be made again.
    pub(super) fn stuck(&mut self) {
        self.moving = false;
    }
}

/// How an open places a file at `place` of a drop on `track`, the pointer over `at`.
pub(super) const fn how(place: Place, (track, at): (TrackRef, SessionTime)) -> How {
    match place {
        Place::At => How::Onto(track, OntoStart::At(at)),
        Place::Append => How::Onto(track, OntoStart::Append),
        Place::FileTime => How::Onto(track, OntoStart::FileTime),
        Place::NewTrack => How::New(None),
    }
}

#[cfg(test)]
mod tests {
    use super::{Index, Offer, Place};
    use std::path::PathBuf;
    use sw_api::sw_api_types::ww_si::Nanos;
    use sw_api::sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
    use sw_api::sw_session_api::JobId;

    fn offer() -> Offer {
        let run = RunId { record: [1; 16], nonce: 1 };
        let track = TrackRef { run, track: TrackId(7) };
        let mut offer = Offer::new(3, (track, SessionTime::new(Nanos::new(5))), Place::At);
        offer.push(PathBuf::from("a.wav"), RunId { record: [2; 16], nonce: 1 }, JobId(4));
        offer
    }

    #[test]
    fn another_place_removes_the_runs_once_the_same_place_nothing() {
        let mut offer = offer();
        assert_eq!(offer.choose("open.place.3.choice", Index::new(0)), None, "the place it has");
        assert_eq!(offer.choose("open.place.2.choice", Index::new(1)), None, "an older drop's choice");
        let runs = offer.choose("open.place.3.choice", Index::new(1)).expect("Append moves it");
        assert_eq!(runs, [RunId { record: [2; 16], nonce: 1 }]);
        assert_eq!(offer.choose("open.place.3.choice", Index::new(2)), None, "nothing while it moves");
        assert_eq!(offer.moved(), [PathBuf::from("a.wav")]);
        assert!(offer.kept("open.place.3.keep"));
    }

    #[test]
    fn the_choice_waits_while_a_file_is_read() {
        let offer = offer();
        let items = offer.items(&[JobId(4)]);
        let [_, choice, _] = items.as_slice() else {
            panic!("name, choice, Keep: {items:?}")
        };
        assert!(format!("{choice:?}").contains("moves once it is read"), "{choice:?}");
        let ready = offer.items(&[]);
        assert!(
            ready.get(1).is_some_and(|choice| !format!("{choice:?}").contains("moves once")),
            "a file read moves now"
        );
    }
}
