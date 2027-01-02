//! A series of samples made by command (SCR-1): its pace is exact, it is filled in blocks, and each view and analysis
//! of a series reads it as a recorded one.

use super::{finish, item, make, name, one, refused, track, tracks, volts, when};
use crate::Bench;
use crate::analyses::{analysed, known};
use crate::bursts::ended;
use crate::samples::starts;
use std::time::Duration;
use sw_analyses_api::{Analyses as _, ResultLane, SpectrogramSettings};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId, SeriesChannel, SessionTime, TimeRange, TrackPair, TrackRef, WidgetSourceOwned};
use sw_capture_api::{
    Appended, Capture as _, CaptureError, KindStatsOwned, MADE_NUMBERS_MAX, Measure, NewTrackOwned, SampledOwned, SamplesSpec,
    TrackFilterOwned, TrackKind,
};
use sw_jobs::spectrum::SPECTRUM_VIEW;
use sw_jobs::views::{EVENT_HISTOGRAM, EVENT_TABLE};
use sw_jobs::xy::XY_VIEW;
use sw_layouts_api::{LayoutError, Layouts as _};
use sw_session_api::{JobStateOwned, Project as _, Session as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_quantity::parse_quantity;
use ww_si::AnyQuantityOwned;

/// Samples of a tone each channel of the pair holds.
const TONE: usize = 48_000;

/// `text` as a call gives a quantity.
fn quantity_of(text: &str) -> AnyQuantityOwned {
    let parsed = parse_quantity(text, None).expect("a quantity");
    AnyQuantityOwned {
        prefix: parsed.prefix.si().expect("a named prefix"),
        value: parsed.value,
        unit: parsed.unit.to_si_expr().expect("a unit of the SI"),
    }
}

/// Samples of `channels` numbers from `start` on, one each `period`.
pub(super) fn sampled(start: i64, period: &str, channels: u16) -> SampledOwned {
    SampledOwned { start: when(start), period: quantity_of(period), channels }
}

/// A series `called` in `unit`.
pub(super) fn series(called: &str, unit: &str, sampled: SampledOwned) -> NewTrackOwned {
    NewTrackOwned { sampled: Some(sampled), ..track(called, TrackKind::Series, unit) }
}

/// The agent appends `values` to `track`, at `at` or where its samples end.
pub(super) async fn fill(
    bench: &Bench,
    track: TrackRef,
    values: &[f64],
    at: Option<SessionTime>,
) -> Result<Appended, CallError<CaptureError>> {
    let values = MaxLen::new(values.to_vec()).expect("a call's worth");
    bench.served.capture().append_samples(&Bench::agent(), track, values, at).await
}

/// The numbers and times of `track`, channel `channel`.
pub(crate) async fn read(bench: &Bench, track: TrackRef, channel: u16) -> Vec<(i64, f64)> {
    read_in(bench, track, channel).await.0
}

/// [read], with the unit the numbers are in.
pub(crate) async fn read_in(bench: &Bench, track: TrackRef, channel: u16) -> (Vec<(i64, f64)>, String) {
    let range = TimeRange::new(when(0), when(1_000_000_000_000)).expect("a range");
    let spec = SamplesSpec { track, range, channel, after: None };
    let ((), mut blocks) = bench.served.capture().samples(&Bench::agent(), spec).await.expect("it reads").expect("numbers");
    let (mut all, mut unit) = (Vec::new(), String::new());
    while let Some(block) = futures_lite::StreamExt::next(&mut blocks).await {
        let block = block.expect("a block");
        block.unit.as_str().clone_into(&mut unit);
        all.extend(starts(&block).into_iter().zip(block.values.iter().copied()));
    }
    (all, unit)
}

/// Series of one run from session time 0 on, each with its name, its unit, its period and its channels, none filled yet.
pub(crate) async fn empty(bench: &Bench, asked: &[(&str, &str, &str, u16)]) -> Vec<TrackRef> {
    let of = |(called, unit, period, channels): &(&str, &str, &str, u16)| series(called, unit, sampled(0, period, *channels));
    make(bench, tracks(None, asked.iter().map(of).collect())).await
}

/// Appends `values` to `track`, where its samples end or at session time `at` in ns.
pub(crate) async fn more(bench: &Bench, track: TrackRef, values: &[f64], at: Option<i64>) {
    fill(bench, track, values, at.map(when)).await.expect("they go on");
}

/// Two tones on one run, `x` and `y`, a second at 48 kHz, filled in blocks as a script does.
pub(crate) async fn tones(bench: &Bench) -> [TrackRef; 2] {
    let pace = || sampled(0, "48 kHz", 1);
    let made = make(bench, tracks(None, vec![series("x", "V", pace()), series("y", "V", pace())])).await;
    let tone = |shift: f64| {
        let at = move |n: usize| (n as f64 / 48.0).mul_add(std::f64::consts::TAU, shift).sin();
        (0..TONE).map(at).collect::<Vec<f64>>()
    };
    for (track, shift) in made.iter().zip([0.0, 1.0]) {
        for block in tone(shift).chunks(MADE_NUMBERS_MAX) {
            fill(bench, *track, block, None).await.expect("they go on");
        }
    }
    [made[0], made[1]]
}

/// Three samples of a rail in V, one each 1 ms.
pub(crate) async fn three(bench: &Bench) -> TrackRef {
    let made = make(bench, tracks(None, vec![series("rail", "V", sampled(0, "1 ms", 1))])).await[0];
    fill(bench, made, &[1.0, 3.25, 2.0], None).await.expect("three");
    made
}

fn channel(track: TrackRef, channel: u16) -> SeriesChannel {
    SeriesChannel { run: track.run, track: track.track, channel }
}

/// Opens a view of `kind` on `source`.
async fn open(bench: &Bench, kind: &str, source: WidgetSourceOwned) -> Result<(), CallError<LayoutError>> {
    let kind = MaxLen::new(kind.to_owned()).expect("short");
    bench
        .served
        .layouts()
        .open_widget(&Bench::agent(), kind, Some(source), None, None, None)
        .await
        .map(drop)
}

/// The views the window knows, told to the commands.
fn with_views(bench: &Bench) {
    bench
        .commands
        .set_widget_kinds([XY_VIEW, SPECTRUM_VIEW, EVENT_TABLE, EVENT_HISTOGRAM].map(str::to_owned));
}

#[tokio::test(start_paused = true)]
async fn samples_lie_at_an_exact_pace_and_go_on_after_a_gap() {
    let bench = Bench::new();
    let made = make(&bench, tracks(None, vec![series("rail", "mV", sampled(100, "3 MHz", 1))])).await[0];
    assert_eq!(fill(&bench, made, &[], None).await.expect("nothing to add").items.get(), 0);
    fill(&bench, made, &[1.0, 2.0], None).await.expect("the first");
    let held = fill(&bench, made, &[3.0, 4.0], None).await.expect("they go on");
    assert_eq!(held.items.get(), 4);
    let early = fill(&bench, made, &[5.0], Some(when(1_300))).await;
    assert_eq!(refused(early), Some(CaptureError::OutOfOrder), "before the last sample ended");
    fill(&bench, made, &[5.0, 6.0], Some(when(9_000))).await.expect("after a gap");
    // a third of a microsecond apart, in the unit without its prefix
    let expected = [
        (100, 0.001),
        (433, 0.002),
        (766, 0.003),
        (1_100, 0.004),
        (9_000, 0.005),
        (9_333, 0.006),
    ];
    assert_eq!(read(&bench, made, 0).await, expected);
}

#[tokio::test(start_paused = true)]
async fn each_sample_holds_all_channels() {
    let bench = Bench::new();
    let made = make(&bench, tracks(None, vec![series("pair", "", sampled(0, "1 ms", 2))])).await[0];
    fill(&bench, made, &[1.0, -1.0, 2.0, -2.0], None).await.expect("two samples");
    let half = fill(&bench, made, &[1.0, 2.0, 3.0], None).await;
    assert!(matches!(&half, Err(CallError::Common(why)) if why.to_string().contains("2 numbers")), "{half:?}");
    let endless = fill(&bench, made, &[1.0, f64::NAN], None).await;
    assert!(
        matches!(&endless, Err(CallError::Common(why)) if why.to_string().contains("no finite number")),
        "{endless:?}"
    );
    assert_eq!(read(&bench, made, 1).await, [(0, -1.0), (1_000_000, -2.0)], "nothing of the calls refused");
}

#[tokio::test(start_paused = true)]
async fn a_period_in_minutes_is_minutes() {
    let bench = Bench::new();
    let made = make(&bench, tracks(None, vec![series("slow", "V", sampled(0, "2 min", 1))])).await[0];
    fill(&bench, made, &[1.0, 2.0], None).await.expect("two");
    assert_eq!(read(&bench, made, 0).await, [(0, 1.0), (120_000_000_000, 2.0)]);
}

#[tokio::test(start_paused = true)]
async fn a_series_without_a_pace_and_a_pace_that_is_none_are_refused_in_words() {
    let bench = Bench::new();
    let ask = async |asked| bench.served.capture().create_tracks(&Bench::agent(), tracks(None, vec![asked])).await;
    let unpaced = ask(track("a", TrackKind::Series, "V")).await;
    assert_eq!(refused(unpaced), Some(CaptureError::NotPaced));
    for period in ["1 V", "0 s", "10 ps", "2 GHz", "25 h"] {
        let reply = ask(series("a", "V", sampled(0, period, 1))).await;
        assert_eq!(refused(reply), Some(CaptureError::BadPeriod), "{period}");
    }
    let bad = [
        (
            NewTrackOwned {
                kind: TrackKind::Points,
                ..series("a", "V", sampled(0, "1 ms", 1))
            },
            "only a Series",
        ),
        (series("a", "V", sampled(0, "1 ms", 0)), "1 to 16 channels"),
        (series("a", "V", sampled(0, "1 ms", 17)), "1 to 16 channels"),
    ];
    for (asked, word) in bad {
        let reply = ask(asked).await;
        assert!(matches!(&reply, Err(CallError::Common(why)) if why.to_string().contains(word)), "{word}: {reply:?}");
    }
    let words = CaptureError::NotPaced.to_string();
    assert!(words.contains("`sampled`") && words.contains("Points"), "what to give instead: {words}");
    let points = one(&bench, TrackKind::Points).await;
    let reply = fill(&bench, points, &[1.0], None).await;
    assert!(
        matches!(&reply, Err(CallError::Common(why)) if why.to_string().contains("append fills it")),
        "{reply:?}"
    );
    let made = make(&bench, tracks(None, vec![series("a", "V", sampled(0, "1 ms", 1))])).await[0];
    let reply = super::append(&bench, made, vec![item(1, volts(1.0))]).await;
    assert!(
        matches!(&reply, Err(CallError::Common(why)) if why.to_string().contains("append_samples")),
        "{reply:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn the_views_and_analyses_of_a_series_read_made_samples_also_once_the_run_ended() {
    let bench = Bench::new();
    with_views(&bench);
    let [x, y] = tones(&bench).await;
    let session = bench.served.session();
    let start = async |input| {
        let settings = SpectrogramSettings::DEFAULT.into();
        session
            .analyses()
            .start(&Bench::agent(), input, Some(ResultLane(0)), settings)
            .await
            .expect("a series")
    };
    let while_open = start(x).await;
    finish(&bench, x).await.expect("its maker finishes it");
    let once_ended = start(y).await;
    for job in [while_open, once_ended] {
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    }
    let made = analysed(&session, &Bench::person()).await.spectrograms;
    assert_eq!(made.len(), 2, "a spectrogram of each: {made:?}");
    assert!(made.iter().all(|spectrogram| spectrogram.steps.get() > 0), "with time steps: {made:?}");

    let pair = TrackPair { x: channel(x, 0), y: channel(y, 0) };
    open(&bench, XY_VIEW, WidgetSourceOwned::Pair(pair)).await.expect("two series");
    open(&bench, SPECTRUM_VIEW, WidgetSourceOwned::Track(x)).await.expect("a series");
    let captures = bench.commands.captures();
    let offers = sw_jobs::offers::of(&captures, x.track, (&known(&bench, &Bench::person()).await, None));
    let xy: Vec<_> = offers.iter().filter(|offer| offer.id.starts_with(sw_jobs::xy::PREFIX)).collect();
    assert!(!xy.is_empty() && xy.iter().all(|offer| offer.off.is_none()), "XY with the other: {xy:?}");
}

#[tokio::test(start_paused = true)]
async fn a_view_that_cannot_show_a_track_is_refused_saying_what_it_lacks() {
    let bench = Bench::new();
    with_views(&bench);
    let points = one(&bench, TrackKind::Points).await;
    let samples = make(&bench, tracks(None, vec![series("tone", "V", sampled(0, "1 ms", 1))])).await[0];
    let gone = TrackRef { run: RunId { record: [5; 16], nonce: 9 }, track: points.track };
    let pair = |x, y| WidgetSourceOwned::Pair(TrackPair { x, y });
    let refused = [
        (XY_VIEW, pair(channel(samples, 0), channel(points, 0)), LayoutError::NoSamples { track: points }),
        (
            XY_VIEW,
            pair(channel(samples, 0), channel(samples, 1)),
            LayoutError::NoChannel { track: samples, channels: 1 },
        ),
        (SPECTRUM_VIEW, WidgetSourceOwned::Track(points), LayoutError::NoSamples { track: points }),
        (EVENT_TABLE, WidgetSourceOwned::Track(samples), LayoutError::NoEvents { track: samples }),
        (EVENT_HISTOGRAM, WidgetSourceOwned::Track(samples), LayoutError::NoEvents { track: samples }),
    ];
    for (kind, source, expected) in refused {
        let reply = open(&bench, kind, source).await;
        assert!(matches!(&reply, Err(CallError::Api(why)) if *why == expected), "{kind}: {reply:?}");
    }
    let words = LayoutError::NoSamples { track: points }.to_string();
    assert!(words.contains("capture.append_samples"), "how a script makes a series: {words}");
    let unknown = open(&bench, SPECTRUM_VIEW, WidgetSourceOwned::Track(gone)).await;
    let lookup = LayoutError::Lookup { lookup: LookupError::UnknownTrack };
    assert!(matches!(&unknown, Err(CallError::Api(why)) if *why == lookup), "{unknown:?}");
    assert!(bench.served.layouts().widgets(&Bench::agent()).await.expect("read").is_empty(), "nothing opened");
    open(&bench, EVENT_TABLE, WidgetSourceOwned::Track(points)).await.expect("events");
}

#[tokio::test(start_paused = true)]
async fn made_samples_are_listed_measured_and_counted_into_the_run() {
    let bench = Bench::new();
    let made = make(&bench, tracks(None, vec![series("rail", "V", sampled(2_000_000, "1 ms", 1))])).await[0];
    fill(&bench, made, &[1.0, 3.0, 2.0], None).await.expect("three");
    tokio::time::advance(Duration::from_secs(60)).await;
    let extent = bench.commands.runs_extent().expect("a run");
    assert_eq!(
        (extent.end.map(|end| end.raw()), extent.open),
        (Some(5_000_000), false),
        "the last sample holds for a period"
    );
    let summary = bench.served.capture().summary(&Bench::agent(), made, None).await.expect("it reads");
    assert_eq!((summary.items.get(), summary.info.kind), (3, TrackKind::Series));
    assert!(matches!(summary.stats, Some(KindStatsOwned::Series { .. })), "{:?}", summary.stats);
    let range = TimeRange::new(when(2_000_000), when(5_000_000)).expect("a range");
    let mean = bench.served.capture().measure(&Bench::agent(), made, range, Measure::Mean).await.expect("numbers");
    assert_eq!(mean.samples.get(), 3);
    let named = TrackFilterOwned { tape: None, source: None, name: Some(name("rail")) };
    let page = bench.served.capture().tracks(&Bench::person(), named, None, 5).await.expect("listed");
    assert_eq!(page.tracks.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_views_of_a_project_leave_the_layout_as_it_closes() {
    let bench = Bench::new();
    with_views(&bench);
    let [x, y] = tones(&bench).await;
    open(&bench, SPECTRUM_VIEW, WidgetSourceOwned::Track(x)).await.expect("samples");
    let pair = TrackPair { x: channel(x, 0), y: channel(y, 0) };
    open(&bench, XY_VIEW, WidgetSourceOwned::Pair(pair)).await.expect("samples");
    let person = Bench::person();
    bench.served.session().project().discard_and_close(&person).await.expect("it closes");
    let left = bench.served.layouts().widgets(&person).await.expect("read");
    assert!(left.is_empty(), "the app closed their tiles: {left:?}");
}
