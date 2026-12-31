//! The reads of `capture` over a project saved, closed and opened again (TL-7): each kind of track answers as it did
//! before the save, at the same place on its run.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::clicks;
use crate::project::at;
use crate::reads::{everything, listed, page, query, unfiltered};
use crate::record::{of_pw0, record, recorded};
use crate::sound::{clip, path};
use crate::spectrogram::{SMALL, sound};
use std::path::Path;
use std::time::Duration;
use sw_analyses_api::{Analyses as _, BurstsSettings, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, TimeRange, TrackRef};
use sw_capture_api::{
    Capture as _, Detail, ItemPlace, ItemQueryOwned, KindStatsOwned, Measure, TrackFilterOwned, TrackInfoOwned, TrackKind,
};
use sw_fake_device::{PortState, vbus_cycle_args, vbus_cycle_path};
use sw_session_api::{JobStateOwned, Project as _, Session as _, Tapes as _};
use ww_api::prelude::MaxLen;
use ww_si::{Fixed, Millis, Nanos};

const ALL: (i64, i64) = (i64::MIN / 2, i64::MAX / 2);

fn all() -> TimeRange {
    TimeRange::new(SessionTime::new(Nanos::new(ALL.0)), SessionTime::new(Nanos::new(ALL.1))).expect("a range")
}

/// What the reads tell of one track, its times from its first item on: a session opened later has another time 0.
#[derive(Debug, PartialEq)]
pub(crate) struct Told {
    track: TrackRef,
    name: String,
    kind: TrackKind,
    source: Option<String>,
    items: u64,
    /// Start, end, line and fields of its first items.
    first: Vec<(i64, Option<i64>, String, Vec<(String, String)>)>,
    /// The payload of the first item, and the line of the value in force at the last one's start.
    payload: Vec<u8>,
    at_last: Option<String>,
    stats: Option<KindStatsOwned>,
    measured: Vec<Option<String>>,
}

async fn told(bench: &Bench, info: &TrackInfoOwned) -> Told {
    let capture = bench.served.capture();
    let cx = Bench::agent();
    let summary = capture.summary(&cx, info.track, None).await.expect("a summary");
    assert_eq!(&summary.info, info, "the list and the summary tell the same");
    let asked = ItemQueryOwned { detail: Detail::Fields, limit: 20, ..query(info.track, all()) };
    let found = page(bench, asked).await;
    let zero = summary.first.map_or(0, SessionTime::raw);
    let first = found.items.iter().map(|item| {
        let fields = item.fields.iter().flat_map(|fields| fields.iter());
        let fields = fields.map(|field| (field.name.to_string(), field.value.to_string())).collect();
        (item.at.raw() - zero, item.end.map(|end| end.raw() - zero), item.line.to_string(), fields)
    });
    let first: Vec<_> = first.collect();
    let payload = match found.items.first() {
        Some(item) => capture.item(&cx, item.item).await.expect("the first item").payload.to_vec(),
        None => Vec::new(),
    };
    let at_last = match summary.last {
        Some(last) => capture.value_at(&cx, info.track, last).await.expect("a value").map(|item| item.line.to_string()),
        None => None,
    };
    let mut measured = Vec::new();
    for measure in [Measure::Count, Measure::Min, Measure::Max, Measure::Duration] {
        let answer = capture.measure(&cx, info.track, all(), measure).await.ok();
        measured.push(answer.map(|answer| format!("{:?} of {}", answer.value, answer.samples.get())));
    }
    Told {
        track: info.track,
        name: info.name.to_string(),
        kind: info.kind,
        source: info.source.as_ref().map(|source| source.path.to_string()),
        items: summary.items.get(),
        first,
        payload,
        at_last,
        stats: summary.stats,
        measured,
    }
}

async fn all_told(bench: &Bench) -> Vec<Told> {
    let mut all = Vec::new();
    for info in listed(bench, everything()).await {
        all.push(told(bench, &info).await);
    }
    all
}

/// Saves the project of `bench` to `file`, checks that each track answers as before the save, first in the same
/// session and then in one that opens the file; that session, and what its tracks tell.
pub(crate) async fn reopened(bench: Bench, file: &Path) -> (Bench, Vec<Told>) {
    let cx = Bench::person();
    let before = all_told(&bench).await;
    bench.served.session().project().save_as(&cx, at(file)).await.expect("saved");
    assert_eq!(all_told(&bench).await, before, "a save changes no answer");
    drop(bench);
    let bench = Bench::on_files_at([8; 16], crate::WALL_ZERO);
    bench.served.session().open(&cx, at(file)).await.expect("opened");
    bench.agent_to_front().await;
    let after = all_told(&bench).await;
    assert_eq!(after, before, "the opened project answers as before the save");
    let open = listed(&bench, everything()).await.iter().any(|info| info.open);
    assert!(!open, "the runs of an opened project are closed");
    (bench, after)
}

fn kinds(told: &[Told]) -> Vec<(&str, TrackKind, u64)> {
    told.iter().map(|told| (told.name.as_str(), told.kind, told.items)).collect()
}

#[tokio::test(start_paused = true)]
async fn the_streams_of_a_device_and_the_acts_read_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let cx = Bench::person();
    let tape = record(&bench, of_pw0(&["plug.current", "plug.port", "console[0].received"])).await.expect("a tape");
    recorded(&bench, tape, 0).await;
    let feeds: [&dyn Fn(); 4] = [
        &|| bench.device.plug().measure(Fixed::new(100)),
        &|| bench.device.plug().bring(PortState::Attached { contract: Fixed::new(9_000) }),
        &|| bench.device.consoles()[0].receive("boot"),
        &|| bench.device.plug().measure(Fixed::new(300)),
    ];
    for (nth, feed) in feeds.iter().enumerate() {
        tokio::time::advance(Duration::from_millis(1)).await;
        feed();
        recorded(&bench, tape, nth + 1).await;
    }
    let plug = bench.served.devices(&cx, bench.index).await.expect("pw0 is mounted");
    let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
    plug.call(&cx, &vbus_cycle_path(), args).await.expect("a person is not held");
    let open = listed(&bench, everything()).await;
    assert!(open.iter().all(|info| info.open && info.tape == Some(tape.tape)), "{open:?}");
    bench.served.capture().stop(&cx, None).await.expect("it records");

    let (bench, after) = reopened(bench, &kept.path().join("streams.wwt")).await;
    let [current, port, text, who] = after.as_slice() else {
        panic!("{:?}", kinds(&after))
    };
    assert_eq!(
        (current.name.as_str(), current.kind, current.first[1].2.as_str()),
        ("plug.current", TrackKind::Series, "300 mA")
    );
    assert_eq!((port.name.as_str(), port.kind), ("plug.port", TrackKind::State));
    assert_eq!(port.at_last.as_deref(), Some("Attached contract=9 V"));
    assert_eq!((text.kind, text.first[0].2.as_str()), (TrackKind::Points, "Received number=0 text=boot"));
    assert_eq!((who.name.as_str(), who.kind, who.source.as_deref()), ("Who", TrackKind::Spans, None));
    assert_eq!(who.first[0].2, "devices.pw0.plug.vbus_cycle");

    // a filter and a page work over the opened project too
    let infos = listed(&bench, everything()).await;
    let named = MaxLen::new("PLUG".to_owned()).expect("short");
    assert_eq!(listed(&bench, TrackFilterOwned { name: Some(named), ..everything() }).await, infos[..2]);
    let first = bench.served.capture().tracks(&Bench::agent(), everything(), None, 3).await.expect("a page");
    assert_eq!((&first.tracks[..], first.next), (&infos[..3], Some(infos[2].track)));
    let rest = bench.served.capture().tracks(&Bench::agent(), everything(), first.next, 3).await.expect("the next");
    assert_eq!((&rest.tracks[..], rest.next), (&infos[3..], None));
}

#[tokio::test(start_paused = true)]
async fn a_bus_reads_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    crate::i2c::two_calls(&bench).await;
    let (_, after) = reopened(bench, &kept.path().join("bus.wwt")).await;
    let bus = after.iter().find(|told| told.source.as_deref() == Some("i2c[0]")).expect("the bus's track");
    assert_eq!((bus.name.as_str(), bus.kind), ("I2C", TrackKind::Spans));
    let lines: Vec<&str> = bus.first.iter().map(|item| item.2.as_str()).collect();
    assert_eq!(lines, ["0x68 W 01 R 71", "0x50 R ×2: NACK on the address"]);
}

/// Where run `run` starts as `session.tapes.list` tells it.
async fn start_of(bench: &Bench, run: RunId) -> SessionTime {
    let tapes = bench.served.session().tapes().list(&Bench::person()).await.expect("the tapes");
    let found = tapes.iter().flat_map(|tape| tape.runs.iter()).find(|listed| listed.run == run);
    found.expect("the run is listed").start
}

/// A sound has a clock of its own, which a move sets: its samples are told where its run is listed.
#[tokio::test(start_paused = true)]
async fn a_moved_sound_reads_at_its_place_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let opened = bench
        .served
        .session()
        .tapes()
        .open_sound(&cx, path(file.to_str().expect("text")), None, false)
        .await;
    let run = bench.read(opened.expect("opened")).await.run;
    let runs = MaxLen::new(vec![run]).expect("one run");
    let place = SessionTime::new(Nanos::new(50_000_000_000));
    bench.served.session().tapes().move_runs(&cx, runs, place).await.expect("moved");
    let [info] = listed(&bench, everything()).await.try_into().expect("one track");
    let summary = bench.served.capture().summary(&cx, info.track, None).await.expect("a summary");
    assert_eq!((summary.items.get(), summary.first), (1920, Some(place)), "at its new place");

    let (bench, after) = reopened(bench, &kept.path().join("sound.wwt")).await;
    assert_eq!(kinds(&after), [("Sound", TrackKind::Series, 1920)]);
    let [info] = listed(&bench, everything()).await.try_into().expect("one track");
    assert!(info.on_timeline && info.tape.is_some(), "{info:?}");
    let summary = bench.served.capture().summary(&cx, info.track, None).await.expect("a summary");
    assert_eq!(summary.first, Some(start_of(&bench, run).await), "where its run is listed");
}

#[tokio::test(start_paused = true)]
async fn a_spectrogram_reads_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    // the data of a spectrogram is saved only when its kind's setting says so
    bench
        .commands
        .use_analysis_settings(crate::derived::spectrogram_saved(sw_settings::SaveData::Always));
    let session = bench.served.session();
    let input = sound(&bench).await;
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(0)), SMALL.into())
        .await
        .expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = analysed(&session, &Bench::person()).await.spectrograms.first().copied().expect("one").output;
    drop(session);
    let (_, after) = reopened(bench, &kept.path().join("spectrogram.wwt")).await;
    let grid = after.iter().find(|told| told.track == made).expect("the spectrogram is listed");
    assert!(grid.kind == TrackKind::Grid && grid.items > 0, "{grid:?}");
    let fields: Vec<&str> = grid.first[0].3.iter().map(|field| field.0.as_str()).collect();
    assert_eq!(fields, ["cells", "least", "most", "most_at", "mean"], "a time step sums up its cells");
}

#[tokio::test(start_paused = true)]
async fn bursts_read_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let session = bench.served.session();
    let input = clicks(&bench).await;
    let settings = BurstsSettings::DEFAULT.into();
    let job = session
        .analyses()
        .start(&Bench::person(), input, Some(ResultLane(0)), settings)
        .await
        .expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let made = analysed(&session, &Bench::person()).await.bursts.first().copied().expect("one").output;
    drop(session);
    let (_, after) = reopened(bench, &kept.path().join("bursts.wwt")).await;
    let bursts = after.iter().find(|told| told.track == made).expect("the bursts are listed");
    assert_eq!((bursts.kind, bursts.items), (TrackKind::Spans, 3), "{bursts:?}");
}

/// A page of a series goes on after its cursor, and a closed track followed tells its state once.
#[tokio::test(start_paused = true)]
async fn a_closed_series_pages_and_is_followed_to_its_end() {
    use futures_lite::StreamExt as _;
    let bench = Bench::on_files();
    let track = sound(&bench).await;
    let first = page(&bench, ItemQueryOwned { limit: 7, ..query(track, all()) }).await;
    let rest = page(&bench, ItemQueryOwned { limit: 7, after: first.next, ..query(track, all()) }).await;
    let whole = page(&bench, ItemQueryOwned { limit: 14, filter: unfiltered(), ..query(track, all()) }).await;
    let places = |page: &sw_capture_api::ItemPageOwned| page.items.iter().map(|item| item.item).collect::<Vec<ItemPlace>>();
    assert_eq!([places(&first), places(&rest)].concat(), places(&whole));

    let followed = MaxLen::new(vec![track]).expect("one");
    let live = bench.served.capture().live(&Bench::agent(), followed, Millis::new(10)).await;
    let ((), mut ticks) = live.expect("served").expect("followed");
    let told = ticks.next().await.expect("the state now").expect("a tick");
    assert_eq!(told.items, whole.in_range);
    assert!(ticks.next().await.is_none(), "a closed run grows no more");
}
