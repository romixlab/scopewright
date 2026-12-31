//! The frames of CAN buses as a format is given them: every bus in one log, merged by time (CAN-3).

use crate::{clipboard, origin, refused};
use sw_api_types::{SessionTime, TimeRange, TrackId, TrackRef};
use sw_can::{BUS_DIMENSION, carrying_frames, frame_track};
use sw_capture::{Capture, Captures, Tick, TickSpan, TrackHints};
use sw_describe::Describers;
use sw_export::api::{CanFramesOwned, DataOwned, ScalarOwned, ShapeOwned};
use sw_export::{Opened, open, text};
use sw_exports_api::{ExportWhatOwned, FramesExportOwned};
use sw_session_clock::SessionClock;
use wire_weaver::shrink_wrap::UNib32;
use ww_api::prelude::{MaxLen, U4, U11, U29};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FilterIndex, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::Nanos;

/// How long each frame lasts, in ticks.
const LASTS: i64 = 100_000;

/// A session without a run.
fn session() -> Captures {
    let captures = Captures::in_memory(SessionClock::new([4; 16], Tick(0))).expect("a store in memory");
    carrying_frames(captures)
}

/// The losses of `opened`, without the one of every frame here: how long it took.
fn losses(opened: &Opened) -> Vec<String> {
    let mut losses: Vec<_> = opened.source().losses().into_iter().map(|loss| loss.text).collect();
    let all = losses.len();
    losses.retain(|text| !text.contains("how long it took"));
    assert_eq!(losses.len() + 1, all, "the ends of the frames are told once: {losses:?}");
    losses
}

/// Writes `frames` of the bus called `name` onto a track of `run`: when, the identifier, the kind and how many bytes.
fn bus(run: &mut Capture, name: &str, frames: &[(i64, CanId, FrameKind, u8)]) -> TrackId {
    let dimensions = [(BUS_DIMENSION, name)];
    let (track, mut writer) = run.add_events(&frame_track(&dimensions), TrackHints::default()).expect("a track");
    for (at, id, kind, len) in frames {
        let data = MaxLen::new((0..*len).collect()).expect("at most 64 bytes");
        let frame = FrameOwned { id: *id, kind: *kind, data };
        let bytes = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("a frame encodes");
        writer.push(Tick(*at), Tick(at + LASTS), 0, &bytes).expect("written");
    }
    track
}

/// The standard identifier 0x123.
fn standard() -> CanId {
    CanId::Standard(U11::new(0x123).expect("11 bits"))
}

/// A session with two buses whose frames alternate, and their tracks: a frame of each shape a log has to tell, standard,
/// extended, remote, and FD with both flags.
pub fn two_buses() -> (Captures, [TrackRef; 2]) {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let extended = CanId::Extended(U29::new(0x18FF_0001).expect("29 bits"));
    let remote = FrameKind::Remote { len: U4::new(8).expect("4 bits") };
    let received = [(1_000_000, standard(), FrameKind::Data, 3), (3_000_000, standard(), remote, 0)];
    let first = bus(&mut capture, "can0", &received);
    let fd = FrameKind::Fd { brs: true, esi: true };
    let received = [(2_000_000, extended, FrameKind::Data, 8), (4_000_000, extended, fd, 12)];
    let second = bus(&mut capture, "can1", &received);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, [first, second].map(|track| TrackRef { run, track }))
}

/// The export of the frames of `tracks`.
pub fn frames(tracks: &[TrackRef], span: Option<TimeRange>) -> ExportWhatOwned {
    let tracks = MaxLen::new(tracks.to_vec()).expect("a few tracks");
    ExportWhatOwned::Frames(FramesExportOwned { tracks, span })
}

/// Every frame of `opened`, in the one block a few of them make.
fn all(mut opened: Opened) -> CanFramesOwned {
    let Some(DataOwned::CanFrames(block)) = opened.source_mut().next().expect("read") else {
        panic!("frames")
    };
    assert_eq!(opened.source_mut().next().expect("read"), None);
    block
}

#[test]
fn the_frames_of_two_buses_merge_by_time() {
    let (captures, tracks) = two_buses();
    let opened = open(&captures, &frames(&tracks, None), &origin(), &Describers::default()).expect("opens");
    let ShapeOwned::CanFrames { buses, .. } = &opened.source().track().shape else {
        panic!("frames")
    };
    assert_eq!(buses, &["can0", "can1"]);
    let given = all(opened);
    assert_eq!(given.ticks, [1_000_000, 2_000_000, 3_000_000, 4_000_000]);
    assert_eq!(given.buses, [0, 1, 0, 1]);
    assert_eq!(given.ids, [0x123, 0x18FF_0001, 0x123, 0x18FF_0001]);
    assert_eq!(given.lens, [3, 8, 8, 12], "a remote frame asks for 8");
    assert_eq!(given.ends, [3, 11, 11, 23]);
    let flags: Vec<_> = given.flags.iter().map(|f| (f.extended, f.remote, f.fd, f.rate_switch, f.error_state)).collect();
    let expected = [
        (false, false, false, false, false),
        (true, false, false, false, false),
        (false, true, false, false, false),
        (true, false, true, true, true),
    ];
    assert_eq!(flags, expected);
}

#[test]
fn a_span_takes_the_frames_that_reach_into_it() {
    let (captures, tracks) = two_buses();
    let at = |ns: i64| SessionTime::new(Nanos::new(ns));
    let span = TimeRange::new(at(2_050_000), at(3_500_000)).expect("in order");
    let given = all(open(&captures, &frames(&tracks, Some(span)), &origin(), &Describers::default()).expect("opens"));
    assert_eq!((given.ticks, given.buses), (vec![2_000_000, 3_000_000], vec![1, 0]));
}

/// A session with a run of one frame over each of `windows`, in milliseconds, and the bus.
fn windows(windows: &[(i64, i64)]) -> (Captures, TrackRef) {
    const MS: i64 = 1_000_000;
    let captures = session();
    let mut last = None;
    for (job, (start, end)) in (1..).zip(windows) {
        let mut capture = captures.begin(job).expect("a run");
        let run = capture.id();
        let track = bus(&mut capture, "can0", &[(start * MS, standard(), FrameKind::Data, 1)]);
        capture.close().expect("closed");
        let during = TickSpan::new(Tick(start * MS), Tick(end * MS)).expect("in order");
        captures.show_over(run, &[track], (captures.clock().key(), during)).expect("shown");
        last = Some(TrackRef { run, track });
    }
    (captures, last.expect("a window"))
}

/// The facts of `opened` that tell what was not recorded.
fn not_recorded(opened: &Opened) -> Vec<(&str, &ScalarOwned)> {
    let facts = opened.source().track().facts.iter().map(|fact| (fact.name.as_str(), &fact.value));
    facts.filter(|(name, _)| name.contains("recorded")).collect()
}

#[test]
fn a_stretch_not_recorded_is_a_fact_and_a_loss() {
    let (captures, track) = windows(&[(1, 3), (10, 12)]);
    let opened = open(&captures, &frames(&[track], None), &origin(), &Describers::default()).expect("opens");
    let expected = [
        ("Not recorded on can0 from", &ScalarOwned::Time(3_000_000)),
        ("Not recorded on can0 to", &ScalarOwned::Time(10_000_000)),
    ];
    assert_eq!(not_recorded(&opened), expected);
    let losses = losses(&opened);
    assert!(losses.len() == 1 && losses[0].contains("not recorded"), "{losses:?}");
    assert_eq!(all(opened).ticks, [1_000_000, 10_000_000]);
}

#[test]
fn a_bus_recorded_over_the_whole_span_has_no_such_fact() {
    let (captures, track) = windows(&[(1, 12)]);
    let opened = open(&captures, &frames(&[track], None), &origin(), &Describers::default()).expect("opens");
    assert_eq!((not_recorded(&opened), losses(&opened)), (vec![], vec![]));
}

#[test]
fn stretches_past_the_limit_are_counted() {
    let every: Vec<(i64, i64)> = (0..104).map(|n| (n * 10, n * 10 + 5)).collect();
    let (captures, track) = windows(&every);
    let opened = open(&captures, &frames(&[track], None), &origin(), &Describers::default()).expect("opens");
    let facts = not_recorded(&opened);
    assert_eq!(facts.len(), 201, "two of each of 100, and the count");
    assert_eq!(facts.last(), Some(&("More stretches not recorded", &ScalarOwned::Int(3))));
}

#[test]
fn a_length_code_above_8_is_8_bytes_and_told() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let code = U4::new(12).expect("4 bits");
    let received = [
        (1_000_000, standard(), FrameKind::DataLongDlc { dlc: code }, 8),
        (2_000_000, standard(), FrameKind::Remote { len: code }, 0),
    ];
    let track = bus(&mut capture, "can0", &received);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let opened = open(&captures, &frames(&[TrackRef { run, track }], None), &origin(), &Describers::default()).expect("opens");
    let losses = losses(&opened);
    assert!(losses.iter().any(|text| text.contains("9 to 15")), "{losses:?}");
    assert_eq!(all(opened).lens, [8, 8]);
}

#[test]
fn the_filter_that_let_a_frame_in_is_told_as_lost() {
    let captures = session();
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let dimensions = [(BUS_DIMENSION, "can0")];
    let (track, mut writer) = capture.add_events(&frame_track(&dimensions), TrackHints::default()).expect("a track");
    let frame = FrameOwned {
        id: standard(),
        kind: FrameKind::Data,
        data: MaxLen::new(vec![1]).expect("one byte"),
    };
    let filter = Some(FilterIndex::try_new(UNib32(1)).expect("a filter's index"));
    let bytes = RxFrameOwned { frame, filter }.to_ww_bytes_owned().expect("a frame encodes");
    writer.push(Tick(1_000_000), Tick(1_000_000 + LASTS), 0, &bytes).expect("written");
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    let opened = open(&captures, &frames(&[TrackRef { run, track }], None), &origin(), &Describers::default()).expect("opens");
    let losses = losses(&opened);
    assert!(losses.len() == 1 && losses[0].contains("Which filter"), "{losses:?}");
}

#[test]
fn a_table_of_frames_has_a_row_each() {
    let (captures, tracks) = two_buses();
    let opened = open(&captures, &frames(&tracks, None), &origin(), &Describers::default()).expect("opens");
    let text = text(opened, &clipboard()).expect("text");
    let rows: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(rows.len(), 4, "{text:?}");
    assert!(rows[0].contains("\tcan0\t") && rows[0].contains("000102"), "{text:?}");
    assert!(rows[1].contains("\tcan1\t"), "{text:?}");
}

#[test]
fn tracks_of_another_kind_and_none_are_refused() {
    let (captures, _) = two_buses();
    refused(&captures, &frames(&[], None));
    let (captures, pin) = crate::levels::one_pin();
    refused(&captures, &frames(&[pin], None));
}
