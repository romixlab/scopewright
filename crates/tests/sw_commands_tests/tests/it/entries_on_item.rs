//! Entries whose scripts an item of a recording starts (SCR-15): once or so often in a minute, and with whose rights.

use crate::Bench;
use crate::can_project::{FRAMES, adapter, records};
use crate::lane_filters::frames_of;
use crate::newcomer::replaces_the_agent;
use crate::project::at;
use crate::reads::span;
use crate::record::sources;
use crate::scripts::{person, text};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{TapeRun, TrackId};
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_fake_can_bus::FakeCanBus;
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryStateOwned, ScriptRunOwned, ScriptRunStateOwned,
    ScriptUse, Scripts as _,
};
use sw_script_rhai::Rhai;
use sw_session_api::{Project as _, Session as _};
use sw_settings::ScriptsSettings;
use ww_api::prelude::MaxLen;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Second;

/// How long a test waits for a script, which has a thread of its own.
const WAIT_MAX: Duration = Duration::from_secs(10);
/// The frame the tests wait for, and one they do not.
const WANTED: u16 = 0x80;
const OTHER: u16 = 0x100;
/// A script that the person sees.
const TELLS: &str = "try { session.notify(\"seen\"); } catch (why) { print(why); }";

/// A bench with a CAN adapter that recorded once, so its project has the track of the frames.
async fn bench() -> (Bench, Arc<FakeCanBus>, TrackId) {
    bench_on(Bench::new()).await
}

async fn bench_on(bench: Bench) -> (Bench, Arc<FakeCanBus>, TrackId) {
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let device = adapter(&bench);
    let tape = records(&bench, FRAMES).await;
    receives(&device, 1, OTHER);
    crate::record::recorded(&bench, tape, 1).await;
    let track = frames_of(&bench, tape).await;
    stop(&bench).await;
    (bench, device, track)
}

/// The bus receives the frame `id` at `at` of the device's time, in milliseconds.
fn receives(device: &FakeCanBus, at: u16, id: u16) {
    let frame = FrameOwned {
        id: CanId::standard(id).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![1]).expect("short"),
    };
    device.buses()[0].receive(Second::milli(at), frame);
}

/// An entry that starts a script of `holds` for an item that passes what `settings` say.
async fn entry(bench: &Bench, holds: &str, (settings, passes): (&str, EntryPasses)) -> NewEntryOwned {
    let script = person(bench).create("on item", ScriptUse::Program, holds).await;
    NewEntryOwned {
        place: EntryPlace::Moment(span(0, 1).start),
        script,
        when: EntryWhen { runs: EntryRuns::OnItem, ways: EntryWays::Forwards, passes },
        settings: text(settings),
    }
}

async fn put(bench: &Bench, holds: &str, waits: (&str, EntryPasses)) {
    let entry = entry(bench, holds, waits).await;
    bench.served.scripts().entries().put(&Bench::person(), entry).await.expect("put");
}

/// Waits for the frames [WANTED] on `track`.
fn wanted(track: TrackId) -> String {
    format!(r#"{{"track": {}, "filter": "id == 0x80"}}"#, track.0)
}

/// Has the person agree to what the entries do now: it arms them for the next recording.
async fn agree(bench: &Bench) {
    let (cx, scripts) = (Bench::person(), bench.served.scripts());
    let report = scripts.entries().check(&cx).await.expect("read");
    scripts.entries().agree(&cx, report.list).await.expect("agreed");
}

/// Lets the threads of the scripts and the work of the bench go on.
async fn turn(from: Instant) {
    assert!(from.elapsed() < WAIT_MAX, "it comes in time");
    std::thread::sleep(Duration::from_millis(1));
    tokio::time::sleep(Duration::from_millis(1)).await;
}

fn state(bench: &Bench) -> ScriptEntryStateOwned {
    bench.commands.script_entries().entries[0].state.clone()
}

/// Waits until the one entry fired and left out so often, in a recording that `goes_on` or ended.
async fn counts(bench: &Bench, goes_on: bool, expected: (u64, u64)) {
    let from = Instant::now();
    loop {
        let state = state(bench);
        if let ScriptEntryStateOwned::Watching { is_on, fired, left_out, .. } = &state
            && *is_on == goes_on
            && (u64::from(fired.get()), u64::from(left_out.get())) == expected
        {
            return;
        }
        assert!(from.elapsed() < WAIT_MAX, "it comes to {expected:?}: {state:?}");
        turn(from).await;
    }
}

fn is_over(state: &ScriptRunStateOwned) -> bool {
    matches!(state, ScriptRunStateOwned::Done | ScriptRunStateOwned::Stopped | ScriptRunStateOwned::Failed { .. })
}

/// Waits until `count` scripts ran to their end.
async fn ran(bench: &Bench, count: usize) {
    let from = Instant::now();
    loop {
        let runs = bench.served.scripts().runs(&Bench::person()).await.expect("readable");
        if runs.len() == count && runs.iter().all(|run| is_over(&run.state)) {
            return;
        }
        assert!(from.elapsed() < WAIT_MAX, "{count} ran: {runs:?}");
        turn(from).await;
    }
}

async fn stop(bench: &Bench) {
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
}

async fn record(bench: &Bench) -> TapeRun {
    records(bench, FRAMES).await
}

#[tokio::test(start_paused = true)]
async fn the_first_match_of_a_recording_starts_the_script_once() {
    let (bench, device, track) = bench().await;
    put(&bench, TELLS, (&wanted(track), EntryPasses::Once)).await;
    agree(&bench).await;
    record(&bench).await;
    counts(&bench, true, (0, 0)).await;
    receives(&device, 10, OTHER);
    receives(&device, 11, WANTED);
    counts(&bench, true, (1, 0)).await;
    ran(&bench, 1).await;
    let said: Vec<_> = bench.commands.take_notices().into_iter().map(|notice| (notice.by, notice.text)).collect();
    let script = only_run(&bench).await;
    assert_eq!(script.started_by, Bench::person_id(), "it runs for who armed it, with that one's rights");
    assert_eq!(said, [(script.actor, "seen".to_owned())], "a script acts under its own name");

    for at in 12..15 {
        receives(&device, at, WANTED);
    }
    counts(&bench, true, (1, 3)).await;
    stop(&bench).await;
    counts(&bench, false, (1, 3)).await;
    ran(&bench, 1).await;
    record(&bench).await;
    counts(&bench, true, (0, 0)).await;
}

#[tokio::test(start_paused = true)]
async fn what_matches_more_often_than_the_limit_is_left_out_and_counted() {
    let (bench, device, track) = bench().await;
    let settings = format!(r#"{{"track": {}, "filter": "id == 0x80", "per_minute": 2}}"#, track.0);
    put(&bench, TELLS, (&settings, EntryPasses::Each)).await;
    agree(&bench).await;
    record(&bench).await;
    for at in 10..15 {
        receives(&device, at, WANTED);
    }
    counts(&bench, true, (2, 3)).await;
    ran(&bench, 2).await;
}

#[tokio::test(start_paused = true)]
async fn nothing_waits_before_the_person_agreed() {
    let (bench, device, track) = bench().await;
    put(&bench, TELLS, (&wanted(track), EntryPasses::Once)).await;
    record(&bench).await;
    receives(&device, 10, WANTED);
    let from = Instant::now();
    while !matches!(state(&bench), ScriptEntryStateOwned::Skipped(_)) {
        turn(from).await;
    }
    ran(&bench, 0).await;
}

#[tokio::test(start_paused = true)]
async fn a_project_that_is_opened_arms_nothing() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("sent.wwt");
    let (bench, _device, track) = bench_on(Bench::on_files()).await;
    put(&bench, TELLS, (&wanted(track), EntryPasses::Once)).await;
    agree(&bench).await;
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    drop(bench);

    let bench = Bench::on_files_at([8; 16], crate::WALL_ZERO);
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let device = adapter(&bench);
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    record(&bench).await;
    receives(&device, 10, WANTED);
    // ten looks of a recording that would watch
    tokio::time::sleep(Duration::from_secs(1)).await;
    let state = state(&bench);
    assert!(!matches!(state, ScriptEntryStateOwned::Watching { .. }), "{state:?}");
    ran(&bench, 0).await;
}

#[tokio::test(start_paused = true)]
async fn an_agents_trigger_asks_as_the_agent_would() {
    let (bench, device, track) = bench().await;
    put(&bench, "devices.pw0.plug.vbus_cycle(q(\"500 ms\"));", (&wanted(track), EntryPasses::Once)).await;
    record_as_agent(&bench).await;
    counts(&bench, true, (0, 0)).await;
    receives(&device, 10, WANTED);

    let from = Instant::now();
    let pending = ApprovalFilter { actor: None, pending: true };
    let asked = loop {
        let asked = bench.served.actors().approvals(&Bench::person(), pending.clone()).await.expect("readable");
        if !asked.is_empty() {
            break asked.into_inner();
        }
        turn(from).await;
    };
    assert_eq!(asked.len(), 1);
    let script = only_run(&bench).await;
    assert_eq!(script.started_by, Bench::agent_id(), "it runs for who armed it, with that one's rights");
    assert_eq!(asked[0].actor, script.actor, "the question names the script");
    assert_eq!(bench.device.cycles().len(), 0, "nothing is done before the answer");
    bench.approve_next().await;
    while bench.device.cycles().is_empty() {
        turn(from).await;
    }
    ran(&bench, 1).await;
    stop(&bench).await;
    no_newcomer_stands_in(&bench, &device).await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_was_stopped_starts_nothing_more() {
    let (bench, device, track) = bench().await;
    put(&bench, TELLS, (&wanted(track), EntryPasses::Once)).await;
    record_as_agent(&bench).await;
    counts(&bench, true, (0, 0)).await;
    bench.served.actors().stop(&Bench::person(), Some(Bench::agent_id())).await.expect("stopped");
    receives(&device, 10, WANTED);
    let from = Instant::now();
    let why = loop {
        if let ScriptEntryStateOwned::Refused { why } = state(&bench) {
            break why;
        }
        turn(from).await;
    };
    assert!(why.as_str().contains("was stopped"), "{why:?}");
    ran(&bench, 0).await;
}

/// The agent arms the entry again and leaves, and another caller gets the number of its connection: a match starts nothing.
async fn no_newcomer_stands_in(bench: &Bench, device: &FakeCanBus) {
    record_as_agent(bench).await;
    counts(bench, true, (0, 0)).await;
    replaces_the_agent(bench);
    receives(device, 20, WANTED);
    let from = Instant::now();
    while !matches!(state(bench), ScriptEntryStateOwned::Refused { .. }) {
        turn(from).await;
    }
    ran(bench, 1).await;
    assert_eq!(bench.device.cycles().len(), 1, "nobody else's rights stand in");
}

/// The agent records the frames.
async fn record_as_agent(bench: &Bench) {
    let spec = RecordSpecOwned {
        sources: Some(sources("nb0", &[FRAMES])),
        onto: RecordOntoOwned::Gathering,
    };
    bench.served.capture().record(&Bench::agent(), spec).await.expect("an agent may record");
}

/// The one run there was.
async fn only_run(bench: &Bench) -> ScriptRunOwned {
    let mut runs = bench.served.scripts().runs(&Bench::person()).await.expect("readable").into_inner();
    assert_eq!(runs.len(), 1, "one run: {runs:?}");
    runs.remove(0)
}

#[tokio::test(start_paused = true)]
async fn a_condition_that_cannot_be_asked_is_refused() {
    let (bench, _device, track) = bench().await;
    let unknown = format!(r#"{{"track": {}, "filter": "no_such_field == 1"}}"#, track.0);
    let wrong = entry(&bench, TELLS, (&unknown, EntryPasses::Once)).await;
    for settings in [unknown.as_str(), "", r#"{"filter": "id == 0x80"}"#] {
        let wrong = NewEntryOwned { settings: text(settings), ..wrong.clone() };
        let refused = bench.served.scripts().entries().put(&Bench::person(), wrong).await;
        assert!(refused.is_err(), "{settings}");
    }
    assert!(bench.commands.script_entries().entries.is_empty());
}
