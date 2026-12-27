//! A register read on a timer (I2C-6): it records as a lane in its unit, a late read is skipped, a NACK is a gap, and
//! an agent is asked once. The time is the test's: it goes on only where a test says so.

use crate::reads::{everything, listed, page, query};
use crate::record::{TURNS_MAX, sources, track};
use crate::sources::sources as inputs;
use crate::{Bench, WALL_ZERO};
use std::sync::Arc;
use std::time::Duration;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, SourceRefOwned, TapeRun, TimeRange, TrackRef};
use sw_capture_api::{Capture as _, CaptureState, TrackInfoOwned};
use sw_commands::Limits;
use sw_fake_device::{FakePortwright, I2cStep};
use sw_i2c::control::{BusRequest, on};
use sw_session_api::{Inputs as _, Session as _, SessionError};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, decode};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::prefix::Micro;
use ww_si::units::Volt;
use ww_si::{Fixed, Hz, Millis, Nanos};

/// The chip read, and its map: the first cell's voltage is two bytes at 0x14, the lower one first, in millivolts.
const CHIP: u8 = 0x08;
const MAP: &str = "bq769x2";
const CELL: &str = "Cell 1 Voltage";
const CELL_AT: usize = 0x14;
/// The lane of the first cell.
const LANE: &str = "i2c[0].0x08.Cell 1 Voltage";
/// The item id of `i2c[]` in the fake's root.
const I2C_ITEM: u32 = 6;

fn cell(millivolts: u16) -> Vec<u8> {
    let mut registers = vec![0; CELL_AT];
    registers.extend(millivolts.to_le_bytes());
    // the second cell
    registers.extend(3_300_u16.to_le_bytes());
    registers
}

/// A bench whose first bus has the chip, its first cell at 3.7 V.
fn with_chip() -> Bench {
    let bench = Bench::new();
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_700));
    bench
}

fn source(path: &str) -> SourceRefOwned {
    sources("pw0", &[path]).into_inner().remove(0)
}

/// Has `register` read every `every` as the caller of `cx`.
async fn watch(bench: &Bench, cx: &CallContext, register: &str, every: u32) -> Result<SourceRefOwned, CallError<SessionError>> {
    watch_by(bench, cx, MAP, register, every).await
}

/// [watch] with the register named by the map `map`.
async fn watch_by(
    bench: &Bench,
    cx: &CallContext,
    map: &str,
    register: &str,
    every: u32,
) -> Result<SourceRefOwned, CallError<SessionError>> {
    let short = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let session = bench.served.session();
    session
        .inputs()
        .watch_register(cx, source("i2c[0]"), CHIP, short(map), short(register), Millis::new(every))
        .await
}

/// Has the first cell read every `every` as the person; the run its lane is in.
async fn watched(bench: &Bench, every: u32) -> TapeRun {
    let begun = watch(bench, &Bench::person(), CELL, every).await.expect("the timer starts");
    assert_eq!(begun, source(LANE), "the lane is named by the bus, the chip and the register");
    running(bench).await.expect("the register is recorded")
}

/// The run that records now.
async fn running(bench: &Bench) -> Option<TapeRun> {
    match bench.served.capture().state(&Bench::person()).await.expect("readable") {
        CaptureState::Recording { at, .. } => Some(at),
        _ => None,
    }
}

/// The lane of the register `path` in the run `at`. The bus has a lane of its own beside it.
async fn lane(bench: &Bench, at: TapeRun, path: &str) -> TrackRef {
    let is_it = |track: &TrackInfoOwned| track.track.run == at.run && track.source.as_ref() == Some(&source(path));
    let mut tracks = listed(bench, everything()).await.into_iter();
    tracks.find(is_it).expect("the register has its lane").track
}

/// The lane of the first cell in the run `at` once it holds `count` values: when each came, in milliseconds, and its
/// microvolts.
async fn values(bench: &Bench, at: TapeRun, count: usize) -> Vec<(i64, i64)> {
    values_of(bench, at, LANE, count).await
}

/// [values] of the register `path`.
async fn values_of(bench: &Bench, at: TapeRun, path: &str, count: usize) -> Vec<(i64, i64)> {
    let lane = lane(bench, at, path).await;
    let volts = |bytes: &[u8]| decode::<Fixed<Volt, Micro, i64>>(bytes).expect("a voltage").get();
    for _ in 0..TURNS_MAX {
        let (items, _) = track(bench, lane);
        if items.len() >= count {
            return items.iter().map(|(start, value)| (*start / 1_000_000, volts(value))).collect();
        }
        tokio::task::yield_now().await;
    }
    panic!("the timer gave fewer than {count} values: {:?}", track(bench, lane))
}

async fn passes(millis: u64) {
    tokio::time::advance(Duration::from_millis(millis)).await;
    turns().await;
}

/// Lets everything run that has something to do now.
async fn turns() {
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
}

/// How many transfers the first bus of `device` was asked for.
fn transfers(device: &FakePortwright) -> usize {
    device.i2cs()[0].steps().iter().filter(|step| matches!(step, I2cStep::Transfer(_))).count()
}

#[tokio::test(start_paused = true)]
async fn a_register_on_a_timer_is_a_lane_in_its_unit() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    assert_eq!(values(&bench, at, 1).await, [(0, 3_700_000)], "the first read is at once");
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_650));
    passes(100).await;
    assert_eq!(values(&bench, at, 2).await, [(0, 3_700_000), (100, 3_650_000)]);
    assert_eq!(transfers(&bench.device), 2, "nothing reads between");
    assert!(inputs(&bench).await.iter().any(|input| input.source == source(LANE)), "it is a source");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// A map file of the map `id`, whose one register is the first cell.
fn map_file(id: &str) -> String {
    format!(
        r#"format = "scopewright-regmap"
version = 1
id = "{id}"
chip = "Mine"

[[register]]
address = "0x14"
name = "Supply"
bytes = 2
order = "low-first"
decimals = 3
unit = "V"
"#
    )
}

#[tokio::test(start_paused = true)]
async fn a_map_of_the_project_or_of_this_pc_names_a_register() {
    let bench = Bench::on_files();
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_700));
    crate::data_files::put(&bench, &Bench::person(), "files/regmaps/board.toml", &map_file("board")).await;
    let on_pc = bench.root.path().join("library/files/regmaps");
    std::fs::create_dir_all(&on_pc).expect("a folder");
    std::fs::write(on_pc.join("lab.toml"), map_file("lab")).expect("written");
    for (map, every) in [("board", 100), ("lab", 200)] {
        let begun = watch_by(&bench, &Bench::person(), map, "Supply", every).await;
        assert_eq!(begun.expect("the timer starts"), source("i2c[0].0x08.Supply"), "{map}");
    }
    let at = running(&bench).await.expect("the register is recorded");
    assert_eq!(values_of(&bench, at, "i2c[0].0x08.Supply", 1).await[0], (0, 3_700_000), "in the unit of the map");
    let unknown = watch_by(&bench, &Bench::person(), "nowhere", "Supply", 100).await;
    assert!(matches!(unknown, Err(CallError::Common(_))), "{unknown:?}");
}

#[tokio::test(start_paused = true)]
async fn each_read_stands_on_the_lane_of_the_bus() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    passes(100).await;
    values(&bench, at, 2).await;
    let of_bus = |track: &TrackInfoOwned| track.source.as_ref() == Some(&source("i2c[0]"));
    let bus = listed(&bench, everything()).await.into_iter().find(of_bus).expect("the bus has its lane");
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let items = page(&bench, query(bus.track, all)).await;
    let lines: Vec<&str> = items.items.iter().map(|item| item.line.as_str()).collect();
    assert_eq!(lines, ["0x08 W 14 R 74 0E"; 2]);
}

#[tokio::test(start_paused = true)]
async fn a_late_read_is_skipped_and_leaves_a_gap() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    // the PC sleeps through the reads of 100, 200 and 300 ms
    passes(350).await;
    let times = |values: Vec<(i64, i64)>| values.into_iter().map(|(at, _)| at).collect::<Vec<_>>();
    assert_eq!(times(values(&bench, at, 2).await), [0, 350], "one read, not a burst");
    passes(50).await;
    assert_eq!(times(values(&bench, at, 3).await), [0, 350, 400], "the next one is on the grid");
    let (_, gaps) = track(&bench, lane(&bench, at, LANE).await);
    let [(_, to)] = gaps[..] else { panic!("one gap: {gaps:?}") };
    assert_eq!(to, 350_000_000, "it ends at the value that came");
}

#[tokio::test(start_paused = true)]
async fn a_nack_is_a_gap_and_the_reads_go_on() {
    let bench = Bench::new();
    let at = watched(&bench, 100).await;
    turns().await;
    passes(100).await;
    assert_eq!(values(&bench, at, 0).await, [], "no chip, no value");
    assert_eq!(transfers(&bench.device), 2);
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_700));
    passes(100).await;
    assert_eq!(values(&bench, at, 1).await, [(200, 3_700_000)]);
}

#[tokio::test(start_paused = true)]
async fn asked_again_only_the_time_changes() {
    let bench = with_chip();
    let at = watched(&bench, 3_600_000).await;
    values(&bench, at, 1).await;
    passes(1_000).await;
    assert_eq!(watched(&bench, 100).await, at, "the same recording");
    turns().await;
    passes(100).await;
    let times: Vec<i64> = values(&bench, at, 2).await.into_iter().map(|(at, _)| at).collect();
    assert_eq!(times, [0, 1_100], "it does not wait for the end of the hour");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_timer_reads_no_more_and_keeps_its_lane() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    session.inputs().unwatch(&cx, source(LANE)).await.expect("it runs");
    assert_eq!(running(&bench).await, None, "nothing else recorded");
    let read = transfers(&bench.device);
    passes(1_000).await;
    assert_eq!(transfers(&bench.device), read);
    assert_eq!(values(&bench, at, 1).await.len(), 1, "what was recorded stays");
    assert!(
        !inputs(&bench).await.iter().any(|input| input.live && input.source == source(LANE)),
        "only what the tape holds"
    );
    let again = session.inputs().unwatch(&cx, source(LANE)).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Lookup { .. }))), "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stop_of_the_recording_ends_the_timer() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    let read = transfers(&bench.device);
    passes(1_000).await;
    assert_eq!(transfers(&bench.device), read);
    let next = watched(&bench, 100).await;
    assert_ne!(next.run, at.run, "it can start again");
}

#[tokio::test(start_paused = true)]
async fn a_timer_waits_for_its_device_and_goes_on() {
    let bench = with_chip();
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    bench.commands.unmount("pw0");
    passes(500).await;
    assert_eq!(values(&bench, at, 1).await.len(), 1, "nothing comes while the device is away");
    let changed = watch(&bench, &Bench::person(), CELL, 200).await;
    assert_eq!(changed.expect("a timer that waits takes another time"), source(LANE));

    let back = Arc::new(FakePortwright::new());
    back.i2cs()[0].add_chip(CHIP, &cell(3_600));
    bench.commands.mount("pw0", back.clone()).expect("pw0 is a role");
    assert_eq!(values(&bench, at, 2).await[1].1, 3_600_000, "it goes on on its own lane");
    let read = transfers(&back);
    passes(200).await;
    assert_eq!(transfers(&back), read + 1, "at the time it was given meanwhile");
}

#[tokio::test(start_paused = true)]
async fn a_bus_that_is_off_is_tried_once_a_second_until_it_is_on() {
    let bench = with_chip();
    let bus = &bench.device.i2cs()[0];
    bus.start_off();
    let at = watched(&bench, 10).await;
    turns().await;
    let tried = transfers(&bench.device);
    for _ in 0..9 {
        passes(100).await;
    }
    assert_eq!(transfers(&bench.device), tried, "a bus that is off is left alone");
    bus.set_level(3_300);
    turn_on(&bench).await;
    passes(100).await;
    assert_eq!(values(&bench, at, 1).await[0].1, 3_700_000);
}

/// Turns the first bus on at 100 kHz, as the person.
async fn turn_on(bench: &Bench) {
    let request = BusRequest::Configure(on(Hz::new(100_000), None));
    let model = bench.device.api().expect("the fake has a model");
    let path = sw_i2c::named_path(&model, &[I2C_ITEM, 0], request.method()).expect("an I2C bus");
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    slot.call(&cx, &path, request.args().expect("it serializes")).await.expect("the bus answers");
    assert!(bench.device.i2cs()[0].is_on(), "it has a level and its pins");
}

#[tokio::test(start_paused = true)]
async fn an_agent_is_asked_once_at_the_start() {
    let bench = Arc::new(with_chip());
    let asks = bench.clone();
    let call = tokio::spawn(async move { watch(&asks, &Bench::agent(), CELL, 100).await });
    let asked = bench.pending().await;
    assert_eq!(asked[0].path.as_str(), "session.inputs.watch_register");
    assert!(asked[0].args.contains(CELL), "the card names the register: {:?}", asked[0].args);
    assert_eq!(transfers(&bench.device), 0, "nothing is read before the yes");
    bench.approve_next().await;
    call.await.expect("the task ends").expect("the timer starts");
    let at = running(&bench).await.expect("the register is recorded");
    for nth in 1..5 {
        values(&bench, at, nth).await;
        passes(100).await;
    }
    let filter = ApprovalFilter { actor: None, pending: false };
    let approvals = bench.served.actors().approvals(&Bench::person(), filter).await;
    assert_eq!(approvals.expect("readable").len(), 1, "no read asks");
    let stop = bench.served.session().inputs().unwatch(&Bench::agent(), source(LANE)).await;
    stop.expect("a stop asks nobody");
}

#[tokio::test(start_paused = true)]
async fn a_new_run_of_the_app_starts_no_timer() {
    let bench = Bench::on_files();
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_700));
    let at = watched(&bench, 100).await;
    values(&bench, at, 1).await;
    let Bench { root, commands, served, device, hub, .. } = bench;
    drop((commands, served, device, hub));

    let bench = Bench::on_files_again(root, [8; 16], WALL_ZERO, Limits::default());
    bench.device.i2cs()[0].add_chip(CHIP, &cell(3_700));
    passes(1_000).await;
    assert_eq!(transfers(&bench.device), 0, "the project knows the register, and nothing reads it");
    assert_eq!(running(&bench).await, None);
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_read_is_refused() {
    let bench = with_chip();
    let person = Bench::person();
    let no_register = watch(&bench, &person, "Cell 99 Voltage", 100).await;
    assert!(matches!(no_register, Err(CallError::Common(_))), "{no_register:?}");
    for every in [9, 3_600_001] {
        let refused = watch(&bench, &person, CELL, every).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "{every} ms: {refused:?}");
    }
    bench.commands.unmount("pw0");
    let away = watch(&bench, &person, CELL, 100).await;
    assert!(matches!(away, Err(CallError::Common(_))), "{away:?}");
    assert_eq!(running(&bench).await, None, "nothing began");
    assert_eq!(transfers(&bench.device), 0);
}
