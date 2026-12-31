//! Charts of made tracks: what they read, where their marks lead, and what is refused.

mod frames;
mod lanes;
mod messages;
mod network;
mod radio;
mod spec;
mod timing;

use eventfull_core::ItemRef;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, Captures, EventsTrack, Tick, TrackHints};
use sw_chart_tracks::{Asked, Figure, Job, NoChart, Progress, Spec};
use sw_describe::Describers;
use sw_session_clock::SessionClock;
use ww_snapshots::Resolver;

/// The definitions of the item types, from the workspace's own dependencies.
static SNAPSHOTS: LazyLock<Resolver> = LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));

/// A run with one track, still written.
struct Made {
    captures: Captures,
    capture: Capture,
    track: TrackId,
    writer: EventsWriter,
}

impl Made {
    /// A run with a track of `shape`.
    fn new(shape: &EventsTrack<'_>) -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let captures = sw_can::carrying_frames(captures);
        let mut capture = captures.begin(1).expect("a run");
        let (track, writer) = capture.add_events(shape, TrackHints::default()).expect("a track");
        Self { captures, capture, track, writer }
    }

    /// Adds items as `[start, end]` in microseconds and bytes, and seals them.
    fn push(&mut self, items: impl IntoIterator<Item = ([i64; 2], Vec<u8>)>) {
        for ([start, end], payload) in items {
            self.writer.push(Tick(start * 1_000), Tick(end * 1_000), 0, &payload).expect("the item is written");
        }
        self.writer.seal().expect("what was written is final");
    }

    fn run(&self) -> RunId {
        self.capture.id()
    }

    fn track(&self) -> TrackRef {
        TrackRef { run: self.run(), track: self.track }
    }

    fn item(&self, ordinal: u64) -> ItemRef {
        ItemRef { run: self.run(), track: self.track, ordinal }
    }

    fn job(&self, spec: Spec) -> Result<Job, NoChart> {
        job(&self.captures, spec)
    }

    fn figure(&self, spec: Spec) -> Result<Figure, NoChart> {
        self.job(spec)?.run(&Progress::default())
    }
}

/// The job of `spec` on the tracks of `captures`.
fn job(captures: &Captures, spec: Spec) -> Result<Job, NoChart> {
    let mut describers = Describers::default();
    describers.register(Arc::new(sw_can::FrameDescriber));
    describers.register(Arc::new(sw_i2c::CallDescriber));
    describers.register(Arc::new(sw_uart::ChunkDescriber));
    let asked = Asked {
        captures: captures.clone(),
        spec,
        describers: Arc::new(describers),
        snapshots: Some(&SNAPSHOTS),
    };
    Job::new(asked)
}

/// The items each row of the layer called `name` in pane `pane` leads to, for the first such layer that has rows.
fn led(figure: &Figure, (pane, name): (usize, &str)) -> Vec<Vec<u64>> {
    let layers = &figure.chart.panes[pane].layers;
    let rows = |layer: usize| (0..layers[layer].mark.rows()).map(move |row| figure.items([pane, layer], row));
    let named = (0..layers.len()).filter(|layer| layers[*layer].name == name && layers[*layer].mark.rows() > 0);
    named.flat_map(rows).map(|items| items.iter().map(|item| item.ordinal).collect()).collect()
}
