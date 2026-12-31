//! An SPI bus watched over the command API, against the fake probe: what its monitor sees is on the timeline (SPI-2).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_capture_api::{ItemViewOwned, TrackInfoOwned};
use sw_fake_logic::{FakeProbe, FakeSpi};
use sw_session_api::{JobId, JobInfoOwned, JobStateOwned, Jobs as _, Session as _, SessionError, Spi as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiItemKindOwned};
use ww_si::{Count, Fixed, Second};
use ww_spi::{BitOrder, SpiFrameOwned, SpiMode, SpiMonitorConfig};

/// A bench with `probe` as `la0`, whose clock tells 1 s, as the session's.
async fn with(probe: FakeProbe) -> (Bench, Arc<FakeProbe>) {
    let (bench, probe) = (Bench::new(), Arc::new(probe));
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    (bench, probe)
}

fn bus(path: &str) -> SourceRefOwned {
    sources("la0", &[path]).into_inner().remove(0)
}

/// Mode 0 in words of `word` bits.
fn words_of(word: u8) -> SpiMonitorConfig {
    SpiMonitorConfig {
        mode: SpiMode::Mode0,
        bit_order: BitOrder::MsbFirst,
        word: Fixed::new(word),
        io_level: None,
    }
}

async fn watch(bench: &Bench, word: u8) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().spi().watch(&Bench::person(), bus("spi[0]"), words_of(word)).await
}

/// The monitor of `spi` sees `mosi` and `miso` from `from` to `to`, in ms of the device's clock.
fn see(spi: &FakeSpi, (from, to): (u32, u32), mosi: &[u8], miso: &[u8]) {
    see_as(spi, (from, to), (mosi, miso), false);
}

fn see_as(spi: &FakeSpi, (from, to): (u32, u32), (mosi, miso): (&[u8], &[u8]), truncated: bool) {
    let side = |bytes: &[u8]| MaxLen::new(bytes.to_vec()).expect("a short frame");
    let frame = SpiFrameOwned {
        end: Second::milli(to),
        truncated,
        mosi: side(mosi),
        miso: side(miso),
    };
    spi.see(Second::milli(from), &frame);
}

/// The job `id` once it is as `wanted` says.
async fn job(bench: &Bench, id: JobId, wanted: impl Fn(&JobInfoOwned) -> bool) -> JobInfoOwned {
    let session = bench.served.session();
    for _ in 0..TURNS_MAX {
        let jobs = session.jobs().list(&Bench::person()).await.expect("the jobs are listed").into_inner();
        if let Some(job) = jobs.into_iter().find(|job| job.id == id).filter(&wanted) {
            return job;
        }
        tokio::time::advance(Duration::from_millis(10)).await;
        tokio::task::yield_now().await;
    }
    let jobs = session.jobs().list(&Bench::person()).await;
    panic!("job {id:?} never came to that: {jobs:?}");
}

/// Waits until the watch `id` recorded `count` transfers.
async fn recorded(bench: &Bench, id: JobId, count: usize) {
    let phase = format!("watching, transfers: {count}");
    job(bench, id, |job| job.phase.as_str() == phase).await;
}

/// Cancels the watch `id` and waits until it ended.
async fn cancel(bench: &Bench, id: JobId) {
    bench.served.session().jobs().cancel(&Bench::person(), id).await.expect("it is cancelled");
    let ended = job(bench, id, |job| job.state != JobStateOwned::Running).await;
    assert_eq!(ended.state, JobStateOwned::Cancelled);
}

/// The lanes of SPI transfers.
async fn lanes(bench: &Bench) -> Vec<TrackInfoOwned> {
    let all = listed(bench, everything()).await;
    all.into_iter().filter(|info| info.name.as_str().starts_with("SPI")).collect()
}

/// The transfers on the one lane there is.
async fn transfers(bench: &Bench) -> Vec<ItemViewOwned> {
    let lanes = lanes(bench).await;
    let [lane] = lanes.as_slice() else { panic!("one lane: {lanes:?}") };
    page(bench, query(lane.track, span(0, 3_600_000))).await.items.into_inner()
}

/// The transfers as text.
async fn lines(bench: &Bench) -> Vec<String> {
    transfers(bench).await.iter().map(|item| item.line.as_str().to_owned()).collect()
}

/// What a watch in words of `word` bits recorded of the frames `feed` gives the bus, `count` of them, as text.
async fn told(word: u8, count: usize, feed: impl FnOnce(&FakeSpi)) -> Vec<String> {
    let (bench, probe) = with(FakeProbe::new()).await;
    feed(&probe.buses()[0]);
    let id = watch(&bench, word).await.expect("the monitor opens");
    recorded(&bench, id, count).await;
    cancel(&bench, id).await;
    assert_eq!(probe.buses()[0].changes_asked(), 0, "the bus keeps its configuration");
    lines(&bench).await
}

#[tokio::test(start_paused = true)]
async fn a_watch_records_each_transfer_until_it_is_cancelled() {
    let (bench, probe) = with(FakeProbe::new()).await;
    let spi = &probe.buses()[0];
    see(spi, (900, 901), &[0x9F, 0x00, 0x00], &[0xFF, 0xEF, 0x40]);
    let id = watch(&bench, 8).await.expect("the monitor opens");
    recorded(&bench, id, 1).await;
    see(spi, (950, 952), &[0x05], &[]);
    recorded(&bench, id, 2).await;
    cancel(&bench, id).await;

    see(spi, (960, 961), &[0x06], &[0x00]);
    tokio::time::advance(Duration::from_millis(500)).await;
    tokio::task::yield_now().await;

    let ms = |at: i64| at * 1_000_000;
    let told: Vec<_> = transfers(&bench)
        .await
        .iter()
        .map(|item| (item.at.raw(), item.end.map(|end| end.raw()), item.line.as_str().to_owned()))
        .collect();
    let expected = [
        (ms(900), Some(ms(901)), "out 9F 00 00, in FF EF 40".to_owned()),
        (ms(950), Some(ms(952)), "out 05".to_owned()),
    ];
    assert_eq!(told, expected, "the recording stays, and the closed monitor adds nothing");
    assert_eq!(spi.changes_asked(), 0, "the bus keeps its configuration");
    assert!(spi.sent().is_empty(), "nothing was sent");
}

#[tokio::test(start_paused = true)]
async fn lost_transfers_are_a_gap() {
    let (bench, probe) = with(FakeProbe::new()).await;
    let spi = &probe.buses()[0];
    see(spi, (900, 901), &[1], &[2]);
    spi.lose(Count::new(2));
    see(spi, (910, 911), &[3], &[4]);
    see(spi, (920, 921), &[5], &[6]);
    let id = watch(&bench, 8).await.expect("the monitor opens");
    recorded(&bench, id, 3).await;
    cancel(&bench, id).await;
    assert_eq!(lines(&bench).await, ["out 01, in 02", "out 03, in 04", "out 05, in 06"]);

    let lane = lanes(&bench).await.remove(0).track;
    let captures = bench.commands.captures();
    // the run counts from its first transfer
    let ms = |nanos: i64| nanos / 1_000_000;
    let gaps = captures.store().gaps(lane.run, lane.track);
    let gaps: Vec<_> = gaps.iter().map(|gap| (ms(gap.start().0), ms(gap.end().0))).collect();
    assert_eq!(gaps, [(1, 10)], "from the end of the one before to the next");
}

#[tokio::test(start_paused = true)]
async fn a_transfer_the_device_cut_says_so() {
    let told = told(8, 1, |spi| see_as(spi, (900, 901), (&[1, 2], &[3, 4]), true)).await;
    assert_eq!(told, ["out 01 02, in 03 04: cut by the device"]);
}

#[tokio::test(start_paused = true)]
async fn sides_of_different_length_are_a_fault_that_is_named() {
    let told = told(8, 1, |spi| see(spi, (900, 901), &[1, 2, 3], &[4])).await;
    assert_eq!(told, ["out 01 02 03, in 04: failed: MOSI and MISO differ in length: 3 and 1 bytes"]);
}

#[tokio::test(start_paused = true)]
async fn words_of_16_bits_are_little_endian() {
    let told = told(16, 1, |spi| see(spi, (900, 901), &[0x34, 0x12, 0x78, 0x56], &[0xCD, 0xAB, 0, 0])).await;
    assert_eq!(told, ["out 1234 5678, in ABCD 0000"]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_saw_nothing_leaves_no_lane() {
    let (bench, _probe) = with(FakeProbe::new()).await;
    let id = watch(&bench, 8).await.expect("the monitor opens");
    recorded(&bench, id, 0).await;
    cancel(&bench, id).await;
    assert!(lanes(&bench).await.is_empty());
}

/// Leaves the monitor of the buses of `model` out, as an adapter without the hardware for it does.
fn without_monitor(model: &mut ApiBundleOwned) {
    let buses = model.root.items.iter().position(|item| item.ident == "spi").expect("the probe has buses");
    let level = model.root.items[buses].get_as_level(model).expect("the buses serve a trait");
    let monitor = level.items.iter().find(|item| item.ident == "monitor").expect("a bus can have a monitor").id;
    let ApiItemKindOwned::Trait { omitted, .. } = &mut model.root.items[buses].kind else {
        unreachable!("the buses serve a trait");
    };
    omitted.get_or_insert_default().push(monitor);
}

#[tokio::test(start_paused = true)]
async fn a_bus_that_cannot_be_watched_is_refused_before_a_job() {
    let (bench, probe) = with(FakeProbe::with_model(without_monitor)).await;
    let refused = watch(&bench, 8).await.expect_err("it has no monitor");
    assert!(refused.to_string().contains("no monitor"), "{refused}");
    assert_eq!(probe.buses()[0].changes_asked(), 0);

    let (whole, _probe) = with(FakeProbe::new()).await;
    for word in [0, 33] {
        let refused = watch(&whole, word).await.expect_err("no such word");
        assert!(refused.to_string().contains("1 to 32 bits"), "{refused}");
    }
    let unknown = LookupError::UnknownSource;
    for path in ["spi[7]", "logic", "nothing"] {
        let refused = whole.served.session().spi().watch(&Bench::person(), bus(path), words_of(8)).await;
        assert!(
            matches!(&refused, Err(CallError::Api(SessionError::Lookup { lookup })) if *lookup == unknown),
            "{path}: {refused:?}"
        );
    }
    for bench in [&bench, &whole] {
        let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("they are listed");
        assert!(jobs.is_empty(), "no job is left");
    }
}
