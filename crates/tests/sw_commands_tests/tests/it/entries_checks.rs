//! Checks of a recording through the gate (SCR-13): what each found, when that is old, and that none passes without data
//! or before the person's yes. The checks are in a language of the tests' own.

use crate::analyses::analysed;
use crate::project::at;
use crate::scripts::{person, text};
use crate::split::{a_round, converter_at};
use crate::{Bench, WALL_ZERO};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, SessionTime, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_decode_api::DecoderKind;
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned, Verdict};
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeData, MadeTrack, Samples, Table, Value};
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    CheckFoundOwned, CheckResultOwned, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, ScriptEntryChangeOwned,
    ScriptId, ScriptUse, Scripts as _, TextPlace,
};
use sw_session_api::{Project as _, ScriptedInfoOwned, Session as _};
use sw_settings::{AnalysisSettings, SaveData, ScriptsSettings};
use wire_weaver::CallContext;
use ww_si::Nanos;

/// Most looks of a test for the end of the checks.
const LOOKS_MAX: usize = 100;
/// The limit of a check whose entry sets none.
const HIGH: i64 = 40;

/// A language whose every text checks that the input is at most `high`; the text `broken` fails on line 3.
#[derive(Default)]
struct AtMost {
    runs: AtomicUsize,
}

impl Language for AtMost {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        Ok(())
    }

    fn settings(&self, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, Fault> {
        Ok(Value::Map(vec![("high".to_owned(), Value::Integer(HIGH))]))
    }

    fn analyse(
        &self,
        holds: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        _limits: &Limits,
        _go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.runs.fetch_add(1, Ordering::AcqRel);
        if holds == "broken" {
            let at = Some(TextPlace { line: 3, column: 1 });
            let message = "no such word".to_owned();
            return Err(Fault { kind: FaultKind::Script, at, message });
        }
        let high = settings.to_json()["high"].as_i64().expect("a whole number");
        let mut bad = Vec::new();
        if let Some((start, last)) = input.span() {
            let end = SessionTime::new(Nanos::new(last.raw() + 1));
            let over = input.edges((start, end), high as f64 + 0.5, 1, &|_| true);
            if let Some(first) = over.first() {
                let max = input.stats(first.at, end, &|_| true).expect("a sample over it").max;
                let field = |name: &str, value: String| ScriptFieldOwned { name: text(name), value: FieldValueOwned::Text(text(&value)) };
                let values = vec![field("value", format!("{max} V")), field("limit", format!("{high} V"))];
                let item = ScriptItemOwned {
                    title: text("too high"),
                    verdict: Verdict::Bad,
                    values: ww_api::prelude::MaxLen::new(values).expect("two"),
                    bytes: ww_api::prelude::MaxLen::default(),
                };
                bad.push(((first.at, end), item));
            }
        }
        Ok(vec![MadeTrack { name: "outside".to_owned(), data: MadeData::Items(bad) }])
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        let message = "the tests have no decoder".to_owned();
        Err(Fault { kind: FaultKind::Script, at: None, message })
    }
}

fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

fn span(start: i64, end: i64) -> TimeRange {
    TimeRange { start: ms(start), end: ms(end) }
}

/// A bench whose checks run in [AtMost].
struct Lab {
    bench: Bench,
    language: Arc<AtMost>,
    cx: CallContext,
}

impl Lab {
    fn on(bench: Bench) -> Self {
        let language = Arc::new(AtMost::default());
        bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
        let mut settings = AnalysisSettings::default();
        settings.script.save = SaveData::Always;
        bench.commands.use_analysis_settings(settings);
        Self { bench, language, cx: Bench::person() }
    }

    /// A finished ramp: a sample each millisecond from 0, worth 0 to 99.
    fn ramp(&self) -> TrackRef {
        let (capture, mut writer, track) = converter_at(&self.bench, 1, (1, Tick(0)));
        writer.push_samples(&(0..100).collect::<Vec<i16>>()).expect("written");
        drop(writer);
        capture.close().expect("closed");
        track
    }

    async fn script(&self, holds: &str) -> ScriptId {
        person(&self.bench).create("at most", ScriptUse::Analysis, holds).await
    }

    /// Puts a check by `script` on the stretch `range` of `track`.
    async fn put(&self, script: ScriptId, (track, range): (TrackRef, TimeRange), settings: &str) -> EntryRef {
        let new = NewEntryOwned {
            place: EntryPlace::OnTrack { track, range },
            script,
            when: EntryWhen {
                runs: EntryRuns::AsCheck,
                ways: EntryWays::Forwards,
                passes: EntryPasses::Each,
            },
            settings: text(settings),
        };
        self.bench.served.scripts().entries().put(&self.cx, new).await.expect("put")
    }

    async fn change(&self, entry: EntryRef, change: ScriptEntryChangeOwned) {
        let base = self
            .bench
            .commands
            .script_entries()
            .entries
            .iter()
            .find(|info| info.entry == entry)
            .expect("listed")
            .version;
        self.bench.served.scripts().entries().change(&self.cx, entry, base, change).await.expect("changed");
    }

    /// Runs the checks, those within `span` where one is given, to their end; what each found.
    async fn verify(&self, span: Option<TimeRange>) -> Vec<CheckResultOwned> {
        self.bench.served.scripts().entries().verify(&self.cx, span).await.expect("queued");
        for _ in 0..LOOKS_MAX {
            a_round().await;
            let checks = self.bench.served.scripts().entries().checks(&self.cx).await.expect("read");
            if checks.running.get() == 0 {
                return checks.checks.into_inner();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the checks still run");
    }

    async fn found(&self) -> Vec<CheckResultOwned> {
        self.bench.served.scripts().entries().checks(&self.cx).await.expect("read").checks.into_inner()
    }

    /// The lanes the scripts made.
    async fn lanes(&self) -> Vec<ScriptedInfoOwned> {
        analysed(&self.bench.served.session(), &self.cx).await.scripted
    }

    fn runs(&self) -> usize {
        self.language.runs.load(Ordering::Acquire)
    }
}

/// What the only one of `checks` found, and whether that is old.
#[track_caller]
fn only(checks: &[CheckResultOwned]) -> (&CheckFoundOwned, bool) {
    let [check] = checks else { panic!("one check: {checks:?}") };
    (&check.found, check.is_stale)
}

/// The count, first time, value and limit of a check that failed.
#[track_caller]
fn failed(found: &CheckFoundOwned) -> (u64, SessionTime, &str, &str) {
    match found {
        CheckFoundOwned::Bad { count, first, value, limit } => (count.get(), *first, value.as_str(), limit.as_str()),
        other => panic!("it failed: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_ramp_fails_with_its_value_its_limit_and_the_first_place() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("at most").await);
    lab.put(script, (track, span(10, 90)), "").await;
    assert_eq!(only(&lab.found().await), (&CheckFoundOwned::NotRun, false), "nothing runs before it is asked for");

    let found = lab.verify(None).await;
    let (found, is_stale) = only(&found);
    let (count, first, value, limit) = failed(found);
    assert_eq!((count, value, limit, is_stale), (1, "89 V", "40 V", false));
    assert!(first > ms(39) && first <= ms(41), "the first sample over 40: {first:?}");
}

#[tokio::test(start_paused = true)]
async fn only_checks_that_are_on_and_within_the_span_run() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("at most").await);
    lab.put(script, (track, span(0, 20)), "").await;
    lab.put(script, (track, span(30, 60)), "").await;
    let off = lab.put(script, (track, span(5, 15)), "").await;
    lab.change(off, ScriptEntryChangeOwned::Switch(false)).await;

    let mut found = lab.verify(Some(span(0, 25))).await;
    found.sort_by_key(|check| check.range.start);
    let found: Vec<_> = found.into_iter().map(|check| check.found).collect();
    assert_eq!(found, [CheckFoundOwned::Ok, CheckFoundOwned::NotRun, CheckFoundOwned::NotRun]);
    assert_eq!(lab.runs(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_span_without_a_sample_is_no_pass() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("at most").await);
    lab.put(script, (track, span(5_000, 6_000)), "").await;
    assert_eq!(only(&lab.verify(None).await), (&CheckFoundOwned::Nothing, false));
}

#[tokio::test(start_paused = true)]
async fn another_limit_makes_the_result_old_and_runs_again_on_its_lane() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("at most").await);
    let entry = lab.put(script, (track, span(10, 90)), "").await;
    lab.verify(None).await;

    lab.change(entry, ScriptEntryChangeOwned::Settings(text("{\"high\":95}"))).await;
    let old = lab.found().await;
    let (found, is_stale) = only(&old);
    assert!(is_stale, "it is of the limit before: {found:?}");
    assert_eq!(failed(found).3, "40 V");

    assert_eq!(only(&lab.verify(None).await), (&CheckFoundOwned::Ok, false));
    assert_eq!(lab.lanes().await.len(), 1, "no second lane");
}

#[tokio::test(start_paused = true)]
async fn a_check_stopped_while_its_recording_grows_never_passes() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("at most").await;
    let (_capture, mut writer, track) = converter_at(&lab.bench, 1, (1, Tick(0)));
    writer.push_samples(&(0..20).collect::<Vec<i16>>()).expect("written");
    lab.put(script, (track, span(0, 90)), "").await;
    let entries = lab.bench.served.scripts();
    entries.entries().verify(&lab.cx, None).await.expect("queued");
    a_round().await;
    assert_eq!(only(&lab.found().await).0, &CheckFoundOwned::Running, "20 of 90 samples say nothing of the rest");

    entries.entries().stop_all(&lab.cx).await.expect("stopped");
    for _ in 0..3 {
        // the task of the checks looks each 100 ms
        tokio::time::sleep(Duration::from_millis(100)).await;
        a_round().await;
    }
    writer.push_samples(&(20..60).collect::<Vec<i16>>()).expect("written");
    a_round().await;
    let found = lab.found().await;
    let (found, is_stale) = only(&found);
    assert!(is_stale || *found != CheckFoundOwned::Ok, "the samples over the limit were not read: {found:?}");
    assert_ne!(*found, CheckFoundOwned::Running, "it was stopped");
}

#[tokio::test(start_paused = true)]
async fn a_script_that_fails_says_its_line() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("broken").await);
    lab.put(script, (track, span(10, 90)), "").await;
    let found = lab.verify(None).await;
    let (CheckFoundOwned::Error(error), _) = only(&found) else {
        panic!("an error: {found:?}")
    };
    assert_eq!((error.at.map(|at| at.line), error.message.as_str()), (Some(3), "no such word"));
}

/// The analyses know no entries: the result of a check is a lane like any other, which the person removes.
#[tokio::test(start_paused = true)]
async fn undo_takes_the_check_off_and_leaves_its_result() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(), lab.script("at most").await);
    lab.put(script, (track, span(10, 90)), "").await;
    lab.verify(None).await;
    person(&lab.bench).undo().await;
    assert!(lab.found().await.is_empty(), "the check is gone");
    assert_eq!(lab.lanes().await.len(), 1, "its lane stays");
}

#[tokio::test(start_paused = true)]
async fn a_check_of_another_person_waits_for_the_first_run() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("theirs.wwt");
    {
        let theirs = Lab::on(Bench::on_files_at([9; 16], WALL_ZERO));
        let track = crate::bursts::clicks(&theirs.bench).await;
        theirs.put(theirs.script("at most").await, (track, span(0, 10)), "").await;
        theirs.bench.served.session().project().save_as(&theirs.cx, at(&file)).await.expect("saved");
    }
    let lab = Lab::on(Bench::on_files());
    lab.bench.served.session().open(&lab.cx, at(&file)).await.expect("opened");
    let found = lab.verify(None).await;
    let (CheckFoundOwned::Error(error), _) = only(&found) else {
        panic!("an error: {found:?}")
    };
    assert!(error.message.as_str().starts_with("waits for your yes"), "{error:?}");
    assert_eq!(lab.runs(), 0, "nothing of it ran");
}

#[tokio::test(start_paused = true)]
async fn a_saved_result_is_there_in_a_project_open_to_read() {
    let writer = Lab::on(Bench::on_files());
    let (track, script) = (writer.ramp(), writer.script("at most").await);
    writer.put(script, (track, span(10, 90)), "").await;
    writer.verify(None).await;
    let file = writer.bench.root.path().join("held.wwt");
    writer.bench.served.session().project().save_as(&writer.cx, at(&file)).await.expect("saved");

    let reader = Lab::on(Bench::on_files_at([8; 16], WALL_ZERO));
    reader.bench.served.session().open(&reader.cx, at(&file)).await.expect("opened to read");
    let found = reader.found().await;
    let (_, _, value, limit) = failed(only(&found).0);
    assert_eq!((value, limit), ("89 V", "40 V"));
    assert_eq!(reader.runs(), 0, "read, not run again");
}
