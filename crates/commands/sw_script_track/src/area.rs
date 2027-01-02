//! `scripts.entries`: the entries of a project, put and changed as any item of it, and what the person lets play start.

use crate::agreed::part;
use crate::checks::lane::source_at;
use crate::engine::{Entry, Met};
use crate::entries::{EntriesArea, Reply, of_script};
use crate::host::TrackHost;
use crate::list::{Held, held, listed};
use crate::{armed, bench, checks, on_item};
use std::sync::Arc;
use sw_api_types::{ActorKind, EntryRef, LimitError, LookupError, TargetOwned, TimeRange};
use sw_items::check_source::CheckSourceOwned;
use sw_items::script_entry::{self, ScriptEntryOwned};
use sw_script_api::{
    BenchReportOwned, CallListId, ChecksOwned, ENTRIES_MAX, ENTRY_SETTINGS_MAX, EntriesError, EntriesReportOwned, EntryHere,
    EntryListOwned, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryChangeOwned, ScriptId, ScriptRunId,
    ScriptUse, ScriptsError,
};
use sw_scripts::{Entering, ScriptedSession as _};
use sw_session::{EntryEdit, ItemError, ThreadError};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

impl<H: TrackHost> EntriesArea<'_, H> {
    fn is_person(&self, cx: &CallContext) -> Result<bool, Error> {
        let me = self.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        Ok(me.kind == ActorKind::Person)
    }

    fn person_alone(&self, cx: &CallContext) -> Result<(), Error> {
        if self.is_person(cx)? {
            Ok(())
        } else {
            Err(Error::denied("only the person says what play may start"))
        }
    }

    /// The entry `id` of `session`.
    fn entry(session: &H::Session, id: EntryRef) -> Reply<Held> {
        let found = held::<H>(session).into_iter().find(|held| held.shown.id == id);
        found.ok_or(CallError::Api(EntriesError::UnknownEntry))
    }

    /// Refuses a script that `runs` could not start: a check is an analysis, all others are programs.
    async fn runnable(&self, cx: &CallContext, (script, runs): (ScriptId, EntryRuns)) -> Reply<()> {
        let used_as = if runs == EntryRuns::AsCheck {
            ScriptUse::Analysis
        } else {
            ScriptUse::Program
        };
        let look = match self.scripts().look_as(cx, script, used_as).await {
            Err(CallError::Api(ScriptsError::NotAProgram)) if used_as == ScriptUse::Analysis => {
                return Err(invalid(0, "a check needs an analysis script"));
            }
            looked => looked.map_err(of_script)?,
        };
        let faulty = |at| CallError::Api(EntriesError::Script { why: ScriptsError::Faulty { at } });
        look.error().map_or(Ok(()), |error| Err(faulty(error.at)))
    }

    /// Refuses `settings` without a condition that the track it names can be asked, where `runs` waits for an item.
    async fn can_wait(&self, session: &Arc<H::Session>, runs: EntryRuns, (at, settings): (u8, &str)) -> Reply<()> {
        if runs != EntryRuns::OnItem {
            return Ok(());
        }
        on_item::checked(self.host, session, settings).await.map_err(|why| invalid(at, &why))
    }

    /// Refuses `when` for an entry at `place` with `settings`, where this version cannot start it so.
    async fn can_run(&self, session: &Arc<H::Session>, (place, when): (Option<EntryPlace>, EntryWhen), settings: &str) -> Reply<()> {
        startable(place, when)?;
        self.can_wait(session, when.runs, (2, settings)).await
    }

    /// Refuses new `settings` of an entry that `runs` so, where they are no JSON or no condition to wait for.
    async fn can_take(&self, session: &Arc<H::Session>, runs: EntryRuns, settings: &MaxLen<String, ENTRY_SETTINGS_MAX>) -> Reply<()> {
        json(settings)?;
        self.can_wait(session, runs, (2, settings)).await
    }

    /// What `change` makes of the entry `was`; refuses what this version cannot start.
    async fn edit_of(
        &self,
        cx: &CallContext,
        (session, was): (&Arc<H::Session>, &Held),
        change: ScriptEntryChangeOwned,
    ) -> Reply<EntryEdit> {
        let mut stored = was.shown.entry.clone();
        // whoever sets the check anew takes its lane as it is now
        let takes_lane = matches!(change, ScriptEntryChangeOwned::Script(_) | ScriptEntryChangeOwned::Settings(_));
        match change {
            ScriptEntryChangeOwned::Move(place) => return self.move_of((&**session, was), place),
            ScriptEntryChangeOwned::Script(script) => {
                self.runnable(cx, (script, was.when.runs)).await?;
                stored.script = script.0;
            }
            ScriptEntryChangeOwned::When(when) => {
                self.can_run(session, (was.place, when), &stored.settings).await?;
                set_when(&mut stored, when);
            }
            ScriptEntryChangeOwned::Switch(on) => stored.is_on = on,
            ScriptEntryChangeOwned::Settings(settings) => {
                self.can_take(session, was.when.runs, &settings).await?;
                stored.settings = settings;
            }
            ScriptEntryChangeOwned::Unknown(_) => return Err(invalid(2, "this version does not know this change")),
        }
        let source = if takes_lane { self.lane_now(session, was) } else { None };
        Ok(EntryEdit { entry: Some(stored), to: None, source: source.map(Some) })
    }

    /// The edit that moves the entry `was` to `place`: a check takes what makes the lane there, or leaves that behind.
    fn move_of(&self, (session, was): (&H::Session, &Held), place: EntryPlace) -> Reply<EntryEdit> {
        let edit = moved(place, was.when)?;
        let source = source_at(self.host, session, (place, Some(was)));
        let is_other = source.is_some() || was.shown.source.is_some();
        Ok(EntryEdit { source: is_other.then_some(source), ..edit })
    }

    /// What makes the lane that the check `was` reads now; `None` for an entry on no lane of an analysis.
    fn lane_now(&self, session: &H::Session, was: &Held) -> Option<CheckSourceOwned> {
        let place = was.place.filter(|_| was.is_on_lane())?;
        source_at(self.host, session, (place, Some(was)))
    }

    /// Writes the new entry `stored` at `place`, a check on the lane of an analysis with what makes that lane; its id.
    fn write_new(&self, cx: &CallContext, session: &H::Session, (place, stored): (EntryPlace, &ScriptEntryOwned)) -> Reply<EntryRef> {
        let target = target(place)?;
        let source = source_at(self.host, session, (place, None));
        let mut put = None;
        self.host.edit_entries(
            cx,
            session,
            |tapes, by| {
                let placed = match (&source, place) {
                    (Some(source), EntryPlace::OnTrack { track, range }) => {
                        tapes.put_lane_check(by, (track.track, range), (stored, source))?
                    }
                    _ => tapes.put_entry(by, &target, stored)?,
                };
                put = Some(placed.item);
                Ok(placed.entry)
            },
            |_| None,
        )?;
        put.ok_or_else(|| Error::internal("an entry was put and has no id").into())
    }

    /// Writes `edit` over the entry `of` read as `base`; tells how it is now when another changed it since.
    fn write(&self, cx: &CallContext, session: &H::Session, (of, base): (EntryRef, EntryRef), edit: EntryEdit) -> Reply<EntryRef> {
        let is_changed = core::cell::Cell::new(false);
        let no_place = core::cell::Cell::new(None);
        let made = self.host.edit_entries(
            cx,
            session,
            |tapes, by| tapes.change_entry(by, (of, base), edit),
            |error| {
                is_changed.set(matches!(error, ItemError::Thread(ThreadError::Conflict)));
                no_place.set(match error {
                    ItemError::Lookup(lookup) if *lookup != LookupError::UnknownEntry => Some(*lookup),
                    _ => None,
                });
                unknown(error)
            },
        );
        if is_changed.get() {
            let now = Self::entry(session, of)?.shown.version;
            return Err(CallError::Api(EntriesError::Changed { now }));
        }
        if let Some(lookup) = no_place.get() {
            return Err(invalid(2, &lookup.to_string()));
        }
        made
    }

    /// Notes that `entry`, which the person agreed to, is as it is now by their own hand: that asks nothing.
    async fn agree_again(&self, cx: &CallContext, session: &H::Session, was: &Held) -> Reply<()> {
        let Ok(look) = self.scripts().look(cx, was.script()).await else {
            return Ok(());
        };
        if self.scripts().has_agreed(session, &part(was, &look)) {
            let now = Self::entry(session, was.shown.id)?;
            self.scripts().agree_to(session, &[part(&now, &look)]).await;
        }
        Ok(())
    }
}

impl<H: TrackHost> sw_script_api::Entries for EntriesArea<'_, H> {
    async fn list(&self, cx: &CallContext) -> Reply<EntryListOwned> {
        let session = self.host.session_of(cx)?;
        Ok(listed(self.host, &session))
    }

    async fn put(&self, cx: &CallContext, entry: NewEntryOwned) -> Reply<EntryRef> {
        let session = self.host.session_of(cx)?;
        target(entry.place)?;
        startable(Some(entry.place), entry.when)?;
        json(&entry.settings)?;
        self.can_wait(&session, entry.when.runs, (0, &entry.settings)).await?;
        self.runnable(cx, (entry.script, entry.when.runs)).await?;
        if held::<H>(&session).len() >= ENTRIES_MAX {
            let max = u32::try_from(ENTRIES_MAX).expect("a small number");
            return Err(CallError::Api(EntriesError::Limit { limit: LimitError::TooMany { max } }));
        }
        let mut stored = ScriptEntryOwned {
            script: entry.script.0,
            runs: script_entry::EntryRuns::InPlay,
            ways: script_entry::EntryWays::Forwards,
            passes: script_entry::EntryPasses::Each,
            is_on: true,
            settings: entry.settings,
        };
        set_when(&mut stored, entry.when);
        self.write_new(cx, &session, (entry.place, &stored))
    }

    async fn change(&self, cx: &CallContext, entry: EntryRef, base: EntryRef, change: ScriptEntryChangeOwned) -> Reply<EntryRef> {
        let session = self.host.session_of(cx)?;
        let was = Self::entry(&session, entry)?;
        let keeps_script = !matches!(change, ScriptEntryChangeOwned::Script(_));
        let edit = self.edit_of(cx, (&session, &was), change).await?;
        let version = self.write(cx, &session, (entry, base), edit)?;
        if keeps_script && self.is_person(cx)? {
            self.agree_again(cx, &session, &was).await?;
        }
        Ok(version)
    }

    async fn remove(&self, cx: &CallContext, entries: MaxLen<Vec<EntryRef>, ENTRIES_MAX>) -> Reply<()> {
        let session = self.host.session_of(cx)?;
        let edit = self.host.edit_entries(cx, &session, |tapes, by| tapes.remove_entries(by, &entries), unknown);
        edit.map(drop)
    }

    async fn check(&self, cx: &CallContext) -> Reply<EntriesReportOwned> {
        self.look_at_all(cx).await.map(|looked| looked.report)
    }

    async fn agree(&self, cx: &CallContext, list: CallListId) -> Reply<()> {
        self.person_alone(cx)?;
        let looked = self.look_at_all(cx).await?;
        if looked.report.list != list {
            return Err(CallError::Api(EntriesError::Unseen));
        }
        let session = self.host.session_of(cx)?;
        let scripts: Vec<ScriptId> = looked.report.scripts.iter().map(|script| script.script).collect();
        self.scripts().let_run(cx, &scripts).await.map_err(of_script)?;
        self.scripts().agree_to(&session, &looked.parts).await;
        self.host.tracks().of(session.key()).switch(true);
        session.note(ChangeKind::Scripts);
        Ok(())
    }

    async fn switch(&self, cx: &CallContext, on: bool) -> Reply<()> {
        self.person_alone(cx)?;
        let session = self.host.session_of(cx)?;
        self.host.tracks().of(session.key()).switch(on);
        session.note(ChangeKind::Scripts);
        Ok(())
    }

    async fn run(&self, cx: &CallContext, entry: EntryRef, seen: Option<CallListId>) -> Reply<ScriptRunId> {
        let session = self.host.session_of(cx)?;
        let held = Self::entry(&session, entry)?;
        let now = self.host.clock().now();
        let place = held.place.unwrap_or(EntryPlace::Moment(now));
        let met = Met {
            entry: Entry { entry, script: held.script(), place, when: held.when },
            planned: now,
            speed: 1,
        };
        let look = self.scripts().look(cx, met.entry.script).await.map_err(of_script)?;
        let is_agreed = self.is_person(cx)? && self.scripts().has_agreed(&session, &part(&held, &look));
        let track = self.host.tracks().of(session.key());
        let joined = |actor| {
            track.joined(&met, actor, now);
            if is_agreed {
                self.host.let_move(&session, actor);
            }
        };
        let entering = Entering { may: None, seen, joined: Box::new(joined) };
        let run = self.scripts().enter(cx, met.entry.script, entering).await.map_err(of_script)?;
        track.began(&met, Ok(run));
        session.note(ChangeKind::Scripts);
        Ok(run)
    }

    async fn stop_all(&self, cx: &CallContext) -> Reply<()> {
        let session = self.host.session_of(cx)?;
        let me = self.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        let track = self.host.tracks().of(session.key());
        let runs = &self.host.scripting().runs;
        for run in track.runs() {
            // what the person started, an agent stops with `scripts.stop`, which asks
            if me.kind == ActorKind::Person || runs.of(run).is_some_and(|of| of.started_by == me.id) {
                // false for one that ended and was forgotten since
                let _was_there = runs.stop(run);
            }
        }
        if me.kind == ActorKind::Person {
            track.stop_all();
        } else {
            track.bench.stop_of(me.id);
        }
        session.note(ChangeKind::Scripts);
        Ok(())
    }

    async fn bench(&self, cx: &CallContext, span: TimeRange, late_max: Millis<u32>) -> Reply<()> {
        bench::start(self, cx, span, late_max).await
    }

    async fn bench_report(&self, cx: &CallContext) -> Reply<Option<BenchReportOwned>> {
        Ok(bench::report(&self.host.tracks().of(self.host.session_of(cx)?.key())))
    }

    async fn verify(&self, cx: &CallContext, span: Option<TimeRange>) -> Reply<()> {
        checks::verify(self, cx, span).await
    }

    async fn checks(&self, cx: &CallContext) -> Reply<ChecksOwned> {
        Ok(checks::found(self.host, &*self.host.session_of(cx)?))
    }

    async fn fire(&self, cx: &CallContext) -> Reply<bool> {
        armed::fire(self, cx)
    }

    async fn here(&self, cx: &CallContext) -> Reply<Option<EntryHere>> {
        let session = self.host.session_of(cx)?;
        let me = self.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        let (now, cursor) = (self.host.clock().now(), self.host.cursor(&session));
        Ok(self.host.tracks().of(session.key()).here(me.id, now, cursor))
    }
}

fn unknown(error: &ItemError) -> Option<EntriesError> {
    matches!(error, ItemError::Lookup(LookupError::UnknownEntry)).then_some(EntriesError::UnknownEntry)
}

/// The place of an entry as the project takes it.
fn target(place: EntryPlace) -> Reply<TargetOwned> {
    match place {
        EntryPlace::Moment(at) => Ok(TargetOwned::Time(at)),
        EntryPlace::Stretch(range) | EntryPlace::OnTrack { range, .. } if range.start >= range.end => {
            Err(CallError::Api(EntriesError::NoSpan))
        }
        EntryPlace::Stretch(span) => Ok(TargetOwned::Range(span)),
        EntryPlace::OnTrack { track, range } => Ok(TargetOwned::Stretch { track, range }),
        EntryPlace::Unknown(_) => Err(invalid(0, "this version does not know this place")),
    }
}

/// Moves an entry that runs as `when` says to `place`; refuses where it could not start.
fn moved(place: EntryPlace, when: EntryWhen) -> Reply<EntryEdit> {
    startable(Some(place), when)?;
    Ok(EntryEdit { to: Some(target(place)?), ..EntryEdit::default() })
}

/// Refuses an entry `at` a place that `when` never starts; `None` for one whose place is gone.
fn startable(at: Option<EntryPlace>, when: EntryWhen) -> Reply<()> {
    fits(at, when).map_err(|why| invalid(0, why))
}

/// Whether what `when` says goes with the place `at`: a check sits on a track, and nothing else does.
fn fits(at: Option<EntryPlace>, when: EntryWhen) -> Result<(), &'static str> {
    let is_unknown = matches!(when.runs, EntryRuns::Unknown(_))
        || matches!(when.ways, EntryWays::Unknown(_))
        || matches!(when.passes, EntryPasses::Unknown(_));
    if is_unknown {
        return Err("this version does not know when that is");
    }
    match (at, when.runs) {
        (Some(EntryPlace::OnTrack { .. }), EntryRuns::AsCheck) | (None, _) => Ok(()),
        (_, EntryRuns::AsCheck) => Err("a check sits on the stretch of a track"),
        (Some(EntryPlace::OnTrack { .. }), _) => Err("only a check sits on a track"),
        _ => Ok(()),
    }
}

/// Refuses settings that are no JSON; empty ones are none.
fn json(settings: &MaxLen<String, ENTRY_SETTINGS_MAX>) -> Reply<()> {
    let is_json = settings.is_empty() || serde_json::from_str::<serde_json::Value>(settings).is_ok();
    is_json.then_some(()).ok_or(CallError::Api(EntriesError::NotJson))
}

/// Writes `when`, which [startable] took, into `stored`.
fn set_when(stored: &mut ScriptEntryOwned, when: EntryWhen) {
    stored.runs = match when.runs {
        EntryRuns::WhileRecording => script_entry::EntryRuns::WhileRecording,
        EntryRuns::AsCheck => script_entry::EntryRuns::AsCheck,
        EntryRuns::OnItem => script_entry::EntryRuns::OnItem,
        EntryRuns::InPlay | EntryRuns::Unknown(_) => script_entry::EntryRuns::InPlay,
    };
    stored.ways = if when.ways == EntryWays::Both {
        script_entry::EntryWays::Both
    } else {
        script_entry::EntryWays::Forwards
    };
    stored.passes = if when.passes == EntryPasses::Once {
        script_entry::EntryPasses::Once
    } else {
        script_entry::EntryPasses::Each
    };
}

#[cfg(test)]
mod tests {
    use super::{fits, set_when, target};
    use sw_api_types::{RunId, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
    use sw_items::script_entry::{self, ScriptEntryOwned};
    use sw_script_api::{EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen};
    use wire_weaver::call::CallError;
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn range(start: i64, end: i64) -> TimeRange {
        let time = |at| SessionTime::new(Nanos::new(at));
        TimeRange { start: time(start), end: time(end) }
    }

    fn on_track(range: TimeRange) -> EntryPlace {
        EntryPlace::OnTrack {
            track: TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(2) },
            range,
        }
    }

    fn when(runs: EntryRuns) -> EntryWhen {
        EntryWhen { runs, ways: EntryWays::Both, passes: EntryPasses::Once }
    }

    #[test]
    fn a_check_sits_on_a_track_and_nothing_else_does() {
        let span = range(10, 20);
        let (moment, stretch, track) = (EntryPlace::Moment(span.start), EntryPlace::Stretch(span), on_track(span));
        for runs in [EntryRuns::InPlay, EntryRuns::WhileRecording, EntryRuns::OnItem] {
            assert!(fits(Some(moment), when(runs)).is_ok() && fits(Some(stretch), when(runs)).is_ok(), "{runs:?}");
            assert!(fits(Some(track), when(runs)).is_err(), "{runs:?}");
        }
        assert!(fits(Some(track), when(EntryRuns::AsCheck)).is_ok());
        assert!(fits(Some(moment), when(EntryRuns::AsCheck)).is_err() && fits(Some(stretch), when(EntryRuns::AsCheck)).is_err());
        assert!(fits(None, when(EntryRuns::AsCheck)).is_ok(), "one whose place is gone may still change");
    }

    #[test]
    fn a_place_becomes_what_the_project_takes_and_an_empty_one_is_refused() {
        let span = range(10, 20);
        assert!(matches!(target(EntryPlace::Stretch(span)), Ok(TargetOwned::Range(range)) if range == span));
        assert!(matches!(target(on_track(span)), Ok(TargetOwned::Stretch { range, .. }) if range == span));
        for empty in [EntryPlace::Stretch(range(20, 20)), on_track(range(20, 10))] {
            assert!(matches!(target(empty), Err(CallError::Api(EntriesError::NoSpan))), "{empty:?}");
        }
    }

    #[test]
    fn what_starts_an_entry_is_stored() {
        let mut stored = ScriptEntryOwned {
            script: 1,
            runs: script_entry::EntryRuns::InPlay,
            ways: script_entry::EntryWays::Forwards,
            passes: script_entry::EntryPasses::Each,
            is_on: true,
            settings: MaxLen::default(),
        };
        set_when(&mut stored, when(EntryRuns::WhileRecording));
        assert_eq!(stored.runs, script_entry::EntryRuns::WhileRecording);
        set_when(&mut stored, when(EntryRuns::AsCheck));
        let is = (stored.runs, stored.ways, stored.passes);
        assert_eq!(
            is,
            (script_entry::EntryRuns::AsCheck, script_entry::EntryWays::Both, script_entry::EntryPasses::Once)
        );
    }
}
