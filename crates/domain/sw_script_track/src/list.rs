//! The entries of a project as its commands and the lane show them.

use crate::host::TrackHost;
use std::collections::HashMap;
use std::sync::Arc;
use sw_api_types::{TimeRange, TrackRef};
use sw_items::script_entry;
use sw_script_api::{
    ENTRIES_MAX, EntriesSwitch, EntryListOwned, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptEntryInfoOwned,
    ScriptEntryStateOwned, ScriptId,
};
use sw_scripts::ScriptedSession as _;
use sw_session::EntryShown;
use ww_api::prelude::MaxLen;

/// An entry the project holds, its place and options as the commands say them.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) shown: EntryShown,
    pub(crate) place: Option<EntryPlace>,
    pub(crate) when: EntryWhen,
}

impl Held {
    pub(crate) fn new(shown: EntryShown) -> Self {
        let is_check = shown.entry.runs == script_entry::EntryRuns::AsCheck;
        // no tape holds the lane of an analysis: the recording it comes from and its own track name it
        let lane = shown.source.as_ref().zip(shown.on).map(|(source, track)| TrackRef { run: source.run, track });
        let track = shown.track.or(lane);
        // a check whose track is gone checks nothing: it has no place
        let range = shown.range.filter(|_| !is_check || track.is_some());
        let place = range.map(|range| match (track, range) {
            (Some(track), _) => EntryPlace::OnTrack { track, range },
            (None, TimeRange { start, end }) if start == end => EntryPlace::Moment(start),
            _ => EntryPlace::Stretch(range),
        });
        let when = when_of(&shown.entry);
        Self { shown, place, when }
    }

    /// Whether it sits on the lane of an analysis.
    pub(crate) fn is_on_lane(&self) -> bool {
        self.shown.track.is_none() && self.shown.source.is_some()
    }

    /// The script it starts.
    pub(crate) fn script(&self) -> ScriptId {
        ScriptId(self.shown.entry.script)
    }
}

/// Every entry of the project of `session`, by time.
pub(crate) fn held<H: TrackHost>(session: &H::Session) -> Vec<Held> {
    let shown = session.tapes().entries();
    shown.into_iter().map(Held::new).collect()
}

fn when_of(entry: &script_entry::ScriptEntryOwned) -> EntryWhen {
    EntryWhen {
        runs: match entry.runs {
            script_entry::EntryRuns::InPlay => EntryRuns::InPlay,
            script_entry::EntryRuns::WhileRecording => EntryRuns::WhileRecording,
            script_entry::EntryRuns::AsCheck => EntryRuns::AsCheck,
            script_entry::EntryRuns::OnItem => EntryRuns::OnItem,
            script_entry::EntryRuns::Unknown(other) => EntryRuns::Unknown(other),
        },
        ways: match entry.ways {
            script_entry::EntryWays::Forwards => EntryWays::Forwards,
            script_entry::EntryWays::Both => EntryWays::Both,
            script_entry::EntryWays::Unknown(other) => EntryWays::Unknown(other),
        },
        passes: match entry.passes {
            script_entry::EntryPasses::Each => EntryPasses::Each,
            script_entry::EntryPasses::Once => EntryPasses::Once,
            script_entry::EntryPasses::Unknown(other) => EntryPasses::Unknown(other),
        },
    }
}

/// The entries of `session` with how each went last, and whether play starts them.
pub fn listed<H: TrackHost>(host: &Arc<H>, session: &H::Session) -> EntryListOwned {
    let mut entries = held::<H>(session);
    let more = entries.len() > ENTRIES_MAX;
    entries.truncate(ENTRIES_MAX);
    let mut named = HashMap::new();
    for entry in &entries {
        let script = entry.script();
        named.entry(script).or_insert_with(|| host.scripting().named(session.id(), script));
    }
    let is_foreign = |entry: &Held| {
        entry.when.runs != EntryRuns::AsCheck
            && entry.shown.entry.is_on
            && named[&entry.script()].as_ref().is_some_and(|(_, is_known)| !is_known)
    };
    let track = host.tracks().of(session.key());
    let switch = track.off().unwrap_or(if entries.iter().any(is_foreign) {
        EntriesSwitch::Foreign
    } else {
        EntriesSwitch::On
    });
    let mut states = track.states(|run| host.scripting().runs.status(run));
    let info = |entry: Held| {
        let (state, late) = states.remove(&entry.shown.id).unwrap_or((ScriptEntryStateOwned::Idle, None));
        let state = track.armed.shown(entry.shown.id, state);
        ScriptEntryInfoOwned {
            entry: entry.shown.id,
            version: entry.shown.version,
            place: entry.place,
            script: entry.script(),
            name: named[&entry.script()].as_ref().map(|(name, _)| name.clone()),
            when: entry.when,
            is_on: entry.shown.entry.is_on,
            settings: entry.shown.entry.settings,
            state,
            late,
        }
    };
    EntryListOwned {
        switch,
        entries: MaxLen::new(entries.into_iter().map(info).collect()).expect("cut to ENTRIES_MAX"),
        more,
    }
}
