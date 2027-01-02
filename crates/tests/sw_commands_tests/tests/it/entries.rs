//! Scripts tied to places of the timeline through the gate (SCR-13): what a person agrees to, what an agent may, and what
//! play starts.

use crate::Bench;
use crate::newcomer::replaces_the_agent;
use crate::project::at;
use crate::scripts::{CYCLE, agent, person, text, with_scripts};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::{ActorId, EntryRef, SessionTime};
use sw_script_api::entries::Entries as _;
use sw_script_api::start::Start as _;
use sw_script_api::{
    EntriesError, EntriesSwitch, EntryPasses, EntryPlace, EntryRuns, EntrySkipped, EntryWays, EntryWhen, NewEntryOwned,
    ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptId, Scripts as _, StartChoiceOwned,
};
use sw_session_api::{Project as _, Session as _};
use sw_view_api::{PlayCourse, PlayTold, View as _, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_si::Nanos;

/// How long a test waits for a run, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);

fn seconds(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000_000))
}

async fn put(bench: &Bench, cx: &CallContext, script: ScriptId, at: i64) -> EntryRef {
    let entry = NewEntryOwned {
        place: EntryPlace::Moment(seconds(at)),
        script,
        when: EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        },
        settings: text(""),
    };
    bench.served.scripts().entries().put(cx, entry).await.expect("put")
}

/// The one entry of the session.
fn entry(bench: &Bench) -> ScriptEntryInfoOwned {
    bench.commands.script_entries().entries.first().expect("on the timeline").clone()
}

/// The person's window tells that it plays from 0 since now.
async fn plays(bench: &Bench, asked_by: Option<ActorId>) {
    let course = PlayCourse {
        at: seconds(0),
        when: bench.commands.now(),
        speed: 1,
        looped: None,
        until: None,
        asked_by,
    };
    let told = bench.served.view().set_play(&Bench::person(), PlayTold::Playing(course)).await;
    told.expect("the window tells it");
}

/// Waits for the end of the run the entry started.
async fn settled(bench: &Bench) -> ScriptEntryStateOwned {
    let from = Instant::now();
    loop {
        let state = entry(bench).state;
        if !matches!(
            state,
            ScriptEntryStateOwned::Running(_) | ScriptEntryStateOwned::Waiting | ScriptEntryStateOwned::Idle
        ) {
            return state;
        }
        assert!(from.elapsed() < WAIT_MAX, "{state:?} ends in time");
        std::thread::sleep(Duration::from_millis(1));
        // the clock of the test stands but for this
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn play_starts_what_the_person_agreed_to_and_nothing_else() {
    let bench = with_scripts(Bench::new());
    let cx = Bench::person();
    let script = person(&bench).program(CYCLE).await;
    put(&bench, &cx, script, 2).await;
    let entries = bench.served.scripts();
    let entries = entries.entries();
    let report = entries.check(&cx).await.expect("read");
    assert!(!report.is_agreed);
    assert_eq!(report.calls[0].path.as_ref().map(|path| path.as_str()), Some("devices.pw0.plug.vbus_cycle"));

    plays(&bench, None).await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!(entry(&bench).state, ScriptEntryStateOwned::Idle, "play is not there yet");
    assert_eq!(settled(&bench).await, ScriptEntryStateOwned::Skipped(EntrySkipped::Changed), "nobody agreed");

    entries.agree(&cx, report.list).await.expect("agreed");
    assert!(entries.check(&cx).await.expect("read").is_agreed);
    plays(&bench, None).await;
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(matches!(settled(&bench).await, ScriptEntryStateOwned::Ran(_)), "{:?}", entry(&bench));

    person(&bench).edit(script, "act session.history.undo").await;
    assert!(!entries.check(&cx).await.expect("read").is_agreed, "another text asks again");
    let refused = entries.agree(&cx, report.list).await;
    assert!(matches!(refused, Err(CallError::Api(EntriesError::Unseen))), "not what is there now: {refused:?}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_puts_and_plays_but_never_agrees() {
    let bench = with_scripts(Bench::new());
    let cx = Bench::agent();
    let script = agent(&bench).program("print 1").await;
    put(&bench, &cx, script, 1).await;
    let served = bench.served.scripts();
    let report = served.entries().check(&cx).await.expect("read");
    let agreed = served.entries().agree(&cx, report.list).await;
    assert!(agreed.is_err(), "the person alone agrees");
    assert!(served.entries().switch(&cx, false).await.is_err(), "and switches");
    let course = PlayCourse {
        at: seconds(0),
        when: bench.commands.now(),
        speed: 1,
        looped: None,
        until: None,
        asked_by: None,
    };
    let told = bench.served.view().set_play(&cx, PlayTold::Playing(course)).await;
    assert!(told.is_err(), "the window alone tells how it plays: {told:?}");
    let refused = bench.served.view().play(&Bench::person(), None, None, 0).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::Speed { .. }))), "{refused:?}");
    assert_eq!(entry(&bench).state, ScriptEntryStateOwned::Idle);
}

#[tokio::test(start_paused = true)]
async fn a_person_alone_says_what_this_pc_plays_by_itself() {
    let bench = with_scripts(Bench::new());
    let served = bench.served.scripts();
    let by_agent = served.start().set(&Bench::agent(), StartChoiceOwned::Plain).await;
    assert_eq!(by_agent.expect_err("denied").kind(), Some(ErrorKind::Denied));
    let by_person = served.start().set(&Bench::person(), StartChoiceOwned::Plain).await;
    assert_ne!(by_person.expect_err("not built yet").kind(), Some(ErrorKind::Denied));
}

#[tokio::test(start_paused = true)]
async fn an_entry_is_undone_and_goes_with_the_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("sent.wwt");
    let cx = Bench::person();
    let bench = with_scripts(Bench::on_files());
    let script = person(&bench).program("print 1").await;
    put(&bench, &cx, script, 1).await;
    person(&bench).undo().await;
    assert!(bench.commands.script_entries().entries.is_empty(), "one undo takes it off");
    put(&bench, &cx, script, 1).await;
    bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    drop(bench);

    // another PC: its folders are others
    let bench = with_scripts(Bench::on_files_at([8; 16], crate::WALL_ZERO));
    bench.served.session().open(&cx, at(&file)).await.expect("opened");
    assert_eq!(bench.commands.script_entries().switch, EntriesSwitch::Foreign);
    plays(&bench, None).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(entry(&bench).state, ScriptEntryStateOwned::Idle, "it stays silent");
}

#[tokio::test(start_paused = true)]
async fn what_an_agent_plays_starts_for_nobody_who_gets_its_connection() {
    let bench = with_scripts(Bench::new());
    let script = agent(&bench).program("print 1").await;
    put(&bench, &Bench::agent(), script, 5).await;
    plays(&bench, Some(Bench::agent_id())).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    replaces_the_agent(&bench);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let state = settled(&bench).await;
    assert!(matches!(state, ScriptEntryStateOwned::Refused { .. }), "{state:?}");
    let runs = bench.served.scripts().runs(&Bench::person()).await.expect("readable");
    assert!(runs.is_empty(), "{runs:?}");
}

#[tokio::test(start_paused = true)]
async fn play_ends_with_its_window_also_when_another_one_opens() {
    let bench = with_scripts(Bench::new());
    let cx = Bench::person();
    let script = person(&bench).program("print 1").await;
    put(&bench, &cx, script, 5).await;
    let window = bench.commands.window().expect("a window");
    let connection = window.connection();
    let course = PlayCourse {
        at: seconds(0),
        when: bench.commands.now(),
        speed: 1,
        looped: None,
        until: None,
        asked_by: None,
    };
    let told = bench.served.view().set_play(&cx.with_connection(connection), PlayTold::Playing(course)).await;
    told.expect("the window tells it");
    drop(window);
    let next = bench.commands.window().expect("another window");
    assert_eq!(next.connection(), connection, "it gets the number");
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(entry(&bench).state, ScriptEntryStateOwned::Idle, "nobody told that it plays");
}
