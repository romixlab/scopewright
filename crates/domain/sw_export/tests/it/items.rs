//! The items of a track as a format is given them: a row each, a column per field of their type (FILE-17).

use crate::levels::one_pin;
use crate::{BUILT_IN_CSV, Bench, clipboard, origin, refused};
use eventfull_export_host::ROW_BYTES_MAX;
use std::sync::Arc;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_can::{BUS_DIMENSION, FrameDescriber, carrying_frames, frame_track};
use sw_capture::{Captures, EventsTrack, Tick, TickSpan, TrackHints};
use sw_describe::Describers;
use sw_export::api::{CellState, CellsOwned, DataOwned, LossKind, Role, ScalarOwned, ShapeOwned, TrackOwned, ValuesOwned};
use sw_export::{Modules, offers, open, text};
use sw_exports_api::{ExportKind, ExportWhatOwned, ItemsExport};
use sw_i2c::CallDescriber;
use sw_items::i2c::{I2C_CALL_PATH, I2C_LABEL, I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_items::{ITEMS_VERSION, WIRE};
use sw_session_clock::SessionClock;
use ww_api::prelude::{MaxLen, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_i2c::I2cAddress;
use ww_si::{Bytes, Nanos};
use ww_version::{FullVersion, Version, WireVersion};

/// An end past any recording: an item that has not ended.
const OPEN: i64 = i64::MAX / 2 + 1;

/// An item to write: its start, its end and its payload.
type Written = (i64, i64, Vec<u8>);

/// A session with a closed run that holds `items` on a track of `shape`.
fn session(shape: &EventsTrack<'_>, items: &[Written]) -> (Captures, TrackRef) {
    let captures = Captures::in_memory(SessionClock::new([5; 16], Tick(0))).expect("a store in memory");
    let captures = carrying_frames(captures);
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut writer) = capture.add_events(shape, TrackHints::default()).expect("a track");
    for (start, end, payload) in items {
        writer.push(Tick(*start), Tick(*end), 0, payload).expect("written");
    }
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, TrackRef { run, track })
}

/// The track of the transactions of a bus.
fn calls() -> EventsTrack<'static> {
    EventsTrack {
        label: I2C_LABEL,
        dimensions: &[],
        item_crate: ITEMS_VERSION,
        item_path: I2C_CALL_PATH,
        item_wire: WIRE,
        spans: true,
    }
}

/// A track of a type nothing here knows.
fn unknown() -> EventsTrack<'static> {
    EventsTrack {
        label: "Odd",
        dimensions: &[],
        item_crate: FullVersion::new("nobody_knows", Version::new(1, 0, 0)),
        item_path: "Odd",
        item_wire: WireVersion::new(1, 0),
        spans: false,
    }
}

/// A read of one byte that ended as `outcome`, with the bytes it gave.
fn read(outcome: I2cOutcomeOwned, data: Vec<u8>) -> Vec<u8> {
    let part = I2cPartOwned::Read { len: Bytes::new(1), data: MaxLen::new(data).expect("short") };
    let call = I2cCallOwned {
        start: Nanos::new(0),
        end: Nanos::new(1),
        addr: I2cAddress::seven(0x68).expect("7 bits"),
        parts: MaxLen::new(vec![part]).expect("one part"),
        outcome,
    };
    call.to_ww_bytes_owned().expect("a call encodes")
}

/// What tells the transactions of a bus and its frames.
fn describers() -> Describers {
    let mut all = Describers::default();
    all.register(Arc::new(CallDescriber));
    all.register(Arc::new(FrameDescriber));
    all
}

/// The export of the items of `track` from `span`'s start to its end, in ticks.
fn items(track: TrackRef, span: Option<(i64, i64)>) -> ExportWhatOwned {
    let at = |ns: i64| SessionTime::new(Nanos::new(ns));
    let span = span.map(|(start, end)| TimeRange::new(at(start), at(end)).expect("in order"));
    ExportWhatOwned::Items(ItemsExport { track, span })
}

/// A table that was read, in the one block a few rows make.
struct Read {
    track: TrackOwned,
    cells: Vec<CellsOwned>,
}

impl Read {
    fn of(captures: &Captures, what: &ExportWhatOwned, describers: &Describers) -> Self {
        let mut opened = open(captures, what, &origin(), describers).expect("opens");
        let track = opened.source().track().clone();
        let Some(DataOwned::Table(cells)) = opened.source_mut().next().expect("read") else {
            panic!("rows")
        };
        assert_eq!(opened.source_mut().next().expect("read"), None);
        Self { track, cells }
    }

    fn names(&self) -> Vec<&str> {
        let ShapeOwned::Table { columns, .. } = &self.track.shape else {
            panic!("a table")
        };
        columns.iter().map(|column| column.name.as_str()).collect()
    }

    /// The cells of the column `name`.
    fn column(&self, name: &str) -> &CellsOwned {
        let at = self.names().iter().position(|own| *own == name);
        &self.cells[at.unwrap_or_else(|| panic!("{name} among {:?}", self.names()))]
    }

    /// The bytes of each cell of the column `name`, of a text or of bytes; `None` for one without a value.
    fn bytes(&self, name: &str) -> Vec<Option<Vec<u8>>> {
        let cells = self.column(name);
        let ValuesOwned::Bytes { ends, bytes } = &cells.values else {
            panic!("{name} holds bytes: {cells:?}")
        };
        let mut from = 0;
        let mut all = Vec::new();
        for (row, end) in ends.iter().enumerate() {
            let to = usize::try_from(*end).expect("in the block");
            let there = cells.states.get(row).is_none_or(|state| *state == CellState::Value);
            all.push(there.then(|| bytes[from..to].to_vec()));
            from = to;
        }
        all
    }

    fn texts(&self, name: &str) -> Vec<Option<String>> {
        let text = |bytes| String::from_utf8(bytes).expect("text");
        self.bytes(name).into_iter().map(|cell| cell.map(text)).collect()
    }

    fn fact(&self, name: &str) -> Option<&ScalarOwned> {
        self.track.facts.iter().find(|fact| fact.name == name).map(|fact| &fact.value)
    }
}

/// `text` in a cell.
fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn a_transaction_has_its_fields_and_a_nak_says_so() {
    let nack = read(I2cOutcomeOwned::Nack { part: 0, byte: Some(0) }, vec![]);
    let written = [(10, 20, read(I2cOutcomeOwned::Done, vec![0x71])), (30, 45, nack)];
    let (captures, track) = session(&calls(), &written);
    let given = Read::of(&captures, &items(track, None), &describers());
    let fields = ["chip", "outcome", "error", "write", "read", "part", "Other fields"];
    assert_eq!(given.names(), [&["Start", "End", "Text"][..], &fields[..], &["Raw"][..]].concat());
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10, 30]));
    assert_eq!(given.column("End").values, ValuesOwned::I64(vec![20, 45]));
    assert_eq!(given.texts("Text"), [some("0x68 R 71"), some("0x68 R ×1: NACK on the address")]);
    assert_eq!(given.texts("outcome"), [some("done"), some("NACK on the address")]);
    assert_eq!(given.bytes("read"), [Some(vec![0x71]), None], "bytes, and none where none were read");
    let others = given.texts("Other fields");
    assert!(
        others[0].is_none() && others[1].as_deref().is_some_and(|text| text.starts_with("read=none of ")),
        "{others:?}"
    );
    assert_eq!(given.bytes("Raw"), [None, None], "both decode");
}

#[test]
fn the_ends_are_marked_as_times() {
    let (captures, track) = session(&calls(), &[(10, 20, read(I2cOutcomeOwned::Done, vec![1]))]);
    let given = Read::of(&captures, &items(track, None), &describers());
    let ShapeOwned::Table { columns, .. } = &given.track.shape else {
        panic!("a table")
    };
    let roles: Vec<Role> = columns.iter().take(3).map(|column| column.role).collect();
    assert_eq!(roles, [Role::Start, Role::End, Role::Value]);
}

/// A session with a classic frame and an FD one.
fn frames() -> (Captures, TrackRef) {
    let frame = |kind, data: Vec<u8>| {
        let id = CanId::Standard(U11::new(0x123).expect("11 bits"));
        let data = MaxLen::new(data).expect("at most 64 bytes");
        let received = RxFrameOwned { frame: FrameOwned { id, kind, data }, filter: None };
        received.to_ww_bytes_owned().expect("a frame encodes")
    };
    let fd = FrameKind::Fd { brs: true, esi: false };
    let written = [(10, 20, frame(FrameKind::Data, vec![1, 2])), (30, 40, frame(fd, (0..12).collect()))];
    session(&frame_track(&[(BUS_DIMENSION, "can0")]), &written)
}

#[test]
fn a_can_fd_frame_has_its_data_as_bytes() {
    let (captures, track) = frames();
    let given = Read::of(&captures, &items(track, None), &describers());
    assert_eq!(given.column("id").values, ValuesOwned::I64(vec![0x123, 0x123]));
    assert_eq!(given.bytes("data"), [Some(vec![1, 2]), Some((0..12).collect())]);
    assert_eq!(given.texts("kind"), [some("data"), some("FD, bit rate switched")]);
    assert_eq!(given.column("extended").values, ValuesOwned::Bool(vec![false, false]));
}

#[test]
fn without_a_describer_the_columns_come_from_the_definition_the_run_carries() {
    let nack = read(I2cOutcomeOwned::Nack { part: 0, byte: Some(3) }, vec![]);
    let written = [(10, 20, read(I2cOutcomeOwned::Done, vec![0x71])), (30, 45, nack)];
    let (captures, track) = session(&calls(), &written);
    let given = Read::of(&captures, &items(track, None), &Describers::default());
    assert_eq!(given.fact("Fields"), None);
    assert_eq!(given.column("end").values, ValuesOwned::I64(vec![1, 1]), "a quantity is its number");
    assert_eq!(given.texts("addr"), [some("Seven"), some("Seven")]);
    assert_eq!(given.texts("outcome"), [some("Done"), some("Nack")]);
    let byte = given.column("outcome.Nack.byte");
    assert_eq!(byte.states, [CellState::Empty, CellState::Value], "a good transaction has no such field");
    assert!(matches!(&byte.values, ValuesOwned::U16(numbers) if numbers[1] == 3), "{byte:?}");
    assert_eq!(given.bytes("Raw"), [None, None], "both decode");
    assert_eq!(given.fact("Fields"), None);
}

#[test]
fn a_definition_that_leaves_a_type_out_gives_no_empty_columns_and_says_so() {
    // the bundle of ww_can_bus only names the types of its filter index
    let (captures, track) = frames();
    let given = Read::of(&captures, &items(track, None), &Describers::default());
    assert_eq!(given.names(), ["Start", "End", "Text", "Raw"]);
    assert!(given.bytes("Raw").iter().all(Option::is_some), "the bytes are kept");
    assert!(
        matches!(given.fact("Fields"), Some(ScalarOwned::Text(why)) if why.contains("leaves out the definition")),
        "{:?}",
        given.track.facts
    );
}

#[test]
fn an_item_of_an_unknown_type_keeps_its_time_and_its_bytes() {
    let (captures, track) = session(&unknown(), &[(10, 10, vec![0xCA, 0xFE]), (20, 20, vec![])]);
    let given = Read::of(&captures, &items(track, None), &describers());
    assert_eq!(given.names(), ["Start", "Text", "Raw"]);
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10, 20]));
    assert_eq!(given.texts("Text"), [some("cafe"), some("")]);
    assert_eq!(given.bytes("Raw"), [Some(vec![0xCA, 0xFE]), Some(vec![])]);
    assert!(
        matches!(given.fact("Fields"), Some(ScalarOwned::Text(why)) if why.contains("not known")),
        "{:?}",
        given.track.facts
    );
}

#[test]
fn an_item_that_does_not_decode_is_not_dropped() {
    let written = [(10, 20, vec![0xFF]), (30, 40, read(I2cOutcomeOwned::Done, vec![0x71]))];
    let (captures, track) = session(&calls(), &written);
    let given = Read::of(&captures, &items(track, None), &describers());
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10, 30]));
    assert_eq!(given.texts("chip"), [None, some("0x68")]);
    assert_eq!(given.bytes("Raw"), [Some(vec![0xFF]), None]);
}

#[test]
fn an_item_too_large_for_a_row_is_cut_and_says_so() {
    let large = ROW_BYTES_MAX + 1;
    let (captures, track) = session(&unknown(), &[(10, 10, vec![0xAB; large]), (20, 20, vec![1])]);
    let what = items(track, None);
    let given = Read::of(&captures, &what, &describers());
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10, 20]), "it keeps its row");
    let kept = ROW_BYTES_MAX / 2;
    assert_eq!(given.bytes("Raw"), [Some(vec![0xAB; kept]), Some(vec![1])]);
    let said = format!("Too large for a row: the column Raw holds the first {kept} of its {large} bytes.");
    assert_eq!(given.texts("Text"), [Some(said), some("01")]);
    let mut opened = open(&captures, &what, &origin(), &describers()).expect("opens");
    let losses: Vec<LossKind> = opened.source_mut().losses().iter().map(|loss| loss.kind).collect();
    assert_eq!(losses, [LossKind::Cut], "told before the file is written");
}

#[test]
fn small_items_lose_nothing() {
    let (captures, track) = session(&unknown(), &[(10, 10, vec![1])]);
    let mut opened = open(&captures, &items(track, None), &origin(), &describers()).expect("opens");
    assert_eq!(opened.source_mut().losses(), []);
}

#[test]
fn an_open_item_has_no_end() {
    let done = || read(I2cOutcomeOwned::Done, vec![0x71]);
    let (captures, track) = session(&calls(), &[(10, 20, done()), (30, OPEN, done())]);
    let given = Read::of(&captures, &items(track, None), &describers());
    assert_eq!(given.column("End").states, [CellState::Value, CellState::NotRecorded]);
}

#[test]
fn an_item_across_the_start_of_the_span_is_given_whole() {
    let done = || read(I2cOutcomeOwned::Done, vec![0x71]);
    let (captures, track) = session(&calls(), &[(10, 20, done()), (30, 60, done()), (70, 80, done()), (90, 95, done())]);
    let given = Read::of(&captures, &items(track, Some((50, 85))), &describers());
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![30, 70]));
    assert_eq!(given.column("End").values, ValuesOwned::I64(vec![60, 80]));
}

#[test]
fn a_stretch_nobody_recorded_is_no_row_and_is_counted() {
    let captures = Captures::in_memory(SessionClock::new([5; 16], Tick(0))).expect("a store in memory");
    let mut track = None;
    for (job, at, (start, end)) in [(1, 10, (0, 30)), (2, 50, (45, 70))] {
        let mut capture = captures.begin(job).expect("a run");
        let run = capture.id();
        let (id, mut writer) = capture.add_events(&unknown(), TrackHints::default()).expect("a track");
        writer.push(Tick(at), Tick(at), 0, &[1]).expect("written");
        drop(writer);
        capture.close().expect("closed");
        let during = TickSpan::new(Tick(start), Tick(end)).expect("in order");
        captures.show_over(run, &[id], (captures.clock().key(), during)).expect("shown");
        track = Some(TrackRef { run, track: id });
    }
    let given = Read::of(&captures, &items(track.expect("a track"), None), &describers());
    assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10, 50]));
    assert_eq!(given.fact("Stretches not recorded"), Some(&ScalarOwned::Int(1)));
    assert_eq!(given.fact("Time not recorded"), Some(&ScalarOwned::Decimal { mantissa: 15, exponent: -9 }));
}

#[test]
fn what_a_running_recording_has_not_told_yet_is_not_missing() {
    let captures = Captures::in_memory(SessionClock::new([5; 16], Tick(0))).expect("a store in memory");
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let (track, mut writer) = capture.add_events(&unknown(), TrackHints::default()).expect("a track");
    writer.push(Tick(10), Tick(10), 0, &[1]).expect("written");
    drop(writer);
    captures.show_open(run, &[track], (captures.clock().key(), Tick(0))).expect("shown");
    let track = TrackRef { run, track };
    for span in [None, Some((0, 100))] {
        let given = Read::of(&captures, &items(track, span), &describers());
        assert_eq!(given.column("Start").values, ValuesOwned::I64(vec![10]));
        assert_eq!(given.fact("Stretches not recorded"), Some(&ScalarOwned::Int(0)), "{span:?}");
    }
    capture.close().expect("closed");
}

/// The items of a track that an older run fills over the first 30 ns and a newer one from there to 60 ns, each run with
/// its own type of items.
fn two_runs(older: (&EventsTrack<'_>, Vec<u8>), newer: (&EventsTrack<'_>, Vec<u8>)) -> Read {
    let captures = Captures::in_memory(SessionClock::new([5; 16], Tick(0))).expect("a store in memory");
    let captures = carrying_frames(captures);
    let mut track = None;
    for (job, at, (shape, payload)) in [(1, 0, older), (2, 30, newer)] {
        let mut capture = captures.begin(job).expect("a run");
        let run = capture.id();
        let (id, mut writer) = capture.add_events(shape, TrackHints::default()).expect("a track");
        writer.push(Tick(at + 10), Tick(at + 20), 0, &payload).expect("written");
        drop(writer);
        capture.close().expect("closed");
        let during = TickSpan::new(Tick(at), Tick(at + 30)).expect("in order");
        captures.show_over(run, &[id], (captures.clock().key(), during)).expect("shown");
        let before = track.replace(TrackRef { run, track: id });
        assert!(before.is_none_or(|before| before.track == id), "both fill one track");
    }
    Read::of(&captures, &items(track.expect("a track"), None), &describers())
}

#[test]
fn an_item_is_read_by_the_definition_of_its_own_run() {
    let call = read(I2cOutcomeOwned::Done, vec![0x71]);
    // bytes that would decode as a transaction, of a type nobody knows
    let odd = EventsTrack { label: I2C_LABEL, spans: true, ..unknown() };
    let given = two_runs((&odd, call.clone()), (&calls(), call.clone()));
    assert_eq!(given.texts("chip"), [None, some("0x68")]);
    assert_eq!(given.bytes("Raw"), [Some(call), None]);
}

#[test]
fn fields_of_an_older_run_without_a_column_are_not_lost() {
    let id = CanId::Standard(U11::new(0x123).expect("11 bits"));
    let data = MaxLen::new(vec![1, 2]).expect("short");
    let received = RxFrameOwned {
        frame: FrameOwned { id, kind: FrameKind::Data, data },
        filter: None,
    };
    let frame = received.to_ww_bytes_owned().expect("a frame encodes");
    let shape = EventsTrack { label: I2C_LABEL, ..frame_track(&[]) };
    let given = two_runs((&shape, frame.clone()), (&calls(), read(I2cOutcomeOwned::Done, vec![0x71])));
    assert_eq!(given.bytes("Raw"), [Some(frame), None], "the columns are those of a transaction");
    assert!(given.texts("Text")[0].as_deref().is_some_and(|line| line.contains("123")), "its own line");
    assert!(given.fact("Fields of older recordings").is_some(), "{:?}", given.track.facts);
}

#[test]
fn the_clipboard_gets_a_line_an_item() {
    let (captures, track) = frames();
    let opened = open(&captures, &items(track, None), &origin(), &describers()).expect("opens");
    let text = text(opened, &clipboard()).expect("text");
    let mut lines = text.lines();
    assert!(lines.next().is_some_and(|names| names.starts_with("Start")), "{text:?}");
    assert_eq!(lines.count(), 2, "{text:?}");
}

#[test]
fn items_are_offered_for_a_track_of_items_and_a_series_is_refused() {
    let (captures, pin) = one_pin();
    let listed = offers(&Modules::built_in().expect("built in"), &captures, pin.track);
    let table = listed.iter().find(|offer| offer.kind == ExportKind::Items && offer.format.as_str() == BUILT_IN_CSV);
    assert_eq!(table.map(|offer| offer.off.is_none()), Some(true), "{listed:?}");
    let sound = Bench::new(1);
    refused(&sound.captures, &items(sound.track, None));
}
