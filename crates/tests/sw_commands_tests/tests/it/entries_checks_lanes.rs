//! Checks on a lane that an analysis made, through the gate (SCR-13): a check on the rate of the clicks in a sound. It runs
//! again as the rate is computed again, says that its lane changed or is gone, and comes back with an undo.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::{clicks_from, ended};
use crate::entries_checks::{Lab, failed, ms, only, span};
use crate::project::at;
use crate::rate::{counted, windows};
use crate::record::{of_pw0, record, recorded};
use crate::scripts::{person, text};
use crate::split::a_round;
use std::time::Duration;
use sw_analyses_api::{Analyses as _, AnalysisKind, BurstsSettings, RateSettingsOwned, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, TimeRange, TrackRef};
use sw_capture_api::Capture as _;
use sw_script_api::entries::Entries as _;
use sw_script_api::{CheckFoundOwned, CheckLaneStateOwned, CheckResultOwned, EntryPlace, NotRunWhy, ScriptEntryChangeOwned, Scripts as _};
use sw_session_api::{History as _, JobStateOwned, Project as _, Session as _};
use ww_si::Nanos;

/// Settings of a check that takes one click in a window and no more: what 1.5 is, in the unit of the limit.
const ONE: &str = "{\"high\":49152}";
/// Settings of a check that takes three clicks in a window.
const THREE: &str = "{\"high\":114688}";
/// The stream the tests record.
const CONSOLE: &str = "console[0].received";

/// Most looks for the first run of a check.
const LOOKS_MAX: usize = 100;

/// The stretch that holds every window of the rate.
fn whole() -> TimeRange {
    span(0, 1_200)
}

/// Windows of 100 ms: no two clicks fall into one.
fn short_windows() -> RateSettingsOwned {
    RateSettingsOwned::every(Nanos::new(100_000_000), Nanos::new(100_000_000))
}

/// The rate of the clicks in a sound that starts at 0: the sound, the bursts the rate reads, and the rate.
async fn rate(bench: &Bench) -> [TrackRef; 3] {
    let session = bench.served.session();
    let sound = clicks_from(bench, Some(ms(0))).await;
    let settings = BurstsSettings::DEFAULT.into();
    let job = session
        .analyses()
        .start(&Bench::person(), sound, Some(ResultLane(0)), settings)
        .await
        .expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    let bursts = analysed(&session, &Bench::person()).await.bursts[0].output;
    [sound, bursts, counted(bench, bursts, windows()).await[0].output]
}

/// A check on the rate that allows what `settings` say, put and not run yet.
async fn checked(lab: &Lab, settings: &str) -> ([TrackRef; 3], EntryRef) {
    let tracks = rate(&lab.bench).await;
    let script = lab.script("at most").await;
    let entry = lab.put(script, (tracks[2], whole()), settings).await;
    (tracks, entry)
}

/// The name of the lane the only one of `checks` reads, and how it stands to what was kept.
#[track_caller]
fn lane(checks: &[CheckResultOwned]) -> (&str, &CheckLaneStateOwned) {
    let [check] = checks else { panic!("one check: {checks:?}") };
    let lane = check.lane.as_ref().expect("it reads the lane of an analysis");
    (lane.name.as_str(), &lane.state)
}

/// Asserts that the only one of `checks` cannot run, with `why`.
#[track_caller]
fn assert_gone(checks: &[CheckResultOwned], why: &str) {
    let (CheckFoundOwned::Error(error), false) = only(checks) else {
        panic!("an error: {checks:?}")
    };
    assert!(error.message.as_str().contains(why), "{:?}", error.message);
    assert_eq!(lane(checks).1, &CheckLaneStateOwned::Gone);
}

#[tokio::test(start_paused = true)]
async fn a_check_reads_the_lane_of_an_analysis() {
    let lab = Lab::on(Bench::new());
    let (_, entry) = checked(&lab, ONE).await;
    assert_eq!(only(&lab.found().await), (&CheckFoundOwned::NotRun { why: NotRunWhy::NotAsked }, false));
    let found = lab.verify(None).await;
    let (count, first, value, limit) = failed(only(&found).0);
    assert_eq!((count, value, limit), (1, "65536 V", "49152 V"), "two clicks in the second window");
    assert!(first >= ms(700) && first <= ms(1_050), "in that window: {first:?}");
    let (name, state) = lane(&found);
    assert!(name.starts_with("Rate"), "{name}");
    assert_eq!(state, &CheckLaneStateOwned::AsPut);

    lab.change(entry, ScriptEntryChangeOwned::Settings(text(THREE))).await;
    assert_eq!(only(&lab.verify(None).await), (&CheckFoundOwned::Ok, false));
    assert_eq!(lab.lanes().await.len(), 1, "no second result");
}

#[tokio::test(start_paused = true)]
async fn new_settings_of_the_analysis_run_the_check_again_and_it_says_so() {
    let lab = Lab::on(Bench::new());
    let ([_, bursts, output], entry) = checked(&lab, ONE).await;
    let before = lab.verify(None).await;
    let was = lane(&before).0.to_owned();
    failed(only(&before).0);

    let after = counted(&lab.bench, bursts, short_windows()).await[0].output;
    assert_eq!(after.track, output.track, "the lane is the same");
    assert_ne!(after.run, output.run, "its run is not");
    let found = lab.settled().await;
    assert_eq!(only(&found), (&CheckFoundOwned::Ok, false), "it ran by itself: one click in each window now");
    let (name, CheckLaneStateOwned::Changed { was: told }) = lane(&found) else {
        panic!("it says that the lane changed: {found:?}")
    };
    assert_eq!(told.as_str(), was);
    assert_ne!(name, was, "the name tells the new window");

    lab.change(entry, ScriptEntryChangeOwned::Settings(text(ONE))).await;
    assert_eq!(
        lane(&lab.found().await).1,
        &CheckLaneStateOwned::AsPut,
        "whoever sets the check takes the lane as it is"
    );
}

#[tokio::test(start_paused = true)]
async fn a_check_that_never_ran_does_not_start_with_the_analysis() {
    let lab = Lab::on(Bench::new());
    let ([_, bursts, _], _) = checked(&lab, ONE).await;
    counted(&lab.bench, bursts, short_windows()).await;
    let found = lab.settled().await;
    assert_eq!(only(&found), (&CheckFoundOwned::NotRun { why: NotRunWhy::NotAsked }, false));
    assert_eq!(lab.runs(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_check_whose_lane_is_removed_stays_and_comes_back_with_undo() {
    let lab = Lab::on(Bench::new());
    let ([_, bursts, output], entry) = checked(&lab, ONE).await;
    lab.verify(None).await;
    let session = lab.bench.served.session();
    session.analyses().drop(&lab.cx, bursts, AnalysisKind::Rate, ResultLane(0)).await.expect("dropped");

    assert_gone(&lab.settled().await, "was removed: Rate");
    let runs = lab.runs();
    assert_gone(&lab.verify(None).await, "Undo");
    assert_eq!(lab.runs(), runs, "it does not run without its lane");
    assert_eq!(lab.found().await[0].entry, entry, "it stays");

    person(&lab.bench).undo().await;
    let found = lab.settled().await;
    assert_eq!(failed(only(&found).0).2, "65536 V", "computed and checked again");
    assert_eq!(lane(&found).1, &CheckLaneStateOwned::AsPut);
    let rates = analysed(&session, &lab.cx).await.rates;
    assert_eq!((rates.len(), rates[0].output.track, &rates[0].settings), (1, output.track, &windows()));

    session.history().redo(&lab.cx).await.expect("redone");
    assert!(analysed(&session, &lab.cx).await.rates.is_empty(), "removed again");
    assert_gone(&lab.settled().await, "was removed: Rate");
}

/// The lane comes back as it was when it was removed, not as it was when the check was put on it.
#[tokio::test(start_paused = true)]
async fn an_undo_brings_the_lane_back_with_its_last_settings() {
    let lab = Lab::on(Bench::new());
    let ([_, bursts, _], _) = checked(&lab, ONE).await;
    lab.verify(None).await;
    counted(&lab.bench, bursts, short_windows()).await;
    lab.settled().await;
    let session = lab.bench.served.session();
    session.analyses().drop(&lab.cx, bursts, AnalysisKind::Rate, ResultLane(0)).await.expect("dropped");
    assert_gone(&lab.settled().await, "was removed");

    person(&lab.bench).undo().await;
    let found = lab.settled().await;
    assert_eq!(only(&found), (&CheckFoundOwned::Ok, false));
    assert!(
        matches!(lane(&found).1, CheckLaneStateOwned::Changed { .. }),
        "still not as the check was put: {found:?}"
    );
    assert_eq!(analysed(&session, &lab.cx).await.rates[0].settings, short_windows());
}

#[tokio::test(start_paused = true)]
async fn an_undo_brings_every_step_to_the_lane_back() {
    let lab = Lab::on(Bench::new());
    let ([sound, bursts, output], _) = checked(&lab, ONE).await;
    lab.verify(None).await;
    let session = lab.bench.served.session();
    session.analyses().drop(&lab.cx, sound, AnalysisKind::Bursts, ResultLane(0)).await.expect("dropped");
    assert_gone(&lab.settled().await, "was removed: Rate");

    person(&lab.bench).undo().await;
    let found = lab.settled().await;
    assert_eq!(failed(only(&found).0).2, "65536 V");
    let now = analysed(&session, &lab.cx).await;
    assert_eq!((now.bursts.len(), now.rates.len()), (1, 1), "each once");
    assert_eq!((now.bursts[0].output.track, now.rates[0].output.track), (bursts.track, output.track));
}

/// Nothing marks a lane that no check reads: its removal is no edit of the project.
#[tokio::test(start_paused = true)]
async fn removing_a_lane_without_a_check_is_no_edit() {
    let lab = Lab::on(Bench::new());
    let ([sound, bursts, _], entry) = checked(&lab, ONE).await;
    let to = EntryPlace::OnTrack { track: sound, range: whole() };
    lab.change(entry, ScriptEntryChangeOwned::Move(to)).await;
    assert!(lab.found().await[0].lane.is_none(), "it reads the sound now");

    let session = lab.bench.served.session();
    session.analyses().drop(&lab.cx, bursts, AnalysisKind::Rate, ResultLane(0)).await.expect("dropped");
    person(&lab.bench).undo().await;
    assert!(analysed(&session, &lab.cx).await.rates.is_empty(), "the undo took back the move");
    assert_gone(&lab.found().await, "is not in this project now: Rate");
}

#[tokio::test(start_paused = true)]
async fn a_check_moves_from_a_recording_to_the_lane_of_an_analysis() {
    let lab = Lab::on(Bench::new());
    let [sound, _, output] = rate(&lab.bench).await;
    let script = lab.script("at most").await;
    let entry = lab.put(script, (sound, whole()), ONE).await;
    assert!(lab.found().await[0].lane.is_none());
    let to = EntryPlace::OnTrack { track: output, range: whole() };
    lab.change(entry, ScriptEntryChangeOwned::Move(to)).await;
    let found = lab.verify(None).await;
    assert_eq!(failed(only(&found).0).2, "65536 V");
    assert_eq!((found[0].track, lane(&found).1), (output, &CheckLaneStateOwned::AsPut));
}

#[tokio::test(start_paused = true)]
async fn a_check_on_a_lane_is_there_on_another_pc() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("rate.wwt");
    let track = {
        let lab = Lab::on(Bench::on_files_at([9; 16], crate::WALL_ZERO));
        let ([_, _, output], _) = checked(&lab, ONE).await;
        lab.verify(None).await;
        lab.bench.served.session().project().save_as(&lab.cx, at(&file)).await.expect("saved");
        output.track
    };
    let lab = Lab::on(Bench::on_files());
    lab.bench.served.session().open(&lab.cx, at(&file)).await.expect("opened");
    let found = lab.settled().await;
    assert_eq!((found.len(), found[0].track.track), (1, track), "the check is on its lane");
    assert_eq!(lane(&found).1, &CheckLaneStateOwned::AsPut);
    assert_eq!(failed(only(&found).0).2, "65536 V", "the saved result");
    assert_eq!(lab.runs(), 0, "read, not run again");
}

/// The rate of a console that is recorded: the check passes on what the rate holds first, and fails by what comes later.
#[tokio::test(start_paused = true)]
async fn a_check_follows_a_lane_that_grows_with_the_recording() {
    let lab = Lab::on(Bench::new());
    let (bench, session) = (&lab.bench, lab.bench.served.session());
    let tape = record(bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let says = async |after_ms: u64, line: &str, count: usize| {
        tokio::time::advance(Duration::from_millis(after_ms)).await;
        bench.device.consoles()[0].receive(line);
        recorded(bench, tape, count).await;
    };
    says(1, "boot", 1).await;
    let input = crate::reads::track(bench, CONSOLE).await;
    let every = RateSettingsOwned::every(Nanos::new(1_000_000_000), Nanos::new(1_000_000_000));
    session.analyses().start(&lab.cx, input, Some(ResultLane(0)), every.into()).await.expect("begun");
    // a window counts once a line comes after its end
    says(1_000, "one", 2).await;
    let output = analysed(&session, &lab.cx).await.rates[0].output;
    // far past what is recorded
    lab.put(lab.script("at most").await, (output, span(0, 60_000)), ONE).await;
    bench.served.scripts().entries().verify(&lab.cx, None).await.expect("queued");
    for _ in 0..LOOKS_MAX {
        if lab.runs() > 0 {
            break;
        }
        a_round().await;
    }
    let runs = lab.runs();
    assert!(runs > 0, "it reads the first window while the recording goes on");
    assert_eq!(only(&lab.found().await), (&CheckFoundOwned::Running, false), "and waits for more");

    says(1, "two", 3).await;
    says(1, "three", 4).await;
    bench.served.capture().stop(&lab.cx, None).await.expect("it records");
    let found = lab.settled().await;
    assert!(lab.runs() > runs, "it ran again over more");
    let (_, first, value, _) = failed(only(&found).0);
    assert_eq!(value, "98304 V", "three lines in the second window, two of them after the first look");
    assert!(first > ms(0) && first <= ms(1_000), "it is that window: {first:?}");
    assert!(!found[0].is_stale, "it read all there is");
}
