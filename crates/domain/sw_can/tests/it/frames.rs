//! What a format of logs is given: the frames of some buses, merged by time.

use core::ops::ControlFlow;
use eventfull_export_base::{ExportError, FormatInfo, Loss, Output, TimeBase, Uses};
use exact_units::Ratio64;
use std::io::Write as _;
use sw_can::log::{Frame, FrameFormat, FrameWriter, Frames, LogHead, LogOrigin, export_frames, is_frames};
use sw_can::{BUS_DIMENSION, carrying_frames, frame_track, id_text};
use sw_capture::{Capture, Captures, SessionClock, Tick, TickSpan, TrackHints, TrackId};
use ww_api::prelude::{MaxLen, U4, U11, U29};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};

/// A session in memory whose runs carry the definition of a frame.
pub fn session() -> Captures {
    carrying_frames(Captures::in_memory(SessionClock::new([4; 16], Tick(0))).expect("a store in memory"))
}

/// A frame of each shape a log has to tell: standard, extended, remote, and FD with both flags.
pub fn every_shape() -> [FrameOwned; 4] {
    let standard = CanId::Standard(U11::new(0x123).expect("11 bits"));
    let extended = CanId::Extended(U29::new(0x18FF_0001).expect("29 bits"));
    let frame = |id, kind, data: Vec<u8>| FrameOwned { id, kind, data: MaxLen::new(data).expect("at most 64 bytes") };
    [
        frame(standard, FrameKind::Data, vec![1, 2, 0xAB]),
        frame(extended, FrameKind::Data, (0..8).collect()),
        frame(standard, FrameKind::Remote { len: U4::new(8).expect("4 bits") }, Vec::new()),
        frame(extended, FrameKind::Fd { brs: true, esi: true }, (0..12).collect()),
    ]
}

/// Writes `frames`, each at its tick and 100 µs long, onto the track of the bus called `name`.
pub fn bus(run: &mut Capture, name: &str, frames: &[(i64, FrameOwned)]) -> TrackId {
    let dimensions = [(BUS_DIMENSION, name)];
    let (id, mut writer) = run.add_events(&frame_track(&dimensions), TrackHints::default()).expect("a track");
    for (at, frame) in frames {
        let bytes = RxFrameOwned { frame: frame.clone(), filter: None }.to_ww_bytes_owned().expect("a frame encodes");
        writer.push(Tick(*at), Tick(at + 100_000), 0, &bytes).expect("written");
    }
    id
}

/// What a caller says of a log of the buses `names`, on a clock of 1 GHz.
pub fn origin(names: &[&str]) -> LogOrigin {
    LogOrigin {
        title: "Buses".to_owned(),
        buses: names.iter().map(|name| (*name).to_owned()).collect(),
        time: TimeBase {
            rate: Ratio64::int(1_000_000_000).expect("1 GHz"),
            start: Tick(0),
            wall_zero: None,
        },
        facts: Vec::new(),
    }
}

/// A format that writes a line per frame.
struct Lines;

static LINES: FormatInfo = FormatInfo {
    id: "lines",
    label: "Lines",
    about: "A line per frame.",
    extension: "txt",
    uses: Uses::NONE,
};

impl FrameFormat for Lines {
    fn info(&self) -> &'static FormatInfo {
        &LINES
    }

    fn losses(&self, _head: &LogHead) -> Vec<Loss> {
        Vec::new()
    }

    fn begin<'a>(&self, head: &'a LogHead, out: Box<dyn Output + 'a>) -> Result<Box<dyn FrameWriter + 'a>, ExportError> {
        Ok(Box::new(LinesWriter { head, out }))
    }
}

struct LinesWriter<'a> {
    head: &'a LogHead,
    out: Box<dyn Output + 'a>,
}

impl FrameWriter for LinesWriter<'_> {
    fn frame(&mut self, frame: &Frame) -> Result<(), ExportError> {
        let bus = self.head.buses.get(frame.bus).map_or("?", String::as_str);
        let sent = &frame.received.frame;
        writeln!(self.out, "{} {bus} {} {}", frame.span.start().0, id_text(sent.id), sent.data.len()).map_err(ExportError::Write)
    }

    fn finish(mut self: Box<Self>) -> Result<(), ExportError> {
        self.out.flush().map_err(ExportError::Write)
    }
}

/// A session with two buses whose frames alternate, and their tracks.
fn two_buses() -> (Captures, [TrackId; 2]) {
    let captures = session();
    let mut run = captures.begin(1).expect("a run");
    let id = run.id();
    let [standard, extended, remote, fd] = every_shape();
    let first = bus(&mut run, "can0", &[(1_000_000, standard), (3_000_000, remote)]);
    let second = bus(&mut run, "can1", &[(2_000_000, extended), (4_000_000, fd)]);
    run.close().expect("closed");
    captures.show(id).expect("shown");
    (captures, [first, second])
}

#[test]
fn the_frames_of_two_buses_merge_by_time() {
    let (captures, tracks) = two_buses();
    let [first, _] = tracks;
    let def = captures.lane_def(first).expect("read").expect("a lane");
    assert!(is_frames(&def), "{def:?}");
    let mut frames = Frames::open(&captures, &tracks, None, origin(&["can0", "can1"])).expect("opens");
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("buses.txt");
    export_frames(&mut frames, &Lines, &path, &|_| ControlFlow::Continue(())).expect("written");
    let written = std::fs::read_to_string(&path).expect("text");
    let expected = "1000000 can0 0x123 3\n2000000 can1 0x18FF0001 8\n3000000 can0 0x123 0\n4000000 can1 0x18FF0001 12\n";
    assert_eq!(written, expected);
}

#[test]
fn a_span_takes_the_frames_that_reach_into_it() {
    let (captures, tracks) = two_buses();
    let span = TickSpan::new(Tick(2_050_000), Tick(3_500_000)).expect("in order");
    let mut frames = Frames::open(&captures, &tracks, Some(span), origin(&["can0", "can1"])).expect("opens");
    let next = || frames.next_frame().expect("read");
    let given: Vec<_> = core::iter::from_fn(next).map(|frame| (frame.bus, frame.span.start().0)).collect();
    assert_eq!(given, [(1, 2_000_000), (0, 3_000_000)]);
}

#[test]
fn a_stopped_log_leaves_no_file() {
    let (captures, tracks) = two_buses();
    let mut frames = Frames::open(&captures, &tracks, None, origin(&["can0", "can1"])).expect("opens");
    let dir = tempfile::tempdir().expect("a scratch folder");
    let ended = export_frames(&mut frames, &Lines, &dir.path().join("stopped.txt"), &|_| ControlFlow::Break(()));
    assert!(matches!(ended, Err(ExportError::Stopped)), "{ended:?}");
    assert_eq!(std::fs::read_dir(dir.path()).expect("the folder").count(), 0);
}
