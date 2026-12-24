//! The frames of CAN buses as a format is given them: every bus in one log, merged by time (CAN-3).

use crate::{clipboard, origin, refused};
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_can::{BUS_DIMENSION, carrying_frames, frame_track};
use sw_capture::{Captures, SessionClock, Tick, TrackHints};
use sw_describe::Describers;
use sw_export::api::{CanFramesOwned, DataOwned, ShapeOwned};
use sw_export::{Opened, open, text};
use sw_session_api::{ExportWhatOwned, FramesExportOwned};
use ww_api::prelude::{MaxLen, U4, U11, U29};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::Nanos;

/// A session with two buses whose frames alternate, and their tracks: a frame of each shape a log has to tell, standard,
/// extended, remote, and FD with both flags.
fn two_buses() -> (Captures, [TrackRef; 2]) {
    let captures = Captures::in_memory(SessionClock::new([4; 16], Tick(0))).expect("a store in memory");
    let captures = carrying_frames(captures);
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let standard = CanId::Standard(U11::new(0x123).expect("11 bits"));
    let extended = CanId::Extended(U29::new(0x18FF_0001).expect("29 bits"));
    let mut bus = |name: &str, frames: &[(i64, CanId, FrameKind, u8)]| {
        let dimensions = [(BUS_DIMENSION, name)];
        let (track, mut writer) = capture.add_events(&frame_track(&dimensions), TrackHints::default()).expect("a track");
        for (at, id, kind, len) in frames {
            let data = MaxLen::new((0..*len).collect()).expect("at most 64 bytes");
            let frame = FrameOwned { id: *id, kind: *kind, data };
            let bytes = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("a frame encodes");
            writer.push(Tick(*at), Tick(at + 100_000), 0, &bytes).expect("written");
        }
        TrackRef { run, track }
    };
    let remote = FrameKind::Remote { len: U4::new(8).expect("4 bits") };
    let first = bus("can0", &[(1_000_000, standard, FrameKind::Data, 3), (3_000_000, standard, remote, 0)]);
    let fd = FrameKind::Fd { brs: true, esi: true };
    let second = bus("can1", &[(2_000_000, extended, FrameKind::Data, 8), (4_000_000, extended, fd, 12)]);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, [first, second])
}

/// The export of the frames of `tracks`.
fn frames(tracks: &[TrackRef], span: Option<TimeRange>) -> ExportWhatOwned {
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
