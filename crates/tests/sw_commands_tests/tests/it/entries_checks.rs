//! Checks of a recording through the gate (SCR-13): what each found, when that is old, and that none passes without data
//! or before the person's yes. The checks are in a language of the tests' own.

use crate::analyses::analysed;
use crate::newcomer::replaces_the_agent;
use crate::project::at;
use crate::scripts::{person, text};
use crate::sound::path;
use crate::split::{a_round, converter_at};
use crate::{Bench, WALL_ZERO};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use sw_analyses_api::ScriptedInfoOwned;
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, SessionTime, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_decode_api::DecoderKind;
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned, Verdict};
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeData, MadeTrack, Samples, Table, Value};
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    CheckFoundOwned, CheckResultOwned, EntriesError, EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, NotRunWhy,
    ScriptEntryChangeOwned, ScriptId, ScriptUse, Scripts as _, TextPlace,
};
use sw_session_api::{FileOpened, FilePathOwned, OntoStart, Project as _, Session as _, Spill, Tapes as _};
use sw_settings::{AddedRun, AnalysisKind, AnalysisSettings, SaveData, ScriptsSettings};
use sw_sound_testkit::Clip;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_si::Nanos;

/// Most looks of a test for the end of the checks.
const LOOKS_MAX: usize = 100;
/// Samples a second of a ramp.
const RATE: u32 = 1_000;
/// What a sample of a ramp is worth 1 of: its file is 16 bits wide, and full scale reads as 1.
const FULL_SCALE: f64 = 32_768.0;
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
            let level = (high as f64 + 0.5) / FULL_SCALE;
            // a series that is over it from its first sample on crosses nothing
            let after_first = SessionTime::new(Nanos::new(start.raw() + 1));
            let begins_over = input.stats(start, after_first, &|_| true).is_some_and(|first| first.max > level);
            let crossed = || input.edges((start, end), level, 1, &|_| true).first().map(|edge| edge.at);
            if let Some(first) = begins_over.then_some(start).or_else(crossed) {
                let max = input.stats(first, end, &|_| true).expect("a sample over it").max * FULL_SCALE;
                let field = |name: &str, value: String| ScriptFieldOwned { name: text(name), value: FieldValueOwned::Text(text(&value)) };
                let values = vec![field("value", format!("{max} V")), field("limit", format!("{high} V"))];
                let item = ScriptItemOwned {
                    title: text("too high"),
                    verdict: Verdict::Bad,
                    values: ww_api::prelude::MaxLen::new(values).expect("two"),
                    bytes: ww_api::prelude::MaxLen::default(),
                };
                bad.push(((first, end), item));
            }
        }
        Ok(vec![MadeTrack { name: "outside".to_owned(), data: MadeData::Items(bad) }])
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        let message = "the tests have no decoder".to_owned();
        Err(Fault { kind: FaultKind::Script, at: None, message })
    }
}

pub(crate) fn ms(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

pub(crate) fn span(start: i64, end: i64) -> TimeRange {
    TimeRange { start: ms(start), end: ms(end) }
}

/// A bench whose checks run in [AtMost].
pub(crate) struct Lab {
    pub(crate) bench: Bench,
    language: Arc<AtMost>,
    pub(crate) cx: CallContext,
}

impl Lab {
    pub(crate) fn on(bench: Bench) -> Self {
        Self::with(bench, AddedRun::Compute)
    }

    /// [Self::on], where a file placed on a checked track later is `added`.
    pub(crate) fn with(bench: Bench, added: AddedRun) -> Self {
        let language = Arc::new(AtMost::default());
        bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
        let mut settings = AnalysisSettings::default();
        settings.script = AnalysisKind { save: SaveData::Always, added };
        bench.commands.use_analysis_settings(settings);
        Self { bench, language, cx: Bench::person() }
    }

    /// The file of a ramp of `length` samples, one each millisecond, worth 0, 1, 2 and so on.
    fn file(&self, name: &str, length: i64) -> FilePathOwned {
        let file = self.bench.root.path().join(name);
        let samples: Vec<i64> = (0..length).collect();
        Clip { rate: RATE, bytes: 2 }.wav(&file, &samples).expect("the clip written");
        path(file.to_str().expect("a scratch path is text"))
    }

    /// A ramp of `length` samples opened at 0, as a file of the session's tape: only what is on a tape takes an entry.
    async fn ramp(&self, length: i64) -> TrackRef {
        let (session, file) = (self.bench.served.session(), self.file("ramp.wav", length));
        let opened = session.tapes().open_sound(&self.cx, file, Some(ms(0)), false).await.expect("opened");
        let run = self.bench.read(opened).await.run;
        let captures = self.bench.commands.captures();
        let (track, _) = sw_sound::sound_track(captures.store(), run).expect("readable").expect("a sound track");
        TrackRef { run, track }
    }

    /// Places a second ramp of `length` samples on `track`, from `start` on.
    async fn ramp_onto(&self, track: TrackRef, start: SessionTime, length: i64) {
        let (session, file) = (self.bench.served.session(), self.file("later.wav", length));
        let opened = session.tapes().open_file_onto(&self.cx, file, track, OntoStart::At(start), Spill::Ask).await;
        let FileOpened::Sound(opened) = opened.expect("placed") else {
            panic!("a sound, read at once")
        };
        self.bench.read(opened).await;
    }

    pub(crate) async fn script(&self, holds: &str) -> ScriptId {
        person(&self.bench).create("at most", ScriptUse::Analysis, holds).await
    }

    /// Puts a check by `script` on the stretch `range` of `track`.
    pub(crate) async fn put(&self, script: ScriptId, on: (TrackRef, TimeRange), settings: &str) -> EntryRef {
        self.try_put(script, on, settings).await.expect("put")
    }

    pub(crate) async fn try_put(
        &self,
        script: ScriptId,
        (track, range): (TrackRef, TimeRange),
        settings: &str,
    ) -> Result<EntryRef, CallError<EntriesError>> {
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
        self.bench.served.scripts().entries().put(&self.cx, new).await
    }

    pub(crate) async fn change(&self, entry: EntryRef, change: ScriptEntryChangeOwned) {
        self.try_change(entry, change).await.expect("changed");
    }

    pub(crate) async fn try_change(&self, entry: EntryRef, change: ScriptEntryChangeOwned) -> Result<EntryRef, CallError<EntriesError>> {
        let base = self
            .bench
            .commands
            .script_entries()
            .entries
            .iter()
            .find(|info| info.entry == entry)
            .expect("listed")
            .version;
        self.bench.served.scripts().entries().change(&self.cx, entry, base, change).await
    }

    /// Runs the checks, those within `span` where one is given, to their end; what each found.
    pub(crate) async fn verify(&self, span: Option<TimeRange>) -> Vec<CheckResultOwned> {
        self.bench.served.scripts().entries().verify(&self.cx, span).await.expect("queued");
        self.settled().await
    }

    /// Lets the checks that run or wait come to their end; what each found.
    pub(crate) async fn settled(&self) -> Vec<CheckResultOwned> {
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

    pub(crate) async fn found(&self) -> Vec<CheckResultOwned> {
        self.bench.served.scripts().entries().checks(&self.cx).await.expect("read").checks.into_inner()
    }

    /// The lanes the scripts made.
    pub(crate) async fn lanes(&self) -> Vec<ScriptedInfoOwned> {
        analysed(&self.bench.served.session(), &self.cx).await.scripted
    }

    pub(crate) fn runs(&self) -> usize {
        self.language.runs.load(Ordering::Acquire)
    }
}

/// What the only one of `checks` found, and whether that is old.
#[track_caller]
pub(crate) fn only(checks: &[CheckResultOwned]) -> (&CheckFoundOwned, bool) {
    let [check] = checks else { panic!("one check: {checks:?}") };
    (&check.found, check.is_stale)
}

/// The count, first time, value and limit of a check that failed.
#[track_caller]
pub(crate) fn failed(found: &CheckFoundOwned) -> (u64, SessionTime, &str, &str) {
    match found {
        CheckFoundOwned::Bad { count, first, value, limit } => (count.get(), *first, value.as_str(), limit.as_str()),
        other => panic!("it failed: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_ramp_fails_with_its_value_its_limit_and_the_first_place() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(100).await, lab.script("at most").await);
    lab.put(script, (track, span(10, 90)), "").await;
    assert_eq!(
        only(&lab.found().await),
        (&CheckFoundOwned::NotRun { why: NotRunWhy::NotAsked }, false),
        "nothing runs before it is asked for"
    );

    let found = lab.verify(None).await;
    let (found, is_stale) = only(&found);
    let (count, first, value, limit) = failed(found);
    assert_eq!((count, value, limit, is_stale), (1, "89 V", "40 V", false));
    assert!(first > ms(39) && first <= ms(41), "the first sample over 40: {first:?}");
}

#[tokio::test(start_paused = true)]
async fn only_checks_that_are_on_and_within_the_span_run() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(100).await, lab.script("at most").await);
    lab.put(script, (track, span(0, 20)), "").await;
    lab.put(script, (track, span(30, 60)), "").await;
    let off = lab.put(script, (track, span(5, 15)), "").await;
    lab.change(off, ScriptEntryChangeOwned::Switch(false)).await;

    let mut found = lab.verify(Some(span(0, 25))).await;
    found.sort_by_key(|check| check.range.start);
    let found: Vec<_> = found.into_iter().map(|check| check.found).collect();
    // by start: the whole one, the one that is off, the one past the span
    let not_run = |why| CheckFoundOwned::NotRun { why };
    assert_eq!(found, [CheckFoundOwned::Ok, not_run(NotRunWhy::Off), not_run(NotRunWhy::NotAsked)]);
    assert_eq!(lab.runs(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_span_without_a_sample_is_no_pass() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(100).await, lab.script("at most").await);
    lab.put(script, (track, span(5_000, 6_000)), "").await;
    assert_eq!(only(&lab.verify(None).await), (&CheckFoundOwned::Nothing, false));
}

#[tokio::test(start_paused = true)]
async fn another_limit_makes_the_result_old_and_runs_again_on_its_lane() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(100).await, lab.script("at most").await);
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

/// A file placed within the stretch is data the result knows nothing of, until its part is made.
#[tokio::test(start_paused = true)]
async fn a_file_added_within_the_stretch_makes_the_result_old() {
    let lab = Lab::with(Bench::new(), AddedRun::Wait);
    let (track, script) = (lab.ramp(30).await, lab.script("at most").await);
    lab.put(script, (track, span(0, 200)), "").await;
    assert_eq!(only(&lab.verify(None).await), (&CheckFoundOwned::Ok, false));

    lab.ramp_onto(track, ms(300), 100).await;
    assert_eq!(
        only(&lab.found().await),
        (&CheckFoundOwned::Ok, false),
        "a file outside the stretch changes nothing"
    );
    lab.ramp_onto(track, ms(100), 100).await;
    assert_eq!(only(&lab.found().await), (&CheckFoundOwned::Ok, true), "no pass: the new file was not read");

    let found = lab.verify(None).await;
    let (found, is_stale) = only(&found);
    let (_, first, value, _) = failed(found);
    assert_eq!((value, is_stale), ("99 V", false), "both files are read");
    assert!(first > ms(139) && first <= ms(141), "the place in the second file: {first:?}");
}

#[tokio::test(start_paused = true)]
async fn a_check_stopped_before_its_end_is_no_pass() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(30).await, lab.script("at most").await);
    lab.put(script, (track, span(0, 30)), "").await;
    let scripts = lab.bench.served.scripts();
    scripts.entries().verify(&lab.cx, None).await.expect("queued");
    scripts.entries().stop_all(&lab.cx).await.expect("stopped");
    for _ in 0..3 {
        // the task of the checks looks each 100 ms
        tokio::time::sleep(Duration::from_millis(100)).await;
        a_round().await;
    }
    assert_eq!(only(&lab.found().await), (&CheckFoundOwned::NotRun { why: NotRunWhy::Stopped }, false));
}

/// A recording on no tape, or another project's, is a place the caller names: that is no fault of the app.
#[tokio::test(start_paused = true)]
async fn a_track_the_session_does_not_hold_is_refused_as_an_argument() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(30).await, lab.script("at most").await);
    let (_capture, _writer, stray) = converter_at(&lab.bench, 1, (1, Tick(0)));
    let refused = lab.try_put(script, (stray, span(0, 20)), "").await;
    assert!(matches!(refused, Err(CallError::Common(_))), "{refused:?}");
    assert!(lab.found().await.is_empty(), "nothing is put");

    let entry = lab.put(script, (track, span(0, 20)), "").await;
    let to = EntryPlace::OnTrack { track: stray, range: span(0, 20) };
    let refused = lab.try_change(entry, ScriptEntryChangeOwned::Move(to)).await;
    assert!(
        matches!(refused, Err(CallError::Common(_))),
        "the entry is known, its new place is not: {refused:?}"
    );
    assert_eq!(lab.found().await[0].track, track, "it stays where it was");
}

#[tokio::test(start_paused = true)]
async fn a_script_that_fails_says_its_line() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(100).await, lab.script("broken").await);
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
    let (track, script) = (lab.ramp(100).await, lab.script("at most").await);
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
    let (track, script) = (writer.ramp(100).await, writer.script("at most").await);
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

#[tokio::test(start_paused = true)]
async fn a_check_that_waits_runs_for_nobody_who_gets_the_connection_of_its_caller() {
    let lab = Lab::on(Bench::new());
    let (track, script) = (lab.ramp(30).await, lab.script("at most").await);
    lab.put(script, (track, span(0, 30)), "").await;
    let scripts = lab.bench.served.scripts();
    scripts.entries().verify(&Bench::agent(), None).await.expect("queued");
    replaces_the_agent(&lab.bench);
    let checks = lab.settled().await;
    let (found, _) = only(&checks);
    assert!(format!("{found:?}").contains("is gone"), "{found:?}");
    assert_eq!(lab.runs(), 0, "nothing ran");

    scripts.entries().verify(&Bench::agent(), None).await.expect("queued by the newcomer");
    replaces_the_agent(&lab.bench);
    scripts.entries().verify(&lab.cx, None).await.expect("asked for by the person too");
    lab.settled().await;
    assert_eq!(lab.runs(), 1, "it runs for who is there");
}
