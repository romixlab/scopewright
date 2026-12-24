//! The lanes of several tracks opened for one file: which tracks go, and the table a preview shows of them.

use sw_api_types::TrackRef;
use sw_can::{BUS_DIMENSION, carrying_frames, frame_track};
use sw_capture::{Captures, EventsTrack, SessionClock, Tick, TrackHints};
use sw_export::{OpenError, Options, Origin, check, format, offers, open, text};
use sw_session_api::{ExportKind, ExportRefused, ExportWhatOwned, FramesExportOwned, LevelsExportOwned};
use ww_api::prelude::{MaxLen, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_gpio::IoPinEvent;
use ww_version::{FullVersion, Version, WireVersion};

/// Where the exports of these tests are from.
fn origin() -> Origin {
    Origin { project: "Bench".to_owned(), file: None, app: "0.0.0".to_owned() }
}

/// A session with a frame on each of two buses and the edges of a pin.
fn session() -> (Captures, [TrackRef; 2], TrackRef) {
    let captures = carrying_frames(Captures::in_memory(SessionClock::new([5; 16], Tick(0))).expect("a store in memory"));
    let mut capture = captures.begin(1).expect("a run");
    let run = capture.id();
    let mut bus = |name: &str, at: i64| {
        let dimensions = [(BUS_DIMENSION, name)];
        let (track, mut writer) = capture.add_events(&frame_track(&dimensions), TrackHints::default()).expect("a track");
        let frame = FrameOwned {
            id: CanId::Standard(U11::new(0x123).expect("11 bits")),
            kind: FrameKind::Data,
            data: MaxLen::new(vec![1, 0xAB]).expect("a few bytes"),
        };
        let bytes = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("a frame encodes");
        writer.push(Tick(at), Tick(at + 100_000), 0, &bytes).expect("written");
        TrackRef { run, track }
    };
    let buses = [bus("Body", 2_000_000), bus("Drive", 1_000_000)];
    let track = EventsTrack {
        label: "NIRQ",
        dimensions: &[],
        item_crate: FullVersion::new("ww_gpio", Version::new(0, 3, 0)),
        item_path: "IoPinEvent",
        item_wire: WireVersion::new(1, 0),
        spans: false,
    };
    let (pin, mut writer) = capture.add_events(&track, TrackHints::default()).expect("a track");
    for (at, edge) in [(10, IoPinEvent::FallingEdge), (3_000_000, IoPinEvent::RisingEdge)] {
        writer
            .push(Tick(at), Tick(at), 0, &edge.to_ww_bytes_owned().expect("an edge encodes"))
            .expect("written");
    }
    drop(writer);
    capture.close().expect("closed");
    captures.show(run).expect("shown");
    (captures, buses, TrackRef { run, track: pin })
}

/// The export of the frames of `tracks`.
fn frames(tracks: &[TrackRef]) -> ExportWhatOwned {
    ExportWhatOwned::Frames(FramesExportOwned {
        tracks: MaxLen::new(tracks.to_vec()).expect("a few tracks"),
        span: None,
    })
}

/// The export of the levels of `tracks`.
fn levels(tracks: &[TrackRef]) -> ExportWhatOwned {
    ExportWhatOwned::Levels(LevelsExportOwned {
        tracks: MaxLen::new(tracks.to_vec()).expect("a few tracks"),
        span: None,
    })
}

/// The cells of `what`, a line per row, without the time.
fn cells(captures: &Captures, what: &ExportWhatOwned) -> Vec<String> {
    let opened = open(captures, what, &origin()).expect("opens");
    let text = text(opened, Options::default()).expect("text");
    text.lines().skip(1).map(|line| line.split_once('\t').expect("a time first").1.to_owned()).collect()
}

#[test]
fn buses_are_one_log_in_order_of_time() {
    let (captures, buses, _) = session();
    assert_eq!(cells(&captures, &frames(&buses)), ["Drive\t0x123\t01ab", "Body\t0x123\t01ab"]);
}

#[test]
fn a_pin_is_shown_as_its_changes() {
    let (captures, _, pin) = session();
    let rows = cells(&captures, &levels(&[pin]));
    assert_eq!(rows.get(..2), Some(&["NIRQ\tlow".to_owned(), "NIRQ\thigh".to_owned()][..]), "{rows:?}");
}

#[test]
fn tracks_of_another_kind_and_none_are_refused() {
    let (captures, buses, pin) = session();
    for what in [frames(&[]), frames(&[buses[0], pin]), levels(&[]), levels(&[buses[1]])] {
        let refused = open(&captures, &what, &origin()).err();
        assert!(matches!(refused, Some(OpenError::Refused(ExportRefused::WrongTrack))), "{what:?}: {refused:?}");
    }
}

#[test]
fn a_format_that_does_not_hold_the_data_is_refused_and_never_offered() {
    let (captures, buses, pin) = session();
    let csv = format("csv").expect("a format");
    let refused = check(&captures, &frames(&buses), csv).err();
    assert!(matches!(refused, Some(OpenError::Refused(ExportRefused::WrongFormat))), "{refused:?}");
    let listed = offers(&captures, pin.track);
    assert!(
        !listed.iter().any(|offer| offer.format.as_str() == "csv" && offer.kind == ExportKind::Levels),
        "{listed:?}"
    );
}
