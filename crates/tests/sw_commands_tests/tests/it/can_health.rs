//! What goes wrong on a CAN bus, recorded beside its frames and told as text (CAN-9): errors, the state of the bus,
//! frames the device lost and a device that was away.

use crate::Bench;
use crate::record::{TURNS_MAX, record, recorded, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_api_types::TapeRun;
use sw_can::health::{Untold, told};
use sw_can::{BusItem, item_path};
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_fake_can_bus::{FakeBus, FakeCanBus};
use wire_weaver::by_path::ByPath as _;
use ww_api::prelude::MaxLen;
use ww_can_bus::{BusError, CanId, Direction, ErrorState, FrameKind, FrameOwned, Phase, ProtocolError, Status};
use ww_self::ApiBundleOwned;
use ww_si::{Count, Second};
use ww_tape::ItemsOwned;

/// All that a bus tells of itself.
const ALL: [&str; 3] = ["can[0].rx", "can[0].bus_errors", "can[0].status"];

/// A bench with `device` as `nb0`.
fn with(device: FakeCanBus) -> (Bench, Arc<FakeCanBus>) {
    let (bench, device) = (Bench::new(), Arc::new(device));
    bench.commands.mount("nb0", device.clone()).expect("nb0 is a role");
    (bench, device)
}

/// A recording of the streams and properties of the adapter at `paths`.
fn of_nb0(paths: &[&str]) -> RecordSpecOwned {
    RecordSpecOwned {
        sources: Some(sources("nb0", paths)),
        onto: RecordOntoOwned::Gathering,
    }
}

/// The frame 0x100 with the one byte `data`.
fn frame(data: u8) -> FrameOwned {
    FrameOwned {
        id: CanId::standard(0x100).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![data]).expect("short"),
    }
}

fn status(state: ErrorState, tec: u8, rec: u8) -> Status {
    Status { state, tec, rec, last_error: None, last_data_error: None }
}

/// Lets a millisecond pass, then has `happen` on `bus`.
async fn next_ms(bus: &FakeBus, happen: impl FnOnce(&FakeBus)) {
    tokio::time::advance(Duration::from_millis(1)).await;
    happen(bus);
}

/// Everything the run `at` holds as text, by time: each item as the app's describers tell it, and each gap.
fn history(bench: &Bench, at: TapeRun) -> Vec<String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let described = store.described(at.run).expect("the run reads");
    let ms = |nanos: i64| nanos / 1_000_000;
    let mut all = Vec::new();
    for def in described.tracks.values() {
        let Some(track) = snapshot.runs[&at.run].tracks.get(&track_def_id(def)) else {
            continue;
        };
        let ItemsOwned::WireWeaver { item: Some(ty), .. } = &def.items else {
            panic!("the items of {} have a type: {:?}", def.label, def.items);
        };
        let describer = bench.commands.describers().of(&ty.krate.crate_id, &ty.path);
        let describer = describer.unwrap_or_else(|| panic!("nothing tells a {}", ty.path));
        for item in track.items(None, store.cache()).expect("the track reads").items {
            let line = describer.describe(&item.payload, 0, 3).expect("it is told").line;
            all.push((item.start, format!("{} ms {}: {line}", ms(item.start), def.label)));
        }
        for gap in store.gaps(at.run, track_def_id(def)) {
            let (from, to) = (gap.start().0, gap.end().0);
            all.push((from, format!("{} ms {}: lost until {} ms", ms(from), def.label, ms(to))));
        }
    }
    all.sort();
    all.into_iter().map(|(_, text)| text).collect()
}

#[tokio::test(start_paused = true)]
async fn errors_states_and_lost_frames_stand_at_their_time_beside_the_frames() {
    let (bench, device) = with(FakeCanBus::with_status(true));
    let tape = record(&bench, of_nb0(&ALL)).await.expect("the bus records");
    recorded(&bench, tape, 1).await;
    let bus = &device.buses()[0];
    next_ms(bus, |bus| bus.receive(Second::milli(1_u16), frame(1))).await;
    recorded(&bench, tape, 2).await;
    let error = BusError {
        kind: ProtocolError::Stuff,
        phase: Phase::Arbitration,
        dir: Direction::Rx,
    };
    next_ms(bus, |bus| bus.error(Second::milli(2_u16), error)).await;
    recorded(&bench, tape, 3).await;
    next_ms(bus, |bus| bus.set_status(status(ErrorState::Warning, 0, 96))).await;
    recorded(&bench, tape, 4).await;
    next_ms(bus, |bus| bus.lose(Count::new(2))).await;
    next_ms(bus, |bus| bus.set_status(status(ErrorState::BusOff, 248, 0))).await;
    recorded(&bench, tape, 5).await;
    next_ms(bus, |bus| bus.receive(Second::milli(6_u16), frame(2))).await;
    recorded(&bench, tape, 6).await;

    assert_eq!(
        history(&bench, tape),
        [
            "0 ms can[0].status: active",
            "1 ms can[0].rx: 0x100 01",
            "1 ms can[0].rx: lost until 6 ms",
            "2 ms can[0].bus_errors: stuff error while receiving",
            "3 ms can[0].status: warning, TEC 0, REC 96",
            "5 ms can[0].status: bus off, TEC 248, REC 0",
            "6 ms can[0].rx: 0x100 02",
        ]
    );
    assert_eq!(bus.changes_asked(), 0, "a recording leaves the bus as it is");
}

#[tokio::test(start_paused = true)]
async fn a_device_that_was_away_leaves_a_gap_in_the_frames_and_an_unknown_state() {
    let (bench, device) = with(FakeCanBus::with_status(true));
    let tape = record(&bench, of_nb0(&["can[0].rx", "can[0].status"])).await.expect("the bus records");
    recorded(&bench, tape, 1).await;
    next_ms(&device.buses()[0], |bus| bus.receive(Second::milli(1_u16), frame(1))).await;
    recorded(&bench, tape, 2).await;

    tokio::time::advance(Duration::from_millis(1)).await;
    bench.commands.unmount("nb0");
    for _ in 0..TURNS_MAX {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_millis(18)).await;
    let back = Arc::new(FakeCanBus::with_status(true));
    // another state than before: the same one would end the gap without an item of its own
    back.buses()[0].set_status(status(ErrorState::Warning, 0, 96));
    bench.commands.mount("nb0", back.clone()).expect("nb0 is a role");
    recorded(&bench, tape, 3).await;
    // it started anew, and so did its clock
    next_ms(&back.buses()[0], |bus| bus.receive(Second::milli(1_u16), frame(2))).await;
    recorded(&bench, tape, 4).await;

    assert_eq!(
        history(&bench, tape),
        [
            "0 ms can[0].status: active",
            "1 ms can[0].rx: 0x100 01",
            "1 ms can[0].rx: lost until 21 ms",
            "2 ms can[0].status: lost until 20 ms",
            "20 ms can[0].status: warning, TEC 0, REC 96",
            "21 ms can[0].rx: 0x100 02",
        ]
    );
}

/// The item path of `can[0]` in `model`.
fn first_bus(model: &ApiBundleOwned) -> [u32; 2] {
    let buses = model.root.items.iter().find(|item| item.ident == "can").expect("the adapter has buses");
    [buses.id.0, 0]
}

/// The sources of `can[0]` that the session lists.
async fn listed(bench: &Bench) -> Vec<String> {
    let all = crate::sources::sources(bench).await;
    let of_bus = all.iter().filter(|listed| listed.source.role.0.as_str() == "nb0");
    let paths = of_bus.map(|listed| listed.source.path.as_str().to_owned());
    paths.filter(|path| path.starts_with("can[0].")).collect()
}

#[test]
fn a_device_tells_its_frames_and_errors_as_they_happen() {
    let model = FakeCanBus::default().api().expect("the fake describes itself");
    let bus = first_bus(&model);
    for item in [BusItem::Rx, BusItem::BusErrors] {
        assert_eq!(told(&model, &bus, item), Ok(()), "{} is a counted stream", item.name());
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_without_bus_errors_says_so_and_records_its_frames() {
    let (bench, device) = with(FakeCanBus::without_bus_errors());
    let model = device.api().expect("the fake describes itself");
    let bus = first_bus(&model);
    assert_eq!(item_path(&model, &bus, BusItem::BusErrors), None);
    let why = told(&model, &bus, BusItem::BusErrors).expect_err("it has no such stream");
    assert_eq!(why, Untold::LeftOut(BusItem::BusErrors));
    assert_eq!(why.to_string(), "the device does not report the errors on its bus");
    assert_eq!(told(&model, &bus, BusItem::Rx), Ok(()));

    let listed = listed(&bench).await;
    assert!(listed.iter().any(|path| path == "can[0].rx"), "{listed:?}");
    assert!(!listed.iter().any(|path| path == "can[0].bus_errors"), "{listed:?}");
    record(&bench, of_nb0(&["can[0].bus_errors"])).await.expect_err("there is nothing to record");
    let tape = record(&bench, of_nb0(&["can[0].rx"])).await.expect("the frames record");
    device.buses()[0].receive(Second::milli(1_u16), frame(1));
    recorded(&bench, tape, 1).await;
}

#[tokio::test(start_paused = true)]
async fn a_device_that_does_not_offer_its_state_to_observers_says_so() {
    let (bench, device) = with(FakeCanBus::with_status(false));
    let model = device.api().expect("the fake describes itself");
    let why = told(&model, &first_bus(&model), BusItem::Status).expect_err("a host can only read it");
    assert_eq!(why, Untold::ReadOnly(BusItem::Status));
    assert_eq!(why.to_string(), "the device does not tell when the state of its bus changes");
    assert!(!listed(&bench).await.iter().any(|path| path == "can[0].status"));

    let offers = FakeCanBus::with_status(true).api().expect("the fake describes itself");
    assert_eq!(told(&offers, &first_bus(&offers), BusItem::Status), Ok(()));
}
