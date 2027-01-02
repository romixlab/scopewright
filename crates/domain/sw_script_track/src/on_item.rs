//! Entries that wait for an item of a recording (SCR-15): each asks a filter of one track as it grows, and starts its script
//! for an item that passes.
//!
//! The task of the recording ([crate::armed]) has each look in turn, off the threads that serve calls. An entry only reads
//! what was recorded, so it may fall behind and the recording never waits for it. How often it may start its script is
//! counted by the time of the items. Its script runs for who began the recording, with that one's rights.

use crate::agreed::waits_for_item;
use crate::arming::Script;
use crate::engine::{Entry, Met};
use crate::entries::EntriesArea;
use crate::host::TrackHost;
use crate::list::{Held, held};
use crate::stage::{allowed, start_for};
use crate::track::{By, NotStarted, Track, ended};
use std::collections::VecDeque;
use std::sync::Arc;
use sw_actors::Arrival;
use sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_lane_filter::{Watch, Watched};
use sw_script_api::{EntryPlace, EntrySkipped, SCRIPT_RUNS_MAX, ScriptEntryStateOwned, ScriptRunId, ScriptsError};
use sw_scripts::ScriptedSession as _;
use sw_session_api::ChangeKind;
use sw_session_host::host::blocking;
use wire_weaver::call::CallError;

/// The name of the work that judges items.
const LOOK_TASK: &str = "sw-script-on-item";
/// Most matches of an entry that wait for its script to end.
const WAITING_MAX: usize = 16;
/// The settings that name the track and the filter.
const TRACK_SETTING: &str = "track";
const FILTER_SETTING: &str = "filter";

/// What an entry waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Condition {
    pub(crate) track: TrackId,
    /// As a lane takes it.
    pub(crate) filter: String,
}

impl Condition {
    /// The condition in the `settings` of an entry.
    ///
    /// # Errors
    ///
    /// What they lack, in words.
    pub(crate) fn of(settings: &str) -> Result<Self, String> {
        let settings: serde_json::Value = serde_json::from_str(settings)
            .map_err(|error| format!("the settings of an entry that waits for an item name its track and filter as JSON: {error}"))?;
        let track = settings.get(TRACK_SETTING).and_then(serde_json::Value::as_u64);
        let track = track.ok_or_else(|| format!("its setting {TRACK_SETTING} is no number of a track"))?;
        let filter = settings.get(FILTER_SETTING).and_then(serde_json::Value::as_str).map(str::trim);
        let filter = filter.filter(|filter| !filter.is_empty());
        let filter = filter.ok_or_else(|| format!("its setting {FILTER_SETTING} is no text of a filter"))?;
        Ok(Self { track: TrackId(track), filter: filter.to_owned() })
    }
}

/// An entry in a recording that it watches.
pub(crate) struct Waiter {
    /// As it was when the recording began: one changed since is armed by the next.
    held: Held,
    track: TrackRef,
    /// `None` while a look has it.
    watch: Option<Watch>,
    /// The matches that are to start its script, by their time.
    due: VecDeque<SessionTime>,
    /// The run it started last: the next match waits for its end.
    run: Option<ScriptRunId>,
    /// There is more to judge at once.
    is_behind: bool,
}

/// The entries of a recording that wait for an item.
#[derive(Default)]
pub(crate) struct Waiters(Vec<Waiter>);

/// The recording the entries wait in, and for whom their scripts run.
#[derive(Clone, Copy)]
pub(crate) struct Of {
    pub(crate) run: RunId,
    pub(crate) by: By,
    /// Which caller on that connection: another one may have its number by the time an item matches.
    pub(crate) arrival: Arrival,
}

impl Waiters {
    /// Takes `held` for the recording `of`, when it may start its script as both are now.
    ///
    /// # Errors
    ///
    /// Why it stands off.
    pub(crate) async fn take<H: TrackHost>(
        &mut self,
        (host, session): (&Arc<H>, &Arc<H::Session>),
        (held, met): (Held, &Met),
        of: Of,
    ) -> Result<(), NotStarted> {
        let condition = Condition::of(&held.shown.entry.settings).map_err(NotStarted::Refused)?;
        let area = EntriesArea::new(host);
        let cx = host.context(of.by.connection, session.key());
        let look = area.scripts().look(&cx, held.script()).await.map_err(|error| match error {
            CallError::Api(ScriptsError::UnknownScript) => NotStarted::Skipped(EntrySkipped::ScriptGone),
            other => NotStarted::Refused(other.to_string()),
        })?;
        allowed(&area, session, (of.by, met), (&held, &look))?;
        let track = TrackRef { run: of.run, track: condition.track };
        self.0.push(Waiter {
            held,
            track,
            watch: Some(Watch::new(track, &condition.filter)),
            due: VecDeque::new(),
            run: None,
            is_behind: false,
        });
        Ok(())
    }

    /// Whether one has more to judge at once.
    pub(crate) fn are_behind(&self) -> bool {
        self.0.iter().any(|waiter| waiter.is_behind)
    }

    /// Whether one has a match whose script did not start yet.
    pub(crate) fn have_due(&self) -> bool {
        self.0.iter().any(|waiter| !waiter.due.is_empty())
    }

    /// Lets go of those that were switched off, changed or taken out since the recording began.
    pub(crate) fn keep_armed<H: TrackHost>(&mut self, session: &H::Session, track: &Track, run: RunId) {
        if self.0.is_empty() {
            return;
        }
        let now = held::<H>(session);
        let is_same = |waiter: &Waiter| {
            let same = now.iter().find(|held| held.shown.id == waiter.held.shown.id);
            same.is_some_and(|held| held.shown.entry == waiter.held.shown.entry)
        };
        let gone: Vec<Waiter> = self.0.extract_if(.., |waiter| !is_same(waiter)).collect();
        for waiter in &gone {
            track.armed.forget(run, waiter.held.shown.id);
        }
        if !gone.is_empty() {
            session.note(ChangeKind::Scripts);
        }
    }

    /// Lets go of all, and says so of those with a match whose script did not start, as `why` tells.
    pub(crate) fn end<H: TrackHost>(&mut self, session: &H::Session, track: &Track, why: &str) {
        for waiter in self.0.drain(..) {
            if let Some(at) = waiter.due.front() {
                track.began(&waiter.met(*at), Err(NotStarted::Refused(why.to_owned())));
                session.note(ChangeKind::Scripts);
            }
        }
    }

    /// Has each judge what came since, and starts the scripts of those that matched.
    pub(crate) async fn look<H: TrackHost>(&mut self, host: &Arc<H>, session: &Arc<H::Session>, track: &Arc<Track>, of: Of) {
        for waiter in &mut self.0 {
            waiter.look((host, session), track, of.run).await;
            waiter.start((host, session), track, of).await;
        }
    }
}

impl Waiter {
    /// The start of its script for the item at `at`.
    fn met(&self, at: SessionTime) -> Met {
        Met {
            entry: Entry {
                entry: self.held.shown.id,
                script: self.held.script(),
                place: EntryPlace::Moment(at),
                when: self.held.when,
            },
            planned: at,
            speed: 1,
        }
    }

    /// Judges the items that came since the last look.
    async fn look<H: TrackHost>(&mut self, (host, session): (&Arc<H>, &Arc<H::Session>), track: &Track, run: RunId) {
        let Some(mut watch) = self.watch.take() else { return };
        let source = host.filter_source(session);
        let looked = blocking(&**host.tasks(), LOOK_TASK, move || {
            let found = watch.look(&*source);
            (watch, found)
        });
        let found = match looked.await {
            Ok((watch, found)) => {
                self.watch = Some(watch);
                found
            }
            // it judges no more, and its card says so
            Err(error) => Err(error.to_string()),
        };
        self.is_behind = found.as_ref().is_ok_and(|found| found.is_behind);
        if self.took(track, run, found) {
            session.note(ChangeKind::Scripts);
        }
    }

    /// Notes what a look `found`, and which matches are to start the script; true when what the lane shows changed.
    fn took(&mut self, track: &Track, run: RunId, found: Result<Watched, String>) -> bool {
        let (due, of) = (&mut self.due, self.track);
        let note = |script: &mut Script| match found {
            Ok(found) => {
                let trouble = unread(&found);
                let is_other = !found.matches.is_empty() || script.missed != found.missed || script.trouble != trouble;
                (script.missed, script.trouble) = (found.missed, trouble);
                if let Some(at) = found.read_to {
                    script.has_read(&[of], at);
                }
                for at in found.matches {
                    if script.matched(at, due.len() < WAITING_MAX) {
                        due.push_back(at);
                    }
                }
                is_other
            }
            Err(why) => script.trouble.replace(why.clone()).is_none_or(|had| had != why),
        };
        track.armed.of_entry(run, self.held.shown.id, note).unwrap_or(false)
    }

    /// Starts its script for the next match, once the run before ended and a place among the runs is free.
    async fn start<H: TrackHost>(&mut self, (host, session): (&Arc<H>, &Arc<H::Session>), track: &Arc<Track>, of: Of) {
        let runs = &host.scripting().runs;
        let goes_on = |run: ScriptRunId| {
            let status = runs.status(run);
            status.is_some_and(|status| matches!(ended(run, status), ScriptEntryStateOwned::Running(_)))
        };
        if self.run.is_some_and(goes_on) || runs.running(None).len() >= SCRIPT_RUNS_MAX {
            return;
        }
        let Some(at) = self.due.pop_front() else { return };
        let met = self.met(at);
        match start_for(host, session, track, &met, (of.by, Some(of.arrival))).await {
            Ok(run) => {
                self.run = Some(run);
                track.began(&met, Ok(run));
            }
            Err(NotStarted::Full) => self.due.push_front(at),
            Err(why) => track.began(&met, Err(why)),
        }
        session.note(ChangeKind::Scripts);
    }
}

/// What is said of items that `found` could not judge; `None` without any.
fn unread(found: &Watched) -> Option<String> {
    match found.unread.get() {
        0 => None,
        1 => Some("1 item does not read with this condition".to_owned()),
        count => Some(format!("{count} items do not read with this condition")),
    }
}

/// Whether the condition of an entry with `settings` can be asked: for the area, before the project keeps it.
///
/// # Errors
///
/// What is wrong with it, in words.
pub(crate) async fn checked<H: TrackHost>(host: &Arc<H>, session: &Arc<H::Session>, settings: &str) -> Result<(), String> {
    let condition = Condition::of(settings)?;
    crate::armed::per_minute(settings)?;
    let (of, app) = (Arc::clone(session), Arc::clone(host));
    let check = move || {
        let fields = app.filter_fields(&of, condition.track)?;
        let language = app.scripting().language();
        fields.check(&condition.filter, language.as_deref()).map_err(|error| error.to_string())
    };
    blocking(&**host.tasks(), LOOK_TASK, check).await.map_err(|error| error.to_string())?
}

/// Whether a recording has `entry` wait for an item.
pub(crate) fn is_waiter(entry: &Held) -> bool {
    entry.shown.entry.is_on && waits_for_item(entry)
}

#[cfg(test)]
mod tests {
    use super::Condition;
    use sw_api_types::TrackId;

    #[test]
    fn the_settings_name_a_track_and_a_filter() {
        let condition = Condition::of(r#"{"track": 7, "filter": " id == 0x80 ", "per_minute": 2}"#);
        assert_eq!(condition, Ok(Condition { track: TrackId(7), filter: "id == 0x80".to_owned() }));
        for wrong in [
            "",
            "{}",
            r#"{"track": 7}"#,
            r#"{"track": "a", "filter": "error"}"#,
            r#"{"track": 7, "filter": "  "}"#,
        ] {
            assert!(Condition::of(wrong).is_err(), "{wrong}");
        }
    }
}
