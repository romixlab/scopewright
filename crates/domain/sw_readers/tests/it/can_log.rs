//! The reader of CAN logs, as the app has it.

use eventfull_reader_module::api::{FileHeadOwned, FileInfoOwned, ReaderInfoOwned, StartOwned, Sure};
use eventfull_reader_module::tables::JobErrorOwned;
use eventfull_table_host::{FeedLink, RunError, recognise};
use eventfull_table_testkit::{RecordedTrack, Whole, read_whole};
use futures_lite::future::block_on;
use wire_weaver::CallContext;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{BusError, CanId, ErrorState, ProtocolError, RxFrameOwned, Status};

const CANDUMP: &[u8] = include_bytes!("../../../../../fuzz/corpus/can_log/export_candump");
const ASC: &[u8] = include_bytes!("../../../../../fuzz/corpus/can_log/export_asc");
const PCAPNG: &[u8] = include_bytes!("../../../../../fuzz/corpus/can_log/export_pcapng");
const ERRORS: &[u8] = include_bytes!("../../../../../fuzz/corpus/can_log/candump_errors");

/// What the reader makes of the file `name` with these `bytes`.
fn read(name: &str, bytes: &[u8]) -> Result<Whole, RunError> {
    let module = sw_readers::built_in();
    let readers = module.readers().readers;
    let info = readers.iter().find(|info| info.id == sw_readers::CAN_LOG).expect("the app has the reader");
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    read_whole(&module, &link, info, name, bytes, vec![])
}

/// The tracks of the one recording of `whole`: the label, the dimensions as text, what came.
fn tracks(whole: &Whole) -> Vec<(String, String, RecordedTrack)> {
    let recorded = whole.recordings.get(&0).expect("the recording");
    let told = recorded.tracks.values().map(|track| {
        let def = track.definition.as_ref().expect("it is defined");
        let dimensions = def.dimensions.iter().map(|dimension| format!("{}={}", dimension.name, dimension.value));
        (def.label.clone(), dimensions.collect::<Vec<_>>().join(" "), track.clone())
    });
    told.collect()
}

/// When each frame of `track` stands, and the frame.
fn frames(track: &RecordedTrack) -> Vec<(i64, RxFrameOwned)> {
    let frame = |bytes: &[u8]| RxFrameOwned::from_ww_bytes_owned(bytes).expect("a frame");
    track.items.iter().map(|item| (item.start.0, frame(&item.payload))).collect()
}

/// The ids of the readers that are sure of the file `name`.
fn known(name: &str, bytes: &[u8]) -> Vec<String> {
    let module = sw_readers::built_in();
    let readers: Vec<ReaderInfoOwned> = module.readers().readers;
    let file = FileInfoOwned { name: name.to_owned(), size: bytes.len() as u64 };
    let head = FileHeadOwned { file, head: bytes.to_vec() };
    let guesses = block_on(recognise(&module, &CallContext::local(), &readers, &head)).expect("an answer");
    let sure = guesses.iter().filter(|guess| guess.sure == Sure::Sure);
    sure.filter_map(|guess| readers.get(usize::from(guess.reader)))
        .map(|info| info.id.clone())
        .collect()
}

#[test]
fn each_bus_of_a_log_is_a_track_as_a_device_has_it() {
    let whole = read("drive.log", CANDUMP).expect("it reads");
    let tracks = tracks(&whole);
    let named: Vec<_> = tracks.iter().map(|(label, dimensions, _)| (label.as_str(), dimensions.as_str())).collect();
    assert_eq!(named, [("CAN", "bus=Body_CAN device=drive.log"), ("CAN", "bus=can0 device=drive.log")]);
    let [recording] = whole.found.recordings.as_slice() else {
        panic!("one recording")
    };
    let Some(StartOwned::Utc { at, .. }) = &recording.start else {
        panic!("it has a date")
    };
    assert_eq!(at.0, 1_763_200_001_000_000_000, "the clock starts at the first frame");
    let (_, _, can0) = tracks.last().expect("two tracks");
    let frames = frames(can0);
    let times: Vec<i64> = frames.iter().map(|(at, _)| *at).collect();
    assert_eq!(times, [0, 250_000, 500_000, 2_000_000_000]);
    let (_, first) = frames.first().expect("a frame");
    assert_eq!(first.frame.id, CanId::standard(0x123).expect("11 bits"));
    assert_eq!(first.frame.data.to_vec(), [0x11, 0x22, 0x33]);
    assert!(whole.rest.left_out.is_empty() && whole.rest.notes.is_empty(), "{:?}", whole.rest);
}

/// Number 0 holds the definitions of a tape, and a track with it panics. The contract test reads other files before a log.
#[test]
fn the_tracks_of_every_log_are_numbered_from_1() {
    for (name, bytes, tracks) in [("a.log", CANDUMP, 2), ("a.asc", ASC, 2), ("e.log", ERRORS, 3)] {
        let whole = read(name, bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        let recorded = whole.recordings.get(&0).expect("the recording");
        let numbers: Vec<u32> = recorded.tracks.keys().map(|number| number.get()).collect();
        assert_eq!(numbers, (1..=tracks).collect::<Vec<_>>(), "{name}");
    }
}

/// The three files are what the app's export writes of the same frames. The capture has their times to the nanosecond, the
/// texts to the microsecond before.
#[test]
fn what_the_app_exports_reads_back_the_same_from_every_format() {
    let of = |name: &str, bytes: &[u8]| {
        let whole = read(name, bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        let mut buses: Vec<_> = tracks(&whole).iter().map(|(_, _, track)| frames(track)).collect();
        buses.sort_by_key(Vec::len);
        buses
    };
    let candump = of("a.log", CANDUMP);
    assert_eq!(candump.iter().map(Vec::len).collect::<Vec<_>>(), [2, 4]);
    assert_eq!(of("a.asc", ASC), candump);
    let mut capture = of("a.pcapng", PCAPNG);
    let times: Vec<Vec<i64>> = capture.iter().map(|bus| bus.iter().map(|(at, _)| *at).collect()).collect();
    assert_eq!(
        times,
        [vec![500_000, 750_999], vec![0, 250_001, 500_000, 2_000_000_000]],
        "nothing of the time is lost"
    );
    for (at, _) in capture.iter_mut().flatten() {
        *at -= *at % 1_000;
    }
    assert_eq!(capture, candump);
}

#[test]
fn an_asc_log_starts_at_its_date_whose_zone_it_does_not_name() {
    let whole = read("a.asc", ASC).expect("it reads");
    let start = whole.found.recordings.first().and_then(|recording| recording.start.clone());
    let Some(StartOwned::Local { date_time, zone: None }) = start else {
        panic!("a local date, not {start:?}")
    };
    assert_eq!((date_time.day.get(), date_time.time.get()), (20_407, 35_201_000_000_000));
}

#[test]
fn errors_and_states_of_a_bus_are_tracks_of_their_own_and_an_overrun_is_told() {
    let whole = read("e.log", ERRORS).expect("it reads");
    let tracks = tracks(&whole);
    let labels: Vec<_> = tracks.iter().map(|(label, dimensions, _)| (label.as_str(), dimensions.as_str())).collect();
    assert_eq!(
        labels,
        [
            ("CAN", "bus=can0 device=e.log"),
            ("can0.bus_errors", "device=e.log"),
            ("can0.status", "device=e.log")
        ]
    );
    let [_, (_, _, errors), (_, _, states)] = tracks.as_slice() else {
        panic!("three tracks")
    };
    let kinds: Vec<_> = errors
        .items
        .iter()
        .map(|item| (item.start.0, BusError::from_ww_bytes_owned(&item.payload).expect("an error").kind))
        .collect();
    let expected = [
        (1_000_000, ProtocolError::Stuff),
        (2_000_000, ProtocolError::Ack),
        (5_000_000, sw_can::log::UNSPECIFIC),
    ];
    assert_eq!(kinds, expected);
    let states: Vec<_> = states
        .items
        .iter()
        .map(|item| Status::from_ww_bytes_owned(&item.payload).expect("a state").state)
        .collect();
    assert_eq!(states, [ErrorState::Passive, ErrorState::BusOff, ErrorState::Active]);
    let left: Vec<_> = whole.rest.left_out.iter().map(|left| left.text.as_str()).collect();
    assert_eq!(left, ["Times that the log says the controller lost frames, but not how many: 1."]);
}

#[test]
fn lines_that_do_not_read_are_told_by_number_and_late_frames_counted() {
    let mut log = String::from("(1735550000.5) can0 100#01\n(1735550000.1) can0 100#02\n");
    for _ in 0..25 {
        log.push_str("(1735550001.0) can0 100#1\n");
    }
    let whole = read("a.log", log.as_bytes()).expect("it reads");
    let tracks = tracks(&whole);
    let [(_, _, track)] = tracks.as_slice() else { panic!("one track") };
    assert_eq!(track.items.iter().map(|item| item.start.0).collect::<Vec<_>>(), [0, 0]);
    let left: Vec<_> = whole.rest.left_out.iter().map(|left| left.text.as_str()).collect();
    assert_eq!(left.len(), 21, "{left:?}");
    assert_eq!(left.first(), Some(&"Line 3 is left out: its data does not read."));
    assert_eq!(left.last(), Some(&"After those, 5 lines are left out too, as they do not read."));
    let [note] = whole.rest.notes.as_slice() else {
        panic!("a note on the late frame")
    };
    assert!(note.text.ends_with("stand later than they came: 1."), "{}", note.text);
}

#[test]
fn a_long_name_is_cut_to_what_a_source_may_have() {
    let name = format!("{}ä.log", "n".repeat(31));
    let whole = read(&name, CANDUMP).expect("it reads");
    let (_, dimensions, _) = tracks(&whole).remove(0);
    assert_eq!(dimensions, format!("bus=Body_CAN device={}", "n".repeat(31)));
}

#[test]
fn a_log_without_a_bus_is_refused() {
    let head = b"date Wed Dec 30 10:00:00.000 2026\nbase hex  timestamps absolute\n";
    for bytes in [&head[..], b"no log at all", b""] {
        assert!(matches!(read("a.asc", bytes), Err(RunError::Module(JobErrorOwned::Unfit { .. }))));
    }
}

#[test]
fn a_can_log_is_known_by_its_content_and_other_files_are_left_to_their_readers() {
    for (name, bytes) in [("a.log", CANDUMP), ("a.asc", ASC), ("a.pcapng", PCAPNG)] {
        assert!(sw_readers::is_can_log(bytes), "{name}");
        let known = known(name, bytes);
        assert!(known.iter().any(|id| id == sw_readers::CAN_LOG), "{name}: {known:?}");
    }
    let ethernet = include_bytes!("../../../../../fuzz/corpus/pcap/micros_little");
    for bytes in [&ethernet[..], b"date time;volts\n2026-12-30 10:00;5\n", b""] {
        assert!(!sw_readers::is_can_log(bytes));
    }
}
