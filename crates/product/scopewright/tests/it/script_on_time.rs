//! Scripts of the timeline start on their time (SCR-13): play makes each ready before it, in the worker the app runs
//! scripts in, and lets it go as it crosses the flag.

use futures_lite::future::{block_on, poll_fn};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::{Face, SessionTime};
use sw_api::sw_view_api::{PlayCourse, PlayTold, View as _};
use sw_commands::Tick;
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntrySkipped, EntryWays, EntryWhen, NewEntryOwned, NewScriptOwned, ScriptEntryStateOwned, ScriptId,
    ScriptRunId, ScriptUse, Scripts as _, TextChangeOwned,
};
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
use sw_session_host::Clock;
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos};

use crate::scripts_run::worker_beside;
use crate::settled::TestSession;

/// How long a test waits for what other threads and processes do.
const WAIT_MAX: Duration = Duration::from_secs(60);
/// How late the best of the starts may be.
const LATE_MAX: Nanos<i64> = Nanos::new(5_000_000);
const MS: i64 = 1_000_000;

fn time(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * MS))
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short enough")
}

/// A clock that only the test moves.
#[derive(Clone, Default)]
struct HandClock(Arc<Mutex<(i64, Vec<Waker>)>>);

impl HandClock {
    fn go_to(&self, at: SessionTime) {
        let wakers = {
            let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            state.0 = at.raw();
            core::mem::take(&mut state.1)
        };
        wakers.into_iter().for_each(Waker::wake);
    }
}

impl Clock for HandClock {
    fn now(&self) -> SessionTime {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        SessionTime::new(Nanos::new(state.0))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let clock = self.0.clone();
        Box::pin(poll_fn(move |cx| {
            let mut state = clock.lock().unwrap_or_else(PoisonError::into_inner);
            if state.0 >= at.raw() {
                return Poll::Ready(());
            }
            state.1.push(cx.waker().clone());
            Poll::Pending
        }))
    }
}

/// Lets `session` run scripts in the worker, as the app does, and gives it a script of `source`, put at each of `places`
/// and agreed to.
fn with_entries(session: &TestSession, source: &str, places: impl IntoIterator<Item = SessionTime>) -> ScriptId {
    worker_beside();
    session
        .commands()
        .use_scripts(Arc::new(Processes::beside_the_app(Arc::new(Rhai))), ScriptsSettings::default());
    let (cx, served) = (CallContext::local(), session.served());
    let new = NewScriptOwned {
        name: text("greets"),
        used_as: ScriptUse::Program,
        text: text(source),
    };
    let when = EntryWhen {
        runs: EntryRuns::InPlay,
        ways: EntryWays::Forwards,
        passes: EntryPasses::Each,
    };
    block_on(async {
        let scripts = served.scripts();
        let script = scripts.create(&cx, new).await.expect("made");
        for at in places {
            let entry = NewEntryOwned { place: EntryPlace::Moment(at), script, when, settings: text("") };
            scripts.entries().put(&cx, entry).await.expect("put");
        }
        let report = scripts.entries().check(&cx).await.expect("read");
        scripts.entries().agree(&cx, report.list).await.expect("agreed");
        script
    })
}

fn tells(session: &TestSession, told: PlayTold) {
    block_on(session.served().view().set_play(&CallContext::local(), told)).expect("the window tells it");
}

/// Plays from the start of the timeline; gives when that was.
fn plays(session: &TestSession) -> SessionTime {
    let when = session.commands().now();
    tells(
        session,
        PlayTold::Playing(PlayCourse {
            at: time(0),
            when,
            speed: 1,
            looped: None,
            until: None,
            asked_by: None,
        }),
    );
    when
}

/// Waits until `is_so`.
#[track_caller]
fn until(what: &str, is_so: impl Fn() -> bool) {
    let from = Instant::now();
    while !is_so() {
        assert!(from.elapsed() < WAIT_MAX, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// How each entry went, by time.
fn states(session: &TestSession) -> Vec<ScriptEntryStateOwned> {
    session.commands().script_entries().entries.iter().map(|entry| entry.state.clone()).collect()
}

fn is_over(state: &ScriptEntryStateOwned) -> bool {
    use ScriptEntryStateOwned::{Idle, Running, Waiting};
    !matches!(state, Idle | Waiting | Running(_))
}

/// Whether a script is there, one that only stands ready too.
fn has_a_script(session: &TestSession) -> bool {
    let actors = block_on(session.served().actors().list(&CallContext::local())).expect("listed");
    actors.iter().any(|actor| actor.face == Face::Script)
}

/// How many runs of scripts the session lists.
fn runs(session: &TestSession) -> usize {
    block_on(session.served().scripts().runs(&CallContext::local())).expect("listed").len()
}

/// When `run` printed its last line.
fn printed(session: &TestSession, run: ScriptRunId) -> SessionTime {
    let page = block_on(session.served().scripts().output(&CallContext::local(), run, Index::new(0), 100)).expect("kept");
    page.lines.last().expect("it printed").at
}

/// The one test that measures real time. A loaded PC makes some starts late, so the best of them counts and the others
/// have no bound.
#[test]
fn a_script_prints_within_five_milliseconds_of_its_time() {
    let session = TestSession::new("roman", [1; 16]);
    let places: Vec<SessionTime> = (0..20).map(|number| time(1_000 + 250 * number)).collect();
    with_entries(&session, "print(\"met\");", places.iter().copied());
    let from = plays(&session);
    until("every script ran", || states(&session).iter().all(is_over));

    let mut late = Vec::new();
    for (place, state) in places.iter().zip(states(&session)) {
        let ScriptEntryStateOwned::Ran(run) = state else {
            panic!("it ran to its end: {state:?}")
        };
        late.push(printed(&session, run).raw() - from.raw() - place.raw());
    }
    assert_eq!(late.len(), places.len());
    assert!(late.iter().all(|late| *late >= 0), "none prints before its time: {late:?}");
    let best = late.iter().min().expect("they ran");
    assert!(*best < LATE_MAX.get(), "the best of the starts, in nanoseconds after their time: {late:?}");
}

#[test]
fn a_script_that_stands_ready_is_not_listed_and_prints_nothing_before_its_time() {
    let clock = HandClock::default();
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(clock.clone()));
    with_entries(&session, "print(\"met\");", [time(1_000)]);
    plays(&session);
    until("it is made ready", || has_a_script(&session));
    clock.go_to(time(999));
    assert_eq!(states(&session), [ScriptEntryStateOwned::Idle], "its flag is as it was");
    assert_eq!(runs(&session), 0, "nobody is told of a run");

    clock.go_to(time(1_000));
    until("it ran", || states(&session).iter().all(is_over));
    let states = states(&session);
    let [ScriptEntryStateOwned::Ran(run)] = states[..] else {
        panic!("it ran to its end: {states:?}")
    };
    assert_eq!(printed(&session, run), time(1_000));
    assert_eq!(runs(&session), 1);
}

#[test]
fn a_text_changed_while_its_script_stands_ready_does_not_start() {
    let clock = HandClock::default();
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(clock.clone()));
    let script = with_entries(&session, "print(\"met\");", [time(1_000)]);
    plays(&session);
    until("it is made ready", || has_a_script(&session));

    let (cx, served) = (CallContext::local(), session.served());
    let read = block_on(served.scripts().get(&cx, script)).expect("read");
    let other = TextChangeOwned::Whole(text("print(\"other\");"));
    block_on(served.scripts().edit(&cx, script, read.info.revision, other)).expect("changed");
    clock.go_to(time(1_000));
    until("the entry says how it went", || states(&session).iter().all(is_over));
    assert_eq!(states(&session), [ScriptEntryStateOwned::Skipped(EntrySkipped::Changed)]);
    until("the one that stood ready ended", || !has_a_script(&session));
    assert_eq!(runs(&session), 0, "neither text ran");
}

#[test]
fn a_pause_ends_what_stands_ready() {
    let clock = HandClock::default();
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(clock));
    with_entries(&session, "on_end(|| print(\"over\")); print(\"met\");", [time(1_000)]);
    plays(&session);
    until("it is made ready", || has_a_script(&session));
    tells(&session, PlayTold::Paused);
    until("it ended", || !has_a_script(&session));
    assert_eq!(states(&session), [ScriptEntryStateOwned::Idle]);
    assert_eq!(runs(&session), 0, "it is as if it never was");
}
