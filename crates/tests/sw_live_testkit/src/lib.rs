//! A power meter's readings on a live track, pushed by a test with their times and gaps, for the tests of the small lanes
//! (REC-25, TL-379).

use std::sync::Arc;
use sw_capture::eventfull_store::{EventsWriter, LaneTrack};
use sw_capture::{Capture, Captures, Tick, TrackId};
use sw_device_capture::{DeviceSource, bundle_hash};
use sw_devices::device_streams;
use sw_fake_device::FakeMeter;
use sw_session_clock::SessionClock;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, encode};
use ww_si::Fixed;
use ww_si::prefix::Milli;
use ww_si::units::Ampere;

/// The role of the meter.
pub const ROLE: &str = "meter0";
/// The property on the track: a current.
pub const CURRENT: &str = "rail[0].current";
/// The nonce of the run the track lies in.
const RUN: u64 = 1;

/// A live track of the current a fake meter measures.
pub struct LiveMeter {
    captures: Captures,
    capture: Capture,
    track: TrackId,
    writer: EventsWriter,
}

impl LiveMeter {
    /// The track, empty, in a store of its own with 256 MiB, on a clock that starts at zero.
    ///
    /// # Panics
    ///
    /// When the store refuses it, which fails the test.
    pub fn new() -> Self {
        Self::on(&Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory"))
    }

    /// The track, empty, in the store `captures`, such as that of an app's live values.
    ///
    /// # Panics
    ///
    /// When the store refuses it, which fails the test.
    pub fn on(captures: &Captures) -> Self {
        let mut capture = captures.begin(RUN).expect("a run");
        let (track, writer) = capture.add_device(&current()).expect("the meter's current is a track");
        Self { captures: captures.clone(), capture, track, writer }
    }

    /// The store.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// The track in its run, as a lane reads it.
    pub fn track(&self) -> LaneTrack {
        LaneTrack::of(self.track).pinned(self.capture.id())
    }

    /// Writes that the meter measured `current` at `at`.
    ///
    /// # Panics
    ///
    /// When the track refuses it, such as one before the reading before it.
    pub fn push(&mut self, at: Tick, current: Fixed<Ampere, Milli, i32>) {
        let bytes = encode(&current).expect("a number encodes");
        self.writer.push(at, at, 0, &bytes).expect("the track takes a later reading");
    }

    /// Writes that nothing is known from the last reading up to `to`, as while the link was down.
    ///
    /// # Panics
    ///
    /// When the track refuses it, or has no reading yet.
    pub fn gap(&mut self, to: Tick) {
        let gap = self.writer.gap(to).expect("the track takes a gap");
        assert!(gap.is_some(), "a gap follows a reading and ends later");
    }
}

impl Default for LiveMeter {
    fn default() -> Self {
        Self::new()
    }
}

/// The current of the fake meter's first rail, as a recording finds it.
fn current() -> DeviceSource {
    let meter = FakeMeter::new();
    let api = meter.api().expect("the fake describes itself");
    let found = futures_lite::future::block_on(device_streams(&meter, &CallContext::local())).expect("the fake lists its streams");
    let stream = found.streams.into_iter().find(|stream| stream.name == CURRENT).expect("the fake has a current");
    let bytes = wire_weaver::shrink_wrap::SerializeShrinkWrapOwned::to_ww_bytes_owned(&*api).expect("the API encodes");
    DeviceSource {
        role: ROLE.to_owned(),
        api: Arc::clone(&api),
        hash: bundle_hash(&bytes),
        stream,
        extent: None,
        module: None,
        origin: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{LiveMeter, Tick};
    use wire_weaver::by_path::decode;
    use ww_si::Fixed;
    use ww_si::prefix::Milli;
    use ww_si::units::Ampere;

    #[test]
    fn the_readings_and_the_gap_are_on_the_track() {
        let mut meter = LiveMeter::new();
        let readings = [(10, 480), (20, -120), (90, 500)].map(|(at, current)| (Tick(at), Fixed::<Ampere, Milli, i32>::new(current)));
        meter.push(readings[0].0, readings[0].1);
        meter.push(readings[1].0, readings[1].1);
        meter.gap(Tick(80));
        meter.push(readings[2].0, readings[2].1);

        let (lane, store) = (meter.track(), meter.captures().store());
        let run = lane.run.expect("the lane names its run");
        let snapshot = store.snapshot().expect("the store reads");
        let track = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&lane.track)).expect("the track is there");
        let read = track.items(None, store.cache()).expect("the track reads");
        let items: Vec<_> = read
            .items
            .iter()
            .map(|item| (Tick(item.start), decode(&item.payload).expect("a current")))
            .collect();
        assert_eq!(items, readings, "each reading at its time, back flow with its sign");
        let gaps: Vec<_> = store.gaps(run, lane.track).into_iter().map(|gap| (gap.start(), gap.end())).collect();
        assert_eq!(gaps, [(Tick(21), Tick(80))], "from the tick after the last reading");
    }
}
