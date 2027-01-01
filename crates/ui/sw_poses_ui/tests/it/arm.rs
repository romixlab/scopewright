//! The arm, its two devices and the view on it.

use crate::portrait::{PATIENCE, REST};
use core::num::{NonZeroU16, NonZeroU32};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_time::{ClockMap, MapSegment, Ratio64};
use futures_lite::future::block_on;
use std::time::Instant;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_api::sw_poses_api::{PoseSetOwned, Poses as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{CursorId, DataPathOwned, DataPlaceOwned, DataRefOwned, SessionTime, WidgetSourceOwned};
use sw_capture::{ClockKey, SeriesTrack, Tick, TrackHints};
use sw_panel_testkit::{Bench, Opened, texts, until};
use sw_poses::fixtures::{ARM, BRACKET_FILE, SHOWN_ARM_FILE};
use sw_poses_ui::ROBOT_VIEW;
use sw_session_clock::WALL_CLOCK;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Nanos};
use ww_tape::{Element, Magnitude};

pub(crate) const MILLISECOND: i64 = 1_000_000;
/// How far the clock of the device at the tip may be off.
const TIP_ERROR: Nanos<u64> = Nanos::new(250_000);
/// The base turns the shoulder; the tip moves the lift and the elbow, whose motor turns the other way, ten times for one turn.
const CRANE: &str = r#"pose-set model="files/models/crane/crane.urdf" {
    joint shoulder track="base/angle" unit=deg
    joint lift track="tip/height" unit=mm
    joint elbow track="tip/motor" unit=rev ratio=10.0 sign=-1 zero=(deg)5.0
}
"#;

pub(crate) type Window = Harness<'static, Opened>;

/// Records `tracks` of the device `role` as one run on `clock`, `rate` samples a second, and puts it on the timeline.
pub(crate) fn record(bench: &Bench, (nonce, clock): (u64, ClockKey), (role, rate): (&str, u32), tracks: &[(&str, Vec<f64>)]) {
    let mut capture = bench.commands.captures().begin_file(nonce, clock, None).expect("a run");
    for (path, samples) in tracks {
        let shape = SeriesTrack {
            label: path,
            dimensions: &[("bus", path), ("device", role)],
            channels: NonZeroU16::MIN,
            element: Element::F64,
            rate: NonZeroU32::new(rate).expect("not 0"),
            scale: Magnitude::ONE,
        };
        let (_, mut writer) = capture.add_series(&shape, Tick(0), TrackHints::default()).expect("a track");
        writer.push_samples(samples).expect("written");
    }
    let run = capture.id();
    capture.close().expect("closed");
    bench.commands.captures().show(run).expect("the run shown");
}

/// Ten samples: 0, `step`, twice `step` and so on.
fn ramp(step: f64) -> Vec<f64> {
    (0..10_u8).map(|sample| f64::from(sample) * step).collect()
}

/// Puts `text` into the project at `path`.
pub(crate) fn put(bench: &Bench, path: &str, text: &str) {
    let part = NewPartOwned {
        path: DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path")),
        at: Bytes::new(0),
        content: PartContentOwned::Bytes(MaxLen::new(text.as_bytes().to_vec()).expect("one part")),
        is_last: true,
        replace: false,
        whole: Some(Bytes::new(text.len() as u64)),
    };
    block_on(bench.commands.clone().served().data().put_file(&CallContext::local(), part)).expect("put in");
}

/// A project with the arm. Its base began at 10 s and tells the shoulder each second, 10 degrees more each time; its tip began at
/// 11.5 s and tells twice a second, the lift 100 mm and the motor a turn more.
fn with_arm() -> Bench {
    with_arm_in(Bench::start())
}

/// The same in the session of `bench`.
fn with_arm_in(bench: Bench) -> Bench {
    let captures = bench.commands.captures();
    let (base, tip) = (captures.file_clock(1), captures.file_clock(2));
    record(&bench, (2, tip), ("tip", 2), &[("height", ramp(100.0)), ("motor", ramp(1.0))]);
    let long_before = i64::MIN / 2;
    let on_wall = captures.session().wall_zero().0 + 11_500 * MILLISECOND + long_before;
    let segment = MapSegment::new(Tick(long_before), None, Tick(on_wall), Ratio64::ONE, TIP_ERROR.get()).expect("an open range");
    let map = ClockMap::new(tip, WALL_CLOCK, vec![segment]).expect("a map");
    sw_session_clock::put_anchor(captures.store(), &map).expect("kept");
    record(&bench, (1, base), ("base", 1), &[("angle", ramp(10.0))]);
    // this places the clock of the tip too
    captures.place_file(base, Tick(10_000 * MILLISECOND)).expect("placed");
    put(&bench, ARM, SHOWN_ARM_FILE);
    put(&bench, "files/models/crane/parts/bracket.stl", BRACKET_FILE);
    bench
}

/// Waits, when it goes, until the threads that draw rows of pictures have ended.
///
/// A row lets go of its thread without waiting, as a window must. A process that ends while such a thread lets go of a software GPU
/// takes the driver down under it, and aborts after its test passed.
struct RowsOver;

impl RowsOver {
    /// Whether a thread of a row is there, by the names the system has of this process's own. Only Linux tells them so, and the
    /// software GPU of the tests runs there.
    fn is_drawing() -> bool {
        let Ok(threads) = std::fs::read_dir("/proc/self/task") else {
            return false;
        };
        // one that ended meanwhile has no name to read
        let mut names = threads.flatten().filter_map(|thread| std::fs::read_to_string(thread.path().join("comm")).ok());
        names.any(|name| name.trim_end() == "robot-row")
    }
}

impl Drop for RowsOver {
    fn drop(&mut self) {
        let began = Instant::now();
        while Self::is_drawing() && began.elapsed() < PATIENCE {
            std::thread::park_timeout(REST);
        }
    }
}

/// The view on the pose set `crane`.
pub(crate) struct Viewed {
    pub(crate) bench: Bench,
    pub(crate) h: Window,
    /// After the window, whose row it waits for.
    _rows: RowsOver,
}

impl Viewed {
    /// The view on the arm with a track on each joint.
    pub(crate) fn bound() -> Self {
        let bench = with_arm();
        let text = MaxLen::new(CRANE.to_owned()).expect("short");
        let made = block_on(bench.commands.clone().served().poses().write(&CallContext::local(), name(), text));
        made.expect("a pose set");
        Self::on(bench)
    }

    /// The view on the arm that no track moves.
    pub(crate) fn unbound() -> Self {
        Self::unbound_in(Bench::start())
    }

    /// The same in the session of `bench`.
    pub(crate) fn unbound_in(bench: Bench) -> Self {
        let bench = with_arm_in(bench);
        let arm = DataPathOwned(MaxLen::new(ARM.to_owned()).expect("a short path"));
        block_on(bench.commands.clone().served().poses().make(&CallContext::local(), name(), arm)).expect("a pose set");
        Self::on(bench)
    }

    pub(crate) fn on(bench: Bench) -> Self {
        let path = DataPathOwned(MaxLen::new("files/poses/crane.kdl".to_owned()).expect("a short path"));
        let source = WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path });
        let kind = sw_panels::widget_kind(ROBOT_VIEW).expect("the kind is linked");
        let mut h = bench.show((kind.spawn)(Some(&source)), vec2(820.0, 560.0));
        until(&mut h, "the joints", |h| h.query_by_label("shoulder").is_some());
        Self { bench, h, _rows: RowsOver }
    }

    /// The person puts the playhead to `milliseconds`.
    pub(crate) fn put(&self, milliseconds: i64) {
        let at = Some(SessionTime::new(Nanos::new(milliseconds * MILLISECOND)));
        let served = self.bench.commands.clone().served();
        block_on(served.view().set_cursor(&CallContext::local(), CursorId::Playhead, at)).expect("the person moves it");
    }

    /// Draws until the window says each of `wanted`, a whole text each.
    pub(crate) fn says(&mut self, wanted: &[&str]) {
        let what = wanted.join(", ");
        until(&mut self.h, &what, |h| {
            let said = texts(h);
            wanted.iter().all(|wanted| said.iter().any(|text| text == wanted))
        });
    }

    /// Clicks the control `label` once it is there and takes a click.
    pub(crate) fn click(&mut self, label: &str) {
        until(&mut self.h, label, |h| {
            h.query_by_label(label).is_some_and(|control| !control.accesskit_node().is_disabled())
        });
        self.h.get_by_label(label).scroll_to_me();
        self.h.run_steps(4);
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    /// The pose set as the project has it.
    pub(crate) fn set(&self) -> PoseSetOwned {
        block_on(self.bench.commands.clone().served().poses().get(&CallContext::local(), name())).expect("it is there")
    }
}

pub(crate) fn name<const MAX: usize>() -> MaxLen<String, MAX> {
    MaxLen::new("crane".to_owned()).expect("short")
}
