//! A link read back: what it names, and notes on what is not used.

use crate::words::{decode, id, key};
use crate::{ADDRESS_MAX, Clock, ClockId, NAME_MAX, NOTES_MAX, PLACE, Place, SCHEME, Time, Track, VERSION, time};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use sw_api_types::{LAYOUT_NAME_MAX, PROJECT_PATH_MAX, ProjectId, RunId, TrackId, TrackRef};
use ww_si::Index;

/// The keys this version knows.
const KEYS: [&str; 11] = ["v", "project", "name", "track", "track-id", "clock", "at", "view", "item", "layout", "path"];

/// Longest key told in a note, in bytes.
const KEY_TOLD_MAX: usize = 32;

/// A link as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    /// What it names.
    pub place: Place,
    /// What of it is not used, at most [NOTES_MAX].
    pub notes: Vec<Note>,
}

/// Why a text is no link to a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    /// Longer than [ADDRESS_MAX].
    TooLong,
    /// It does not start with `scopewright:`.
    OtherScheme,
    /// A link of this app, but to no place.
    OtherKind,
    /// It names no project.
    NoProject,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the link is longer than {ADDRESS_MAX} bytes"),
            Self::OtherScheme => write!(f, "a link to a place starts with {SCHEME}:{PLACE}?"),
            Self::OtherKind => write!(
                f,
                "this version opens only links that start with {SCHEME}:{PLACE}?; a newer Scopewright may know this one"
            ),
            Self::NoProject => f.write_str("the link names no project: its project= has to be 32 hex digits, and may be cut off"),
        }
    }
}

impl core::error::Error for AddressError {}

/// Something in a link that is not used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The link is of this later version of the form.
    Newer(u32),
    /// A key this version does not know.
    Unknown(String),
    /// The value of the key cannot be read.
    Unreadable(&'static str),
    /// The key comes more than once: the first counts.
    Twice(&'static str),
    /// Times without the clock they count on.
    NoClock,
    /// An item without its track.
    NoTrack,
    /// There is more of this than [NOTES_MAX].
    More,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer(version) => write!(f, "a newer Scopewright made this link (version {version}): some of it may not be shown"),
            Self::Unknown(key) if key.is_empty() => f.write_str("a part of the link has no name and is not used"),
            Self::Unknown(key) => write!(f, "this version does not know \"{key}\" in the link"),
            Self::Unreadable(key) => write!(f, "the \"{key}\" of the link cannot be read"),
            Self::Twice(key) => write!(f, "the link has \"{key}\" more than once: the first is used"),
            Self::NoClock => f.write_str("the link does not say which clock its time is on"),
            Self::NoTrack => f.write_str("the link names an item without its track"),
            Self::More => f.write_str("the link has more that is not used"),
        }
    }
}

/// Whether `text` is meant as a link of this app, good or bad: it has the scheme, in any case.
pub fn is_address(text: &str) -> bool {
    after_scheme(text).is_some()
}

/// What follows the scheme and its colon.
fn after_scheme(text: &str) -> Option<&str> {
    let (scheme, rest) = text.split_once(':')?;
    scheme.eq_ignore_ascii_case(SCHEME).then_some(rest)
}

/// The place that the link `text` names, with notes on what is not used.
///
/// # Errors
///
/// [AddressError] for a text that is no link to a place, or names no project.
pub fn read(text: &str) -> Result<Read, AddressError> {
    let text = text.trim();
    if text.len() > ADDRESS_MAX {
        return Err(AddressError::TooLong);
    }
    let rest = after_scheme(text).ok_or(AddressError::OtherScheme)?;
    // some programs make `scopewright://place/?` of it
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (kind, query) = rest.split_once('?').ok_or(AddressError::OtherKind)?;
    if !kind.strip_suffix('/').unwrap_or(kind).eq_ignore_ascii_case(PLACE) {
        return Err(AddressError::OtherKind);
    }
    let mut fields = Fields::of(query);
    let version = fields.value("v", |text| text.parse::<u32>().ok());
    if let Some(newer) = version.filter(|version| *version > VERSION) {
        fields.note(Note::Newer(newer));
    }
    let project = fields.value("project", id).ok_or(AddressError::NoProject)?;
    let place = Place {
        project: ProjectId(project),
        name: fields.text("name", NAME_MAX).unwrap_or_default(),
        track: fields.track(),
        time: fields.time(),
        item: fields.value("item", |text| text.parse::<u64>().ok()).map(Index::new),
        layout: fields.text("layout", LAYOUT_NAME_MAX),
        path: fields.text("path", PROJECT_PATH_MAX),
    };
    if place.item.is_some() && place.track.as_ref().is_none_or(|track| track.at.is_none()) {
        fields.note(Note::NoTrack);
    }
    Ok(Read { place, notes: fields.notes })
}

/// The values of a link by their keys, still encoded.
struct Fields<'t> {
    values: BTreeMap<&'static str, &'t str>,
    notes: Vec<Note>,
}

impl<'t> Fields<'t> {
    fn of(query: &'t str) -> Self {
        let mut fields = Self { values: BTreeMap::new(), notes: Vec::new() };
        for part in query.split('&').filter(|part| !part.is_empty()) {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            let Some(known) = KEYS.into_iter().find(|key| *key == name) else {
                fields.note(Note::Unknown(crate::words::cut(name, KEY_TOLD_MAX)));
                continue;
            };
            if fields.values.contains_key(known) {
                fields.note(Note::Twice(known));
            } else {
                fields.values.insert(known, value);
            }
        }
        fields
    }

    /// Keeps `note`, once; past the limit only that there is more.
    fn note(&mut self, note: Note) {
        if self.notes.contains(&note) || self.notes.len() == NOTES_MAX {
            return;
        }
        let is_last = self.notes.len() + 1 == NOTES_MAX;
        self.notes.push(if is_last { Note::More } else { note });
    }

    /// The value of `key` as `of` reads it, with a note when it cannot.
    fn value<T>(&mut self, key: &'static str, of: impl FnOnce(&str) -> Option<T>) -> Option<T> {
        let text: &str = self.values.get(key)?;
        let value = of(text);
        if value.is_none() {
            self.note(Note::Unreadable(key));
        }
        value
    }

    /// The text of `key`, of at most `max` bytes and not blank.
    fn text(&mut self, key: &'static str, max: usize) -> Option<String> {
        self.value(key, |coded| decode(coded, max).filter(|text| !text.trim().is_empty()))
    }

    fn track(&mut self) -> Option<Track> {
        let name = self.text("track", NAME_MAX);
        let at = self.value("track-id", track_ref);
        (name.is_some() || at.is_some()).then(|| Track { name: name.unwrap_or_default(), at })
    }

    fn time(&mut self) -> Option<Time> {
        let has_time = self.values.contains_key("at") || self.values.contains_key("view");
        let clock = self.value("clock", clock);
        let Some(clock) = clock else {
            if has_time {
                self.note(Note::NoClock);
            }
            return None;
        };
        let at = self.value("at", |text| time::read(text, clock));
        let view = self.value("view", |text| time::read(text, clock));
        (at.is_some() || view.is_some()).then_some(Time { clock, at, view })
    }
}

/// The clock that `text` names.
fn clock(text: &str) -> Option<Clock> {
    if text.eq_ignore_ascii_case("utc") {
        return Some(Clock::Utc);
    }
    key(text).map(|key| Clock::Run(ClockId(key)))
}

/// The track that `text` names: record, nonce and id with dots between.
fn track_ref(text: &str) -> Option<TrackRef> {
    let mut parts = text.split('.');
    let (record, nonce, track) = (id(parts.next()?)?, key(parts.next()?)?, key(parts.next()?)?);
    parts.next().is_none().then_some(TrackRef {
        run: RunId { record, nonce },
        track: TrackId(track),
    })
}
