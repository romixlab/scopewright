//! A camera made up in memory, stored as eventfull stores a real one: its pictures are no pictures, their order, times and
//! sizes are as an encoder makes them.

use crate::Frames;
use core::ops::Range;
use eventfull_core::{
    FrameType, PACKET_PADDING, PACKET_PATH, PacketOwned, Ratio32, StreamKind, StreamMediaOwned, StreamParamsOwned, StreamSetupOwned,
    VideoParamsOwned,
};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::{Capture, Captures, ClockPlace, EventsTrack, Tick, Ticks, TrackHints};
use sw_reader::{TrackReader, TrackSource};
use sw_session_clock::SessionClock;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

/// How long a frame of a made-up camera is on: 30 frames a second.
pub const FRAME: Ticks = Ticks(33_333_333);
/// What its lane is called.
pub const LABEL: &str = "bench camera";
/// Frames from one key to the next.
const GROUP: i64 = 30;
/// Frames from one reference to the next, where some show later than they are decoded.
const REFERENCES_APART: i64 = 3;
/// More late items than any test has.
const LATE_MAX: usize = 100;

/// A camera to record.
#[derive(Clone, Debug)]
pub struct Camera {
    frames: i64,
    begins: Tick,
    is_reordered: bool,
    lost: Range<i64>,
    late_by: Ticks,
}

impl Camera {
    /// A camera of `frames` frames, each shown as it is decoded, the first at the start of the session.
    pub fn of_frames(frames: i64) -> Self {
        Self {
            frames,
            begins: Tick(0),
            is_reordered: false,
            lost: 0..0,
            late_by: Ticks(0),
        }
    }

    /// Two of three pictures predicted from a later one too, which is decoded before them.
    #[must_use]
    pub fn reordered(self) -> Self {
        Self { is_reordered: true, ..self }
    }

    /// The frames `lost`, counted from 0, did not arrive.
    #[must_use]
    pub fn without(self, lost: Range<i64>) -> Self {
        Self { lost, ..self }
    }

    /// Every second frame comes `ticks` late.
    #[must_use]
    pub fn late_by(self, ticks: Ticks) -> Self {
        Self { late_by: ticks, ..self }
    }

    /// The first packet is decoded at `begins`.
    #[must_use]
    pub fn from(self, begins: Tick) -> Self {
        Self { begins, ..self }
    }

    /// When the first frame shows.
    pub fn start(&self) -> Tick {
        // a frame predicted from a later one shows a frame time after that one is decoded
        Tick(self.begins.0 + if self.is_reordered { FRAME.0 } else { 0 })
    }

    /// Writes it as run `nonce` of `captures`, ends that run and puts it on the timeline, as a recording is.
    ///
    /// # Panics
    ///
    /// When the store does not take it.
    pub fn record(&self, captures: &Captures, nonce: u64) -> TrackRef {
        let mut capture = captures.begin(nonce).expect("a run");
        let track = TrackRef { run: capture.id(), track: self.write(&mut capture) };
        capture.close().expect("the run closed");
        captures.show(track.run).expect("the run shown");
        track
    }

    fn write(&self, capture: &mut Capture) -> TrackId {
        let shape = EventsTrack {
            label: LABEL,
            dimensions: &[],
            item_crate: eventfull_core::crate_version(),
            item_path: PACKET_PATH,
            item_wire: eventfull_core::WIRE_WITHOUT_BLOBS,
            spans: true,
        };
        let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
        let mut group = 0;
        let arrived = self.decoded().into_iter().enumerate().filter(|(_, number)| !self.lost.contains(number));
        for (item, (place, number)) in (0_u64..).zip(arrived) {
            if number % GROUP == 0 {
                group = item;
            }
            let late = if number % 2 == 1 { self.late_by.0 } else { 0 };
            let shown = Tick(self.start().0 + number * FRAME.0 + late);
            let start = if self.is_reordered {
                Tick(self.begins.0 + place as i64 * FRAME.0)
            } else {
                shown
            };
            let bytes = self.packet((item, group), number, shown).to_ww_bytes_owned().expect("the packet encodes");
            writer.push(start, Tick(start.0 + FRAME.0), 0, &bytes).expect("the packet written");
        }
        writer.seal().expect("what was written is final");
        track
    }

    /// The numbers of the frames, from 0, in the order they are decoded.
    fn decoded(&self) -> Vec<i64> {
        if !self.is_reordered {
            return (0..self.frames).collect();
        }
        let mut order = Vec::new();
        for start in (0..self.frames).step_by(GROUP as usize) {
            let end = (start + GROUP).min(self.frames);
            order.push(start);
            let mut before = start;
            while before + 1 < end {
                let reference = (before + REFERENCES_APART).min(end - 1);
                order.push(reference);
                order.extend(before + 1..reference);
                before = reference;
            }
        }
        order
    }

    /// The packet `item` of the group that began at packet `group`: the frame `number`, which shows at `shown`.
    fn packet(&self, (item, group): (u64, u64), number: i64, shown: Tick) -> PacketOwned {
        let in_group = number % GROUP;
        let (frame_type, bytes) = match in_group {
            0 => (FrameType::Idr, 2_400),
            _ if self.is_reordered && in_group % REFERENCES_APART != 0 => (FrameType::B, 150),
            _ => (FrameType::P, 600),
        };
        let mut padded = vec![0x5a; bytes];
        padded.resize(bytes + PACKET_PADDING, 0);
        PacketOwned {
            pts: Some(shown.0),
            dts: None,
            duration: FRAME.0,
            frame: Some(shown),
            frame_type,
            keyframe: frame_type == FrameType::Idr,
            group: Some(group),
            setup_item: 0,
            setup: (item == 0).then(|| self.setup()),
            side_data: Vec::new(),
            padded,
        }
    }

    fn setup(&self) -> StreamSetupOwned {
        StreamSetupOwned {
            origin_ns: 0,
            params: StreamParamsOwned {
                index: 0,
                kind: StreamKind::Video,
                codec: "h264".into(),
                codec_tag: 0,
                time_base: Ratio32 { num: 1, den: 1_000_000_000 },
                extradata: vec![0, 0, 0, 1],
                bit_rate: 0,
                bits_per_coded_sample: 0,
                bits_per_raw_sample: 8,
                profile: 100,
                level: 30,
                side_data: Vec::new(),
                media: StreamMediaOwned::Video(VideoParamsOwned {
                    width: 640,
                    height: 480,
                    format: Some("yuv420p".into()),
                    sample_aspect: Ratio32 { num: 1, den: 1 },
                    frame_rate: Some(Ratio32 { num: 30, den: 1 }),
                    field_order: 1,
                    color_range: 1,
                    color_primaries: 1,
                    color_trc: 1,
                    color_space: 1,
                    chroma_location: 1,
                    video_delay: if self.is_reordered { 2 } else { 0 },
                }),
            },
        }
    }
}

/// A store in memory.
///
/// # Panics
///
/// When it is not made.
pub fn store() -> Captures {
    Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory")
}

/// Reads the frames of `camera` with `read`.
///
/// # Panics
///
/// When the store does not take it or does not read it.
pub fn reading(camera: &Camera, read: impl FnOnce(&Frames<'_, '_>)) {
    let captures = store();
    let mut capture = captures.begin(1).expect("a run");
    let track = camera.write(&mut capture);
    let source = TrackSource::Written { run: capture.snapshot(), cache: captures.store().cache().clone() };
    let reader = TrackReader::open(&source, track, ClockPlace::SESSION, LATE_MAX)
        .expect("readable")
        .expect("the run has it");
    let frames = Frames::of(&reader, ClockPlace::SESSION).expect("readable").expect("a camera");
    read(&frames);
}
