//! What a format of levels is given: the changes of some pins, merged by time, unknown where nothing tells them.

use core::ops::ControlFlow;
use eventfull_export_base::{ExportError, FormatInfo, Loss, Output, TimeBase, Uses};
use exact_units::Ratio64;
use std::io::Write as _;
use sw_capture::{Capture, Captures, EventsTrack, SessionClock, Tick, TickSpan, TrackHints, TrackId};
use sw_gpio::levels::{Change, LevelFormat, LevelWriter, Levels, LevelsHead, LevelsOrigin, Signal, SignalLevel, export_levels, is_levels};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent;
use ww_version::{FullVersion, Version, WireVersion};

use IoPinEvent::{FallingEdge, RisingEdge};

/// A session in memory.
pub fn session() -> Captures {
    Captures::in_memory(SessionClock::new([3; 16], Tick(0))).expect("a store in memory")
}

/// Writes `edges` of the pin called `name` onto a track of `run`.
pub fn pin(run: &mut Capture, name: &str, edges: &[(i64, IoPinEvent)]) -> TrackId {
    let track = EventsTrack {
        label: name,
        dimensions: &[("pin", name)],
        item_crate: FullVersion::new("ww_gpio", Version::new(0, 3, 0)),
        item_path: "IoPinEvent",
        item_wire: WireVersion::new(1, 0),
        spans: false,
    };
    let (id, mut writer) = run.add_events(&track, TrackHints::default()).expect("a track");
    for (at, edge) in edges {
        let bytes = edge.to_ww_bytes_owned().expect("an edge encodes");
        writer.push(Tick(*at), Tick(*at), 0, &bytes).expect("written");
    }
    id
}

/// What a caller says of the pins `names`, on a clock of 1 GHz.
pub fn origin(names: &[&str]) -> LevelsOrigin {
    LevelsOrigin {
        title: "Pins".to_owned(),
        signals: names.iter().map(|name| Signal { name: (*name).to_owned(), scope: "dut".to_owned() }).collect(),
        time: TimeBase {
            rate: Ratio64::int(1_000_000_000).expect("1 GHz"),
            start: Tick(0),
            wall_zero: None,
        },
        facts: Vec::new(),
    }
}

/// A span of the session's clock.
fn span(start: i64, end: i64) -> TickSpan {
    TickSpan::new(Tick(start), Tick(end)).expect("in order")
}

/// Every change `levels` gives, as signal, tick and level.
fn all(mut levels: Levels) -> Vec<(usize, i64, SignalLevel)> {
    let next = || levels.next_change().expect("read");
    core::iter::from_fn(next).map(|Change { signal, at, level }| (signal, at.0, level)).collect()
}

/// A format that writes a line per change.
struct Lines;

static LINES: FormatInfo = FormatInfo {
    id: "lines",
    label: "Lines",
    about: "A line per change.",
    extension: "txt",
    uses: Uses::NONE,
};

impl LevelFormat for Lines {
    fn info(&self) -> &'static FormatInfo {
        &LINES
    }

    fn losses(&self, _head: &LevelsHead) -> Vec<Loss> {
        Vec::new()
    }

    fn begin<'a>(&self, head: &'a LevelsHead, out: Box<dyn Output + 'a>) -> Result<Box<dyn LevelWriter + 'a>, ExportError> {
        Ok(Box::new(LinesWriter { head, out }))
    }
}

struct LinesWriter<'a> {
    head: &'a LevelsHead,
    out: Box<dyn Output + 'a>,
}

impl LevelWriter for LinesWriter<'_> {
    fn change(&mut self, change: Change) -> Result<(), ExportError> {
        let name = self.head.signals.get(change.signal).map_or("?", |signal| &signal.name);
        writeln!(self.out, "{} {name} {:?}", change.at.0, change.level).map_err(ExportError::Write)
    }

    fn finish(mut self: Box<Self>, end: Tick) -> Result<(), ExportError> {
        writeln!(self.out, "{} end", end.0).map_err(ExportError::Write)?;
        self.out.flush().map_err(ExportError::Write)
    }
}

#[test]
fn pins_merge_by_time_and_are_unknown_until_their_first_edge() {
    let captures = session();
    let mut run = captures.begin(1).expect("a run");
    let id = run.id();
    let a = pin(&mut run, "A", &[(10, RisingEdge), (30, FallingEdge)]);
    let b = pin(&mut run, "B", &[(10, FallingEdge), (20, RisingEdge), (25, RisingEdge)]);
    run.close().expect("closed");
    captures.show(id).expect("shown");
    let def = captures.lane_def(a).expect("read").expect("a lane");
    assert!(is_levels(&def), "{def:?}");

    let mut levels = Levels::open(&captures, &[a, b], Some(span(0, 100)), origin(&["A", "B"])).expect("opens");
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("pins.txt");
    export_levels(&mut levels, &Lines, &path, &|_| ControlFlow::Continue(())).expect("written");
    let written = std::fs::read_to_string(&path).expect("text");
    // The second rising edge of B changes nothing; what is after the last item of a closed run is not recorded.
    assert_eq!(written, "10 A High\n10 B Low\n20 B High\n26 B Unknown\n30 A Low\n31 A Unknown\n100 end\n");
}

#[test]
fn a_level_is_not_carried_over_what_was_not_recorded() {
    let captures = session();
    let mut track = TrackId(0);
    let runs = [
        (1, [(10, FallingEdge), (20, RisingEdge)], span(0, 30)),
        (2, [(50, RisingEdge), (60, FallingEdge)], span(45, 70)),
    ];
    for (job, edges, during) in runs {
        let mut run = captures.begin(job).expect("a run");
        let id = run.id();
        track = pin(&mut run, "A", &edges);
        run.close().expect("closed");
        captures.show_over(id, &[track], (captures.clock().key(), during)).expect("shown");
    }
    let levels = Levels::open(&captures, &[track], None, origin(&["A"])).expect("opens");
    use SignalLevel::{High, Low, Unknown};
    assert_eq!(all(levels), [(0, 10, Low), (0, 20, High), (0, 30, Unknown), (0, 50, High), (0, 60, Low)]);
}

#[test]
fn a_recording_that_goes_on_ends_at_its_last_edge() {
    let captures = session();
    let mut run = captures.begin(1).expect("a run");
    let id = run.id();
    let track = pin(&mut run, "A", &[(10, RisingEdge), (40, FallingEdge)]);
    captures.show_open(id, &[track], (captures.clock().key(), Tick(0))).expect("shown");
    let mut levels = Levels::open(&captures, &[track], None, origin(&["A"])).expect("opens");
    let dir = tempfile::tempdir().expect("a scratch folder");
    let path = dir.path().join("live.txt");
    export_levels(&mut levels, &Lines, &path, &|_| ControlFlow::Continue(())).expect("written");
    let written = std::fs::read_to_string(&path).expect("text");
    assert_eq!(written, "10 A High\n40 A Low\n40 A Unknown\n40 end\n");
    run.close().expect("closed");
}

#[test]
fn a_span_without_an_edge_has_no_change() {
    let captures = session();
    let mut run = captures.begin(1).expect("a run");
    let id = run.id();
    let track = pin(&mut run, "A", &[(10, RisingEdge), (90, FallingEdge)]);
    run.close().expect("closed");
    captures.show(id).expect("shown");
    let levels = Levels::open(&captures, &[track], Some(span(20, 80)), origin(&["A"])).expect("opens");
    assert_eq!(all(levels), []);
}
