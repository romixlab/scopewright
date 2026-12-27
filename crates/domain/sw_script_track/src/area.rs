//! `scripts.entries`: the entries of a project, put and changed as any item of it, and what the person lets play start.

use crate::agreed::part;
use crate::engine::{Entry, Met};
use crate::list::{Held, held, listed};
use crate::stage::TrackHost;
use std::sync::Arc;
use sw_api_types::{ActorKind, EntryRef, LimitError, TargetOwned, TimeRange};
use sw_items::script_entry::{self, ScriptEntryOwned};
use sw_script_api::{
    CallListId, ENTRIES_MAX, ENTRY_SETTINGS_MAX, EntriesError, EntriesReportOwned, EntryHere, EntryListOwned, EntryPasses, EntryPlace,
    EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryChangeOwned, ScriptId, ScriptRunId, ScriptsError,
};
use sw_scripts::{Entering, ScriptedSession as _, ScriptsArea};
use sw_session::{EntryEdit, ItemError, ThreadError};
use sw_session_api::ChangeKind;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::refused_unbuilt;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

type Reply<T> = Result<T, CallError<EntriesError>>;

/// The `scripts.entries` commands, as the app `H` serves them.
pub struct EntriesArea<'a, H> {
    pub(crate) host: &'a Arc<H>,
}

impl<'a, H: TrackHost> EntriesArea<'a, H> {
    /// The commands on `host`.
    pub fn new(host: &'a Arc<H>) -> Self {
        Self { host }
    }

    pub(crate) fn scripts(&self) -> ScriptsArea<'a, H> {
        ScriptsArea::new(self.host)
    }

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

    /// Refuses a script play could not start.
    async fn runnable(&self, cx: &CallContext, script: ScriptId) -> Reply<()> {
        let look = self.scripts().look(cx, script).await.map_err(of_script)?;
        let faulty = |at| CallError::Api(EntriesError::Script { why: ScriptsError::Faulty { at } });
        look.error().map_or(Ok(()), |error| Err(faulty(error.at)))
    }

    /// What `change` makes of the entry `was`; refuses what this version cannot start.
    async fn edit_of(&self, cx: &CallContext, was: &Held, change: ScriptEntryChangeOwned) -> Reply<EntryEdit> {
        let mut stored = was.shown.entry.clone();
        match change {
            ScriptEntryChangeOwned::Move(place) => return Ok(EntryEdit { entry: None, to: Some(target(place)?) }),
            ScriptEntryChangeOwned::Script(script) => {
                self.runnable(cx, script).await?;
                stored.script = script.0;
            }
            ScriptEntryChangeOwned::When(when) => {
                startable(when)?;
                set_when(&mut stored, when);
            }
            ScriptEntryChangeOwned::Switch(on) => stored.is_on = on,
            ScriptEntryChangeOwned::Settings(settings) => {
                json(&settings)?;
                stored.settings = settings;
            }
            ScriptEntryChangeOwned::Unknown(_) => return Err(invalid(2, "this version does not know this change")),
        }
        Ok(EntryEdit { entry: Some(stored), to: None })
    }

    /// Writes `edit` over the entry `of` read as `base`; tells how it is now when another changed it since.
    fn write(&self, cx: &CallContext, session: &H::Session, (of, base): (EntryRef, EntryRef), edit: EntryEdit) -> Reply<EntryRef> {
        let is_changed = core::cell::Cell::new(false);
        let made = self.host.edit_entries(
            cx,
            session,
            |tapes, by| tapes.change_entry(by, (of, base), edit),
            |error| {
                is_changed.set(matches!(error, ItemError::Thread(ThreadError::Conflict)));
                unknown(error)
            },
        );
        if is_changed.get() {
            let now = Self::entry(session, of)?.shown.version;
            return Err(CallError::Api(EntriesError::Changed { now }));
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
        let target = target(entry.place)?;
        startable(entry.when)?;
        json(&entry.settings)?;
        self.runnable(cx, entry.script).await?;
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
        let mut put = None;
        self.host.edit_entries(
            cx,
            &session,
            |tapes, by| {
                let placed = tapes.put_entry(by, &target, &stored)?;
                put = Some(placed.item);
                Ok(placed.entry)
            },
            |_| None,
        )?;
        put.ok_or_else(|| Error::internal("an entry was put and has no id").into())
    }

    async fn change(&self, cx: &CallContext, entry: EntryRef, base: EntryRef, change: ScriptEntryChangeOwned) -> Reply<EntryRef> {
        let session = self.host.session_of(cx)?;
        let was = Self::entry(&session, entry)?;
        let keeps_script = !matches!(change, ScriptEntryChangeOwned::Script(_));
        let edit = self.edit_of(cx, &was, change).await?;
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
            track.drop_waiting();
        }
        session.note(ChangeKind::Scripts);
        Ok(())
    }

    async fn bench(&self, _cx: &CallContext, _span: TimeRange, _late_max: Millis<u32>) -> Reply<()> {
        refused_unbuilt!("scripts.entries.bench", Some("`scripts.entries.run` runs one entry now."))
    }

    async fn verify(&self, _cx: &CallContext, _span: Option<TimeRange>) -> Reply<()> {
        refused_unbuilt!("scripts.entries.verify", None)
    }

    async fn here(&self, cx: &CallContext) -> Reply<Option<EntryHere>> {
        let session = self.host.session_of(cx)?;
        let me = self.host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
        Ok(self.host.tracks().of(session.key()).here(me.id))
    }
}

/// `error` of a command on scripts as the answer of one on entries.
pub(crate) fn of_script(error: CallError<ScriptsError>) -> CallError<EntriesError> {
    match error {
        CallError::Api(why) => CallError::Api(EntriesError::Script { why }),
        CallError::Common(error) => CallError::Common(error),
        error => Error::internal(error.to_string()).into(),
    }
}

fn unknown(error: &ItemError) -> Option<EntriesError> {
    matches!(error, ItemError::Lookup(_)).then_some(EntriesError::UnknownEntry)
}

/// The place of an entry as the project takes it.
fn target(place: EntryPlace) -> Reply<TargetOwned> {
    match place {
        EntryPlace::Moment(at) => Ok(TargetOwned::Time(at)),
        EntryPlace::Stretch(span) if span.start >= span.end => Err(CallError::Api(EntriesError::NoSpan)),
        EntryPlace::Stretch(_) => Err(invalid(0, "this version starts only entries at a time")),
        EntryPlace::Unknown(_) => Err(invalid(0, "this version does not know this place")),
    }
}

/// Refuses what this version does not start.
fn startable(when: EntryWhen) -> Reply<()> {
    let is_known = !matches!(when.ways, EntryWays::Unknown(_)) && !matches!(when.passes, EntryPasses::Unknown(_));
    match when.runs {
        EntryRuns::InPlay if is_known => Ok(()),
        EntryRuns::InPlay => Err(invalid(0, "this version does not know when that is")),
        _ => Err(invalid(0, "this version starts entries only in play")),
    }
}

/// Refuses settings that are no JSON; empty ones are none.
fn json(settings: &MaxLen<String, ENTRY_SETTINGS_MAX>) -> Reply<()> {
    let is_json = settings.is_empty() || serde_json::from_str::<serde_json::Value>(settings).is_ok();
    is_json.then_some(()).ok_or(CallError::Api(EntriesError::NotJson))
}

/// Writes `when`, which [startable] took, into `stored`.
fn set_when(stored: &mut ScriptEntryOwned, when: EntryWhen) {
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
