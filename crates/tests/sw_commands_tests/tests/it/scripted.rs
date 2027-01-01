//! A script as an analysis through the gate (SCR-4), in a language of the tests' own that counts its runs: a text is
//! `mean`, which makes a series and an item, `mean` with more words behind it, `nothing`, which makes no track,
//! `many`, which makes 60,000 values, `broken`, which fails on line 3, or `unset`, whose `settings` fail on line 3.

use crate::analyses::{analysed, assert_matches_the_menu};
use crate::exports::{id, settings};
use crate::project::at;
use crate::split::{a_round, converter, converter_at};
use crate::{Bench, WALL_ZERO};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;
use sw_analyses_api::{
    Analyses as _, AnalysisKind, AnalysisOfferOwned, AnalysisSettingsOwned, OFFERS_MAX, ResultLane, ScriptedInfoOwned,
    ScriptedSettingsOwned,
};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::{SeriesTrack, Tick, TrackHints};
use sw_capture_api::{Capture as _, UncertaintySource, ValueAtOwned, ValuesQueryOwned};
use sw_decode_api::DecoderKind;
use sw_exports_api::{ExportWhatOwned, Exports as _, SeriesExportOwned};
use sw_items::script::{ScriptItemOwned, Verdict};
use sw_jobs::scripted::chosen;
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeData, MadeTrack, Samples, Spread, Table, Value};
use sw_script_api::{
    NewScriptOwned, SCRIPTS_MAX, ScriptId, ScriptRevision, ScriptRunOn, ScriptRunSpec, ScriptUse, Scripts as _, TextChangeOwned, TextPlace,
};
use sw_session_api::{Bands as _, History as _, JobId, JobInfoOwned, JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use sw_settings::{AnalysisSettings, SaveData, ScriptsSettings};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;
use ww_tape::{Element, Magnitude};

/// The tests' language.
#[derive(Default)]
struct Counts {
    /// How often it ran the `analyse` of a text.
    runs: AtomicUsize,
    /// How often it ran the `settings` of a text.
    asked: AtomicUsize,
    /// The thread that ran the last `settings`.
    asked_on: Mutex<Option<ThreadId>>,
}

impl Counts {
    fn runs(&self) -> usize {
        self.runs.load(Ordering::Acquire)
    }
}

impl Language for Counts {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        Ok(())
    }

    fn settings(&self, text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, Fault> {
        self.asked.fetch_add(1, Ordering::AcqRel);
        *self.asked_on.lock().expect("no test panicked") = Some(std::thread::current().id());
        if text == "unset" {
            let at = Some(TextPlace { line: 3, column: 1 });
            let message = "no such level".to_owned();
            return Err(Fault { kind: FaultKind::Script, at, message });
        }
        Ok(Value::Map(vec![("level".to_owned(), Value::Integer(1))]))
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        _limits: &Limits,
        _go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        self.runs.fetch_add(1, Ordering::AcqRel);
        let fault = |message: &str| {
            let at = Some(TextPlace { line: 3, column: 1 });
            Fault { kind: FaultKind::Script, at, message: message.to_owned() }
        };
        if text == "nothing" {
            return Ok(Vec::new());
        }
        if text == "many" {
            let points = (0..60_000)
                .map(|us: i32| (SessionTime::new(Nanos::new(i64::from(us) * 1_000)), f64::from(us)))
                .collect();
            let data = MadeData::Series { unit: "V".to_owned(), points, spread: Vec::new() };
            return Ok(vec![MadeTrack { name: "many".to_owned(), data }]);
        }
        if !text.starts_with("mean") {
            return Err(fault("not a word it knows"));
        }
        let span = input.span().ok_or_else(|| fault("no sample"))?;
        let stats = input.stats(span.0, span.1, &|_| true).ok_or_else(|| fault("no sample in it"))?;
        let series = MadeData::Series {
            unit: "V".to_owned(),
            points: vec![(span.0, stats.mean), (span.1, stats.mean)],
            // of the first alone: the second is as any other value
            spread: vec![Spread {
                at: span.0,
                mean: stats.mean,
                deviation: stats.deviation.expect("more than one sample"),
            }],
        };
        let item = ScriptItemOwned {
            title: short(&settings.to_json().to_string()),
            verdict: Verdict::Unchecked,
            values: MaxLen::new(Vec::new()).expect("none"),
            bytes: MaxLen::new(Vec::new()).expect("none"),
        };
        let track = |name: &str, data| MadeTrack { name: name.to_owned(), data };
        Ok(vec![track("mean", series), track("found", MadeData::Items(vec![(span, item)]))])
    }

    fn decoder(&self, _name: &str, _text: &str, _limits: &Limits, _go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        Err(Fault {
            kind: FaultKind::Script,
            at: None,
            message: "the tests have no decoder".to_owned(),
        })
    }
}

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

fn ms(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// A bench whose scripts run in [Counts].
struct Lab {
    bench: Bench,
    language: Arc<Counts>,
    cx: CallContext,
}

impl Lab {
    fn on(bench: Bench) -> Self {
        let language = Arc::new(Counts::default());
        bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
        Self { bench, language, cx: Bench::person() }
    }

    /// An analysis script called `ripple` with `holds`.
    async fn script(&self, holds: &str) -> ScriptId {
        let new = NewScriptOwned {
            name: short("ripple"),
            used_as: ScriptUse::Analysis,
            text: short(holds),
        };
        self.bench.served.scripts().create(&self.cx, new).await.expect("it is made")
    }

    /// Gives `script` the text `holds`; its new revision.
    async fn edit(&self, script: ScriptId, holds: &str) -> ScriptRevision {
        let scripts = self.bench.served.scripts();
        let base = scripts.get(&self.cx, script).await.expect("it is there").info.revision;
        scripts.edit(&self.cx, script, base, TextChangeOwned::Whole(short(holds))).await.expect("changed")
    }

    /// A series of one channel at 1 kHz that holds 0 to 99, its run closed.
    fn series(&self) -> TrackRef {
        self.series_at((1, Tick(0)))
    }

    /// [Self::series] on the same track as the run of nonce `at.0`, from `at.1` on.
    fn series_at(&self, at: (u64, Tick)) -> TrackRef {
        let (capture, mut writer, input) = converter_at(&self.bench, 1, at);
        writer.push_samples(&(0..100).collect::<Vec<i16>>()).expect("written");
        drop(writer);
        capture.close().expect("closed");
        input
    }

    async fn try_start(&self, input: TrackRef, script: ScriptId, settings: &str) -> Result<JobId, CallError<SessionError>> {
        let settings = AnalysisSettingsOwned::Script(ScriptedSettingsOwned { script, settings: short(settings) });
        self.bench.served.session().analyses().start(&self.cx, input, Some(ResultLane(0)), settings).await
    }

    /// Runs `script` over `input` to its end; its result.
    async fn made(&self, input: TrackRef, script: ScriptId) -> ScriptedInfoOwned {
        let job = self.try_start(input, script, "").await.expect("begun");
        assert_eq!(self.bench.ended(job).await, JobStateOwned::Done, "the script runs through");
        self.one().await
    }

    async fn all(&self) -> Vec<ScriptedInfoOwned> {
        analysed(&self.bench.served.session(), &self.cx).await.scripted
    }

    /// The session's one result of a script.
    async fn one(&self) -> ScriptedInfoOwned {
        let mut all = self.all().await;
        assert_eq!(all.len(), 1, "one result: {all:?}");
        all.remove(0)
    }

    async fn job(&self, job: Option<JobId>) -> JobInfoOwned {
        self.bench.served.session().jobs().one(&self.cx, job.expect("it has a job")).await.expect("listed")
    }

    /// Why lanes of scripts have no result, as the timeline marks them.
    async fn trouble(&self) -> Vec<String> {
        let jobs = self.bench.served.session().jobs().list(&self.cx).await.expect("listed").into_inner();
        let known = sw_jobs::Known { scripted: self.all().await, ..sw_jobs::Known::default() };
        let told = sw_jobs::without_result(&known, &jobs).into_iter();
        told.map(|(_, _, why)| why.to_string()).collect()
    }

    /// The menu entry of `script` on the lane of `track`.
    async fn entry(&self, track: TrackId, script: ScriptId) -> AnalysisOfferOwned {
        assert_matches_the_menu(&self.bench, &self.cx, track).await;
        let offers = self.bench.served.session().analyses().offers(&self.cx, track).await.expect("read").into_inner();
        offers
            .into_iter()
            .find(|offer| chosen(offer.id.as_str()) == Some(script))
            .expect("the script is offered")
    }

    /// Whether the timeline shows `track`.
    fn shows(&self, track: TrackRef) -> bool {
        sw_jobs::runs_over(self.bench.commands.captures().store(), track.track).contains(&track.run)
    }

    /// The payloads of the items on `track`.
    fn items(&self, track: TrackRef) -> Vec<Vec<u8>> {
        let captures = self.bench.commands.captures();
        let held = captures.store().read_run(track.run).expect("the run reads");
        held.chain_of(track.track)
            .items(track.track, None)
            .expect("its items read")
            .items
            .into_iter()
            .map(|item| item.payload)
            .collect()
    }
}

/// How `job` failed.
fn why(job: &JobInfoOwned) -> &str {
    match &job.state {
        JobStateOwned::Failed { error } => error.as_str(),
        other => panic!("it failed: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_script_runs_over_a_series_and_its_tracks_lie_in_one_run() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let entry = lab.entry(input.track, script).await;
    assert_eq!((entry.label.as_str(), entry.off), ("ripple", None), "the menu names it");

    let made = lab.made(input, script).await;
    assert_eq!((made.input, made.lane, made.revision), (input, ResultLane(0), ScriptRevision(1)));
    let [second] = made.more.as_slice() else {
        panic!("two tracks: {made:?}")
    };
    assert_eq!(second.run, made.output.run, "in one run");
    assert_eq!(made.written.get(), 3, "two values and an item");
    assert!(lab.shows(made.output) && lab.shows(*second), "each is a lane");
    assert_eq!(lab.items(*second).len(), 1, "the item is there");
    let described = lab.bench.commands.captures().store().described(made.output.run).expect("described");
    let series = described.track_by_id(made.output.track).expect("the first track");
    assert_eq!(series.label, "mean", "as the script named it");
}

/// TL-387: a mean the app computed tells how far its samples lie from it, and a value beside it tells nothing.
#[tokio::test(start_paused = true)]
async fn a_mean_is_told_with_the_spread_of_its_samples() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let made = lab.made(input, script).await;
    let capture = lab.bench.served.capture();
    let said = async |at| {
        let query = ValuesQueryOwned {
            tracks: MaxLen::new(vec![made.output]).expect("one"),
            at,
            after: None,
            limit: 1,
        };
        match capture.values_at(&lab.cx, query).await.expect("it reads").values.into_inner().remove(0).value {
            ValueAtOwned::Held(held) => held,
            other => panic!("no value: {other:?}"),
        }
    };
    let first = said(ms(0)).await;
    let uncertainty = first.number.as_ref().and_then(|number| number.uncertainty).expect("the mean of 99 samples");
    assert_eq!(uncertainty.source, UncertaintySource::Averaged);
    assert!(uncertainty.plus_minus > 0.0, "{uncertainty:?}");
    assert!(first.line.contains(" ± ") && first.line.ends_with('V'), "{first:?}");
    let item = capture.value_at(&lab.cx, made.output, ms(0)).await.expect("it reads").expect("a value");
    let field = item
        .fields
        .iter()
        .flat_map(|fields| fields.iter())
        .find(|field| field.name.as_str() == "uncertainty")
        .expect("it is told");
    assert!(field.value.contains("standard deviation"), "{field:?}");

    let what = ExportWhatOwned::Series(SeriesExportOwned { track: made.output, span: None, channels: MaxLen::default() });
    let shown = lab.bench.served.session().exports().preview(&lab.cx, what, id("csv"), settings("")).await;
    let shown = shown.expect("a preview");
    let last =
        |row: &sw_exports_api::ExportRowOwned| row.cells.last().cloned().flatten().and_then(|cell| cell.as_str().parse::<f64>().ok());
    let columns: Vec<_> = shown.rows.iter().filter_map(last).collect();
    assert_eq!(columns.first(), Some(&uncertainty.plus_minus), "a file has it in a column of its own: {shown:?}");

    let second = said(ms(99)).await;
    assert_eq!(second.number.expect("a number").uncertainty, None, "a value the script put itself");
    assert!(!second.line.contains('±'), "{}", second.line.as_str());
}

/// TL-387: the band of a mean names its source, is turned off and comes back by an undo; a series that was recorded has none.
#[tokio::test(start_paused = true)]
async fn the_band_of_a_mean_is_turned_off_and_a_recorded_series_has_none() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let mean = lab.made(input, script).await.output.track;
    let session = lab.bench.served.session();
    let bands = session.bands();
    let told = async |track| bands.get(&lab.cx, track).await.expect("the track is there");

    let recorded = told(input.track).await;
    assert_eq!(recorded.source, None, "nothing is made up");
    assert!(recorded.why.expect("the reason").as_str().contains("declares no accuracy"));
    let first = told(mean).await;
    assert!(first.source.expect("the app averaged it").as_str().contains("standard deviation"));
    assert_eq!((first.shows, first.why), (true, None));

    bands.show(&lab.cx, mean, false).await.expect("turned off");
    assert!(!told(mean).await.shows);
    bands.show(&lab.cx, mean, false).await.expect("it is off already, and no change");
    session.history().undo(&lab.cx).await.expect("one step");
    assert!(told(mean).await.shows);
    bands.show(&lab.cx, mean, false).await.expect("turned off");
    bands.show(&lab.cx, mean, true).await.expect("turned on");
    assert!(told(mean).await.shows);

    let unknown = bands.show(&lab.cx, TrackId(mean.0 ^ 1), false).await;
    let wanted = SessionError::Lookup { lookup: LookupError::UnknownTrack };
    assert!(matches!(unknown, Err(CallError::Api(why)) if why == wanted));
}

#[tokio::test(start_paused = true)]
async fn a_lane_that_is_no_series_offers_a_script_with_the_reason_it_cannot() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let made = lab.made(lab.series(), script).await;
    let items = made.more[0];
    let entry = lab.entry(items.track, script).await;
    assert!(entry.off.expect("off").as_str().contains("a series of numbers"), "it says what a script reads");
    let refused = lab.try_start(items, script, "").await;
    assert!(matches!(refused, Err(CallError::Api(SessionError::NotSeries))), "nor does the command: {refused:?}");
}

#[tokio::test(start_paused = true)]
async fn the_commands_settings_replace_the_scripts_and_a_wrong_one_is_refused_by_its_name() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    for (given, key) in [("{\"leevl\":2}", "leevl"), ("{\"level\":\"high\"}", "level")] {
        let refused = lab.try_start(input, script, given).await.expect_err("refused");
        assert!(format!("{refused:?}").contains(key), "it names {key}: {refused:?}");
    }
    assert_eq!((lab.language.runs(), lab.all().await.len()), (0, 0), "before any job");

    let job = lab.try_start(input, script, "{\"level\":2}").await.expect("begun");
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done);
    let item = lab.items(lab.one().await.more[0]).remove(0);
    let title = b"{\"level\":2}";
    assert!(item.windows(title.len()).any(|part| part == title), "`analyse` got the 2");
}

#[tokio::test(start_paused = true)]
async fn a_new_text_runs_again_and_one_that_fails_leaves_the_result_stale() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let first = lab.made(input, script).await;

    let revision = lab.edit(script, "broken").await;
    a_round().await;
    let stale = lab.one().await;
    let job = lab.job(stale.job).await;
    assert_eq!(why(&job), "line 3: not a word it knows", "the lane says where");
    assert_eq!((stale.output, stale.revision), (first.output, first.revision), "the result before stays");
    assert_ne!(stale.revision, revision, "and is of an older text");
    assert!(lab.shows(first.output), "it still shows");
    assert_eq!(lab.language.runs(), 2, "the text that failed ran once");

    // another job's end looks at every lane again
    let other = crate::bursts::clicks(&lab.bench).await;
    let settings = sw_analyses_api::BurstsSettings::DEFAULT.into();
    let bursts = lab.bench.served.session().analyses().start(&lab.cx, other, None, settings).await.expect("begun");
    assert_eq!(lab.bench.ended(bursts).await, JobStateOwned::Done);
    a_round().await;
    assert_eq!(lab.language.runs(), 2, "not again before it changes");

    let revision = lab.edit(script, "mean and more").await;
    a_round().await;
    let fresh = lab.one().await;
    assert_eq!(fresh.revision, revision, "the next text gave a result");
    assert_ne!(fresh.output.run, first.output.run, "a run of its own");
    assert_eq!(fresh.output.track, first.output.track, "on the same lane");
    assert!(lab.shows(fresh.output) && !lab.shows(first.output), "in place of the old one");
    assert_eq!(lab.language.runs(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_run_by_itself_counts_as_who_added_the_lane() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let settings = AnalysisSettingsOwned::Script(ScriptedSettingsOwned { script, settings: short("") });
    let session = lab.bench.served.session();
    let job = session.analyses().start(&Bench::agent(), input, None, settings).await.expect("an agent adds it");
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done);
    lab.edit(script, "mean and more").await;
    a_round().await;
    let again = lab.job(lab.one().await.job).await;
    assert_ne!(again.id, job, "the person's edit ran it again");
    assert_eq!(again.actor, Bench::agent_id(), "for the agent");
}

#[tokio::test(start_paused = true)]
async fn while_its_input_records_a_script_runs_at_most_once_a_second() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let (capture, mut writer, input) = converter(&lab.bench, 1);
    writer.push_samples(&(0..10).collect::<Vec<i16>>()).expect("written");
    let job = lab.try_start(input, script, "").await.expect("begun");
    a_round().await;
    assert_eq!(lab.language.runs(), 1, "over what is there");
    let first = lab.one().await;
    assert_eq!(first.revision, ScriptRevision(1), "and shows it");

    for n in 1..5_i16 {
        writer.push_samples(&(n * 10..n * 10 + 10).collect::<Vec<i16>>()).expect("written");
        a_round().await;
    }
    assert_eq!(lab.language.runs(), 1, "four blocks within the second run nothing");
    tokio::time::advance(Duration::from_millis(1_001)).await;
    a_round().await;
    assert_eq!(lab.language.runs(), 2, "the second is over");
    assert_eq!(lab.job(Some(job)).await.state, JobStateOwned::Running, "one job follows the recording");

    writer.push_samples(&(50..60).collect::<Vec<i16>>()).expect("written");
    drop(writer);
    capture.close().expect("closed");
    a_round().await;
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done, "it ends with the recording");
    assert_eq!(lab.language.runs(), 3, "the last run reads the end without waiting");
    let last = lab.one().await;
    assert!(lab.shows(last.output) && !lab.shows(first.output), "one result shows");
}

#[tokio::test(start_paused = true)]
async fn an_error_while_its_input_records_is_told_and_the_script_runs_again() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let (capture, mut writer, input) = converter(&lab.bench, 1);
    let job = lab.try_start(input, script, "").await.expect("begun");
    a_round().await;
    assert_eq!(lab.language.runs(), 1, "over a recording with no sample yet");
    assert_eq!(lab.job(Some(job)).await.state, JobStateOwned::Running, "the job goes on");
    let told = lab.trouble().await;
    assert!(
        told.iter().all(|why| why.contains("line 3: no sample")) && !told.is_empty(),
        "its lane says why: {told:?}"
    );

    writer.push_samples(&(0..10).collect::<Vec<i16>>()).expect("written");
    tokio::time::advance(Duration::from_millis(1_001)).await;
    a_round().await;
    assert_eq!(lab.language.runs(), 2, "again once there are samples");
    assert_eq!(lab.one().await.revision, ScriptRevision(1), "and it shows what it made");
    assert_eq!(lab.trouble().await, Vec::<String>::new(), "the error is over");

    drop(writer);
    capture.close().expect("closed");
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_script_that_keeps_failing_waits_longer_each_time_and_fails_with_the_recording() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("broken").await;
    let (capture, mut writer, input) = converter(&lab.bench, 1);
    let job = lab.try_start(input, script, "").await.expect("begun");
    let mut runs = Vec::new();
    for n in 0..16_i16 {
        a_round().await;
        runs.push(lab.language.runs());
        writer.push_samples(&(n * 10..n * 10 + 10).collect::<Vec<i16>>()).expect("written");
        a_round().await;
        tokio::time::advance(Duration::from_millis(1_001)).await;
    }
    assert_eq!(runs, [1, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 4, 5], "after 1, 2, 4 and 8 seconds");

    drop(writer);
    capture.close().expect("closed");
    a_round().await;
    lab.bench.ended(job).await;
    assert_eq!(why(&lab.job(Some(job)).await), "line 3: not a word it knows", "no more input comes");
}

#[tokio::test(start_paused = true)]
async fn a_new_text_replaces_the_one_that_follows_a_recording() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let (capture, mut writer, input) = converter(&lab.bench, 1);
    writer.push_samples(&(0..10).collect::<Vec<i16>>()).expect("written");
    let first = lab.try_start(input, script, "").await.expect("begun");
    a_round().await;

    let revision = lab.edit(script, "mean and more").await;
    a_round().await;
    assert_eq!(lab.job(Some(first)).await.state, JobStateOwned::Cancelled, "the old text ends");
    let now = lab.one().await;
    assert_eq!(now.revision, revision, "the lane shows the new one's result");
    assert_ne!(now.job, Some(first), "from a job of its own");
    assert_eq!(lab.job(now.job).await.state, JobStateOwned::Running, "which follows the recording");
    assert_eq!(lab.language.runs(), 2, "each text ran once");

    drop(writer);
    capture.close().expect("closed");
    assert_eq!(lab.bench.ended(now.job.expect("a job")).await, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_removed_script_ends_while_it_follows_a_recording() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let (_capture, mut writer, input) = converter(&lab.bench, 1);
    writer.push_samples(&(0..10).collect::<Vec<i16>>()).expect("written");
    let job = lab.try_start(input, script, "").await.expect("begun");
    a_round().await;
    let made = lab.one().await;

    lab.bench.served.scripts().remove(&lab.cx, script).await.expect("removed");
    a_round().await;
    assert_eq!(lab.job(Some(job)).await.state, JobStateOwned::Cancelled, "its job ends");
    writer.push_samples(&(10..20).collect::<Vec<i16>>()).expect("written");
    tokio::time::advance(Duration::from_millis(1_001)).await;
    a_round().await;
    assert_eq!(lab.language.runs(), 1, "and it runs no more");
    assert_eq!(lab.one().await.output, made.output, "what it made stays");
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_first_run_leaves_no_result() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let job = lab.try_start(input, script, "").await.expect("begun");
    let empty = lab.one().await;
    lab.bench.served.session().jobs().cancel(&lab.cx, job).await.expect("it runs");
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Cancelled);
    assert_eq!((lab.all().await.len(), lab.language.runs()), (0, 0), "nothing half made is listed");
    assert!(!lab.shows(empty.output), "nor shown");
}

#[tokio::test(start_paused = true)]
async fn a_part_that_was_stopped_begins_again_only_by_the_person() {
    let lab = Lab::on(Bench::new());
    let script = lab.script("mean").await;
    let first = lab.made(lab.series(), script).await;
    let placed = lab.series_at((2, Tick(1_000_000_000)));
    assert_eq!(placed.track, first.input.track, "a second run on the lane");
    let job = lab.try_start(placed, script, "").await.expect("the part it lacks");
    lab.bench.served.session().jobs().cancel(&lab.cx, job).await.expect("it runs");
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Cancelled);
    a_round().await;
    assert_eq!(lab.language.runs(), 1, "Stop holds");
    let all = lab.all().await;
    let part = all.iter().find(|part| part.input == placed).expect("the part is listed");
    assert_eq!((all.len(), part.job, part.revision), (2, Some(job), ScriptRevision(0)), "stopped, nothing made");

    let again = lab.try_start(placed, script, "").await.expect("begun");
    assert_eq!(lab.bench.ended(again).await, JobStateOwned::Done, "the person starts it");
}

/// Finds the bursts of a sound to the end: every script lane is brought up to its runs then.
async fn another_job_ends(lab: &Lab) {
    let sound = crate::bursts::clicks(&lab.bench).await;
    let settings = sw_analyses_api::BurstsSettings::DEFAULT.into();
    let bursts = lab.bench.served.session().analyses().start(&lab.cx, sound, None, settings).await.expect("begun");
    assert_eq!(lab.bench.ended(bursts).await, JobStateOwned::Done);
    a_round().await;
}

#[tokio::test(start_paused = true)]
async fn a_part_that_gave_nothing_keeps_no_later_recording_waiting() {
    for stopped in [false, true] {
        let lab = Lab::on(Bench::new());
        let script = lab.script("mean").await;
        lab.made(lab.series(), script).await;
        // the second recording on the lane gives nothing: no sample in it, or the person stops it
        let second = if stopped {
            lab.series_at((2, Tick(1_000_000_000)))
        } else {
            let (capture, writer, input) = converter_at(&lab.bench, 1, (2, Tick(1_000_000_000)));
            drop(writer);
            capture.close().expect("closed");
            input
        };
        let job = lab.try_start(second, script, "").await.expect("the part it lacks");
        if stopped {
            lab.bench.served.session().jobs().cancel(&lab.cx, job).await.expect("it runs");
        }
        lab.bench.ended(job).await;
        let before = lab.language.runs();

        let third = lab.series_at((3, Tick(2_000_000_000)));
        another_job_ends(&lab).await;
        let all = lab.all().await;
        let part = |input| all.iter().find(|part| part.input == input).expect("listed");
        assert_eq!(part(third).revision, ScriptRevision(1), "stopped {stopped}: the third is computed");
        assert_eq!(part(second).job, Some(job), "stopped {stopped}: the second is left alone");
        assert_eq!(lab.language.runs(), before + 1, "stopped {stopped}: one run");
    }
}

#[tokio::test(start_paused = true)]
async fn a_script_that_makes_no_track_is_told_how_to_make_one() {
    let lab = Lab::on(Bench::new());
    let job = lab.try_start(lab.series(), lab.script("nothing").await, "").await.expect("begun");
    lab.bench.ended(job).await;
    assert!(why(&lab.job(Some(job)).await).contains("track(name"), "it names the call");
}

#[tokio::test(start_paused = true)]
async fn more_offers_than_an_answer_holds_are_cut() {
    let lab = Lab::on(Bench::new());
    for nth in 0..SCRIPTS_MAX {
        let new = NewScriptOwned {
            name: short(&format!("script {nth}")),
            used_as: ScriptUse::Analysis,
            text: short("mean"),
        };
        lab.bench.served.scripts().create(&lab.cx, new).await.expect("it is made");
    }
    // nine series of 16 channels each, to draw the first against
    let captures = lab.bench.commands.captures();
    let clock = captures.file_clock(1);
    let mut capture = captures.begin_file(1, clock, None).expect("a run");
    captures.place_file(clock, Tick(0)).expect("placed");
    let mut tracks = Vec::new();
    for nth in ["0", "1", "2", "3", "4", "5", "6", "7", "8"] {
        let shape = SeriesTrack {
            label: "adc",
            dimensions: &[("nth", nth)],
            channels: NonZeroU16::new(16).expect("not 0"),
            element: Element::I16,
            rate: NonZeroU32::new(1_000).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (track, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        writer.push_samples(&[0_i16; 160]).expect("written");
        tracks.push(track);
    }
    captures.show_open(capture.id(), &tracks, (clock, Tick(0))).expect("shown");
    capture.close().expect("closed");
    let offers = lab.bench.served.session().analyses().offers(&lab.cx, tracks[0]).await.expect("answered");
    assert_eq!(offers.len(), OFFERS_MAX, "the first of them");
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_dropped_with_all_its_tracks() {
    let lab = Lab::on(Bench::new());
    let made = lab.made(lab.series(), lab.script("mean").await).await;
    let session = lab.bench.served.session();
    session
        .analyses()
        .drop(&lab.cx, made.input, AnalysisKind::Script, made.lane)
        .await
        .expect("dropped");
    assert!(lab.all().await.is_empty(), "none is listed");
    assert!(!lab.shows(made.output) && !lab.shows(made.more[0]), "no track of it shows");
    let again = session.analyses().drop(&lab.cx, made.input, AnalysisKind::Script, made.lane).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::NotFound))), "it is gone: {again:?}");
}

#[tokio::test(start_paused = true)]
async fn any_track_of_a_result_gives_its_lane_another_span() {
    let lab = Lab::on(Bench::new());
    let made = lab.made(lab.series(), lab.script("mean").await).await;
    let session = lab.bench.served.session();
    let inside = TimeRange::new(ms(20), ms(60)).expect("a range");
    // by its second track first, then back to the whole track by its first
    for (track, span) in [(made.more[0], Some(inside)), (made.output, None)] {
        let job = session.analyses().set_span(&lab.cx, track.track, span).await.expect("begun");
        assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done);
        let now = lab.one().await;
        assert_eq!(now.span, span, "the lane covers it");
        assert_eq!((now.output.track, now.more[0].track), (made.output.track, made.more[0].track), "on the same lanes");
        assert!(lab.shows(now.output) && lab.shows(now.more[0]), "both show");
    }
}

/// Saves to `file` a project with a script's result, made on another PC under `settings`.
async fn from_elsewhere(file: &Path, save: SaveData) -> ScriptedInfoOwned {
    let theirs = Lab::on(Bench::on_files_at([9; 16], WALL_ZERO));
    let mut settings = AnalysisSettings::default();
    settings.script.save = save;
    theirs.bench.commands.use_analysis_settings(settings);
    let input = crate::bursts::clicks(&theirs.bench).await;
    let made = theirs.made(input, theirs.script("mean").await).await;
    theirs.bench.served.session().project().save_as(&theirs.cx, at(file)).await.expect("saved");
    made
}

/// The person's first Run of `script`: refused, as it is no program, but it ends the wait.
async fn first_run(lab: &Lab, script: ScriptId, cx: &CallContext) {
    let spec = ScriptRunSpec {
        script,
        revision: ScriptRevision(1),
        on: ScriptRunOn::Session,
        seen: None,
    };
    lab.bench.served.scripts().run(cx, spec).await.expect_err("an analysis is no program");
    a_round().await;
}

#[tokio::test(start_paused = true)]
async fn a_script_of_another_person_never_runs_before_the_persons_first_run() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("theirs.wwt");
    let theirs = from_elsewhere(&file, SaveData::Never).await;
    let script = theirs.settings.script;

    let lab = Lab::on(Bench::on_files());
    lab.bench.served.session().open(&lab.cx, at(&file)).await.expect("opened");
    a_round().await;
    let waits = lab.one().await;
    assert!(why(&lab.job(waits.job).await).starts_with("waits for a first Run"), "its lane says so");
    assert_eq!(waits.revision, ScriptRevision(0), "it shows no result");

    // neither a click, nor computing it again, nor an agent's Run starts it
    let clicked = lab.try_start(waits.input, script, "").await.expect("answered with a job");
    assert!(why(&lab.job(Some(clicked)).await).starts_with("waits for a first Run"), "a click says it too");
    first_run(&lab, script, &Bench::agent()).await;
    let ran = (lab.language.runs(), lab.language.asked.load(Ordering::Acquire));
    assert_eq!(ran, (0, 0), "neither its `analyse` nor its `settings` ran");

    first_run(&lab, script, &lab.cx).await;
    assert_eq!(lab.language.runs(), 1, "the first Run starts it without another click");
    let made = lab.one().await;
    assert_eq!(
        (made.revision, made.lane, made.written),
        (ScriptRevision(1), theirs.lane, theirs.written),
        "the same result"
    );
    assert_eq!(lab.job(made.job).await.state, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_saved_result_opens_with_its_data_and_without_a_run() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("theirs.wwt");
    let theirs = from_elsewhere(&file, SaveData::Always).await;

    let lab = Lab::on(Bench::on_files());
    lab.bench.served.session().open(&lab.cx, at(&file)).await.expect("opened");
    a_round().await;
    let found = lab.one().await;
    assert_eq!(
        found,
        ScriptedInfoOwned { job: None, ..theirs },
        "found with its tracks and what they were made with"
    );
    assert!(lab.shows(found.output) && lab.shows(found.more[0]), "both show");
    assert_eq!(lab.language.runs(), 0, "nothing ran");
}

#[tokio::test]
async fn a_start_leaves_the_thread_that_serves_calls() {
    let lab = Lab::on(Bench::on_files_on(Arc::new(crate::scripts::BlockingApart)));
    let own = std::thread::current().id();
    let asked_on = || lab.language.asked_on.lock().expect("no test panicked").take().expect("its settings were read");
    let (input, script) = (lab.series(), lab.script("mean").await);
    let job = lab.try_start(input, script, "").await.expect("begun");
    assert_ne!(asked_on(), own, "other calls are served while the script says its settings");

    // until its first result the lane shows an empty track, which no analysis made and which goes with that result
    assert_eq!(lab.bench.ended(job).await, JobStateOwned::Done, "the first result is recorded");
    let output = lab.one().await.output.track;
    let inside = TimeRange::new(ms(20), ms(60)).expect("a range");
    lab.bench.served.session().analyses().set_span(&lab.cx, output, Some(inside)).await.expect("begun");
    assert_ne!(asked_on(), own, "nor does another span hold them up");
}

#[tokio::test(start_paused = true)]
async fn an_edit_does_not_wait_for_the_settings_of_the_new_text() {
    let lab = Lab::on(Bench::new());
    let (input, script) = (lab.series(), lab.script("mean").await);
    let first = lab.made(input, script).await;
    let asked = || lab.language.asked.load(Ordering::Acquire);
    let before = asked();
    lab.edit(script, "unset").await;
    assert_eq!(asked(), before, "the edit is answered first");
    a_round().await;
    assert_eq!(asked(), before + 1, "then its job asks");
    let stale = lab.one().await;
    let why = why(&lab.job(stale.job).await).to_owned();
    assert_eq!(why, "the script's own settings: line 3: no such level", "the lane says where");
    assert_eq!((stale.output, lab.language.runs()), (first.output, 1), "the result before stays");
}

#[tokio::test(start_paused = true)]
async fn an_app_without_scripts_says_so_and_not_that_the_script_is_gone() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let file = kept.path().join("theirs.wwt");
    let theirs = from_elsewhere(&file, SaveData::Always).await;
    // no language is given: as in a browser page
    let bench = Bench::on_files();
    let (session, cx) = (bench.served.session(), Bench::person());
    session.open(&cx, at(&file)).await.expect("opened");
    a_round().await;
    let settings = AnalysisSettingsOwned::Script(theirs.settings.clone());
    let refused = session.analyses().start(&cx, theirs.input, None, settings).await.expect_err("nothing runs it");
    assert!(format!("{refused:?}").contains("this app runs no scripts"), "it says why: {refused:?}");
}

#[tokio::test(start_paused = true)]
async fn what_an_analysis_script_writes_counts_and_a_recording_stays() {
    let bounds = sw_commands::Limits {
        memory_full: sw_settings::MemoryFull::DropOldest,
        ..crate::memory::limits(8 * crate::memory::MIB)
    };
    let mut lab = Lab::on(Bench::in_memory_within(bounds));
    let (input, script) = (lab.series(), lab.script("many").await);
    lab.cx = Bench::agent();
    let mut told = None;
    for level in 0..30 {
        let job = match lab.try_start(input, script, &format!("{{\"level\":{level}}}")).await {
            Ok(job) => job,
            Err(refused) => {
                told = Some(format!("{refused:?}"));
                break;
            }
        };
        if let JobStateOwned::Failed { error } = lab.bench.ended(job).await {
            told = Some(error.as_str().to_owned());
            break;
        }
    }
    let whole = lab
        .bench
        .served
        .capture()
        .summary(&Bench::person(), input, None)
        .await
        .expect("the recording reads");
    assert_eq!(whole.items.get(), 100, "the recording is whole");
    let told = told.expect("the analyses end at the limit");
    assert!(told.contains("session.memory_max"), "in words: {told}");
    assert_eq!(crate::memory::storage(&lab.bench).await.dropped.get(), 0, "nothing was dropped");
}

#[tokio::test(start_paused = true)]
async fn a_script_follows_a_recording_within_the_limit_and_ends_there() {
    let bounds = sw_commands::Limits {
        memory_full: sw_settings::MemoryFull::DropOldest,
        ..crate::memory::limits(8 * crate::memory::MIB)
    };
    let mut lab = Lab::on(Bench::in_memory_within(bounds));
    lab.cx = Bench::agent();
    let script = lab.script("many").await;
    let (_capture, mut writer, input) = converter(&lab.bench, 1);
    writer.push_samples(&[0_i16; 10]).expect("written");
    let job = lab.try_start(input, script, "").await.expect("begun");
    a_round().await;
    // each result takes the place of the one before, whose memory is let go
    for _ in 0..20 {
        writer.push_samples(&[0_i16; 10]).expect("written");
        tokio::time::advance(Duration::from_millis(1_001)).await;
        a_round().await;
    }
    assert_eq!(lab.job(Some(job)).await.state, JobStateOwned::Running, "it goes on");
    assert!(lab.language.runs() > 20, "each block was read");

    let mut told = None;
    for lane in 1..30 {
        let settings = AnalysisSettingsOwned::Script(ScriptedSettingsOwned { script, settings: short("") });
        let session = lab.bench.served.session();
        let more = session.analyses().start(&lab.cx, input, Some(ResultLane(lane)), settings).await.expect("begun");
        a_round().await;
        if let JobStateOwned::Failed { error } = lab.job(Some(more)).await.state {
            told = Some(error.as_str().to_owned());
            break;
        }
    }
    let told = told.expect("one ends though its input still records");
    assert!(told.contains("session.memory_max"), "in words: {told}");
}
