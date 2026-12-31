//! The demo loop's XY view (PLAT-59): a tile of its own that draws two series of the loop's scene against each other
//! while it shows such a scene. The window opens it beside the timeline when [demo_xy_scene] names a scene and closes it
//! when that scene ends; the timeline that plays the loop keeps its bounds.

use crate::start_page::{Pair, loop_over};
use crate::xy::{TITLE, gpu_lanes};
use crate::xy_look::Look;
use eventfull_gpu::GpuLanes;
use eventfull_timeline::phosphor::BeamProvider;
use eventfull_timeline::theme::Theme;
use eventfull_timeline::xy::{XyCost, XyView};
use eventfull_view::ViewContext;
use eventfull_view::xy::{Bounds, XyTransform, YAxis};
use serde::{Deserialize, Serialize};
use sw_api_types::{SeriesChannel, SessionId, TrackPair};
use sw_capture::Captures;
use sw_commands::Commands;
use sw_demo::XyPair;
use sw_field_views_ui::PairRead;
use sw_linked_ui::linked;
use sw_panels::Home;
use sw_settings::XySamplesMax;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The scene of the loop that plays over session `id` in the timelines of `ctx`, while it draws two series against each
/// other: a number that differs from one scene to the next.
pub fn demo_xy_scene(ctx: &egui::Context, id: SessionId) -> Option<u64> {
    loop_over(ctx, id)?.pair(ctx).map(|scene| scene.begun)
}

/// Whether `widget` is the demo loop's XY view.
pub fn is_demo_xy(widget: &dyn Widget) -> bool {
    widget.typetag_name() == TYPE
}

/// The widget's type in a saved layout.
const TYPE: &str = "DemoXyWidget";

/// The demo loop's XY view of the project in front. It holds nothing to save.
#[derive(Default, Serialize, Deserialize)]
pub struct DemoXyWidget {
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the path of the scene shown.
    #[serde(skip)]
    shown: Option<Shown>,
    /// Transient: why the path was not read.
    #[serde(skip)]
    failed: Option<String>,
}

impl DemoXyWidget {
    /// The points of the path it draws, while the loop shows a scene with one.
    pub fn points(&self) -> Option<usize> {
        Some(self.shown.as_ref()?.view.path().map_or(0, |layer| layer.path.len()))
    }

    /// What drawing the path took in the last frame, while the loop shows a scene with one.
    pub fn cost(&self) -> Option<XyCost> {
        Some(self.shown.as_ref()?.view.cost())
    }

    /// Draws the pair of the loop's `scene` in what is left of `ui`.
    fn draw(&mut self, ui: &mut egui::Ui, scene: &Pair) {
        let Pair { begun, pair, captures } = scene;
        let (begun, pair) = (*begun, *pair);
        if self.shown.as_ref().is_none_or(|shown| shown.begun != begun) {
            self.shown = Some(Shown::new(captures, begun, gpu_lanes(ui.ctx(), &self.home)));
        }
        if let Some(shown) = &mut self.shown {
            self.failed = shown.read(captures, pair).err();
            shown.ui(ui, &linked::lane_theme(ui), pair);
        }
        if pair.growing {
            // the timeline that plays the loop may be in another window
            ui.ctx().request_repaint();
        }
    }
}

/// The path of a scene: two series drawn against each other, read on as they grow.
struct Shown {
    /// The director's count of scenes when the path began.
    begun: u64,
    view: XyView,
    /// What draws the phosphor's light; `None` where the window draws without wgpu.
    lanes: Option<GpuLanes>,
    /// The path's read, while it grows.
    reading: Option<PairRead>,
    /// The last read came once the path stopped growing: it is whole and no read follows.
    whole: bool,
}

impl Shown {
    /// The path over the store `captures` of the scene `begun`, on a view context of its own: nothing the person sees
    /// shares it. `lanes` draw its light.
    fn new(captures: &Captures, begun: u64, lanes: Option<GpuLanes>) -> Self {
        let mut view = XyView::new(&ViewContext::new(captures.clock().key()), captures.clock());
        view.set_look(Look::DEMO.into());
        Self { begun, view, lanes, reading: None, whole: false }
    }

    /// Reads what the path of `pair` in `captures` grew by since the last frame, until it is whole.
    fn read(&mut self, captures: &Captures, pair: XyPair) -> Result<(), String> {
        if self.whole {
            return Ok(());
        }
        // a scene is short
        let max = XySamplesMax::default();
        match (&mut self.reading, self.view.path_mut()) {
            (Some(reading), Some(path)) => reading.read_on(captures, path, (pair.growing, max)).map_err(|e| e.to_string())?,
            _ => {
                let channel = |track| SeriesChannel { run: pair.run, track, channel: 0 };
                let tracks = TrackPair { x: channel(pair.x), y: channel(pair.y) };
                let (reading, layer) = PairRead::begin(captures, tracks, (pair.growing, max)).map_err(|e| e.to_string())?;
                self.view.set_path(Some(layer));
                self.reading = Some(reading);
            }
        }
        if !pair.growing && self.reading.as_ref().and_then(PairRead::done).is_none() {
            (self.reading, self.whole) = (None, true);
        }
        Ok(())
    }

    /// Draws the path in what is left of `ui`, fitted to the box the whole of `pair`'s path takes, so the word grows in
    /// place.
    fn ui(&mut self, ui: &mut egui::Ui, theme: &Theme, pair: XyPair) {
        let rect = ui.available_rect_before_wrap();
        let size = [f64::from(rect.width()), f64::from(rect.height())];
        if let Some(fit) = XyTransform::fit(Bounds::new(pair.min, pair.max), size, YAxis::Up) {
            self.view.set_transform(fit);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let beams = self.lanes.as_mut().map(|lanes| lanes as &mut dyn BeamProvider);
        self.view.show(&mut child, rect, (theme, beams), None);
        ui.advance_cursor_after_rect(rect);
    }
}

#[typetag::serde]
impl Widget for DemoXyWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(shown) = &mut self.shown {
            shown.lanes = gpu_lanes(ctx, &self.home);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let demo = self.commands.as_ref().and_then(|commands| loop_over(ui.ctx(), commands.focused()));
        match demo.and_then(|demo| demo.pair(ui.ctx())) {
            Some(scene) => self.draw(ui, &scene),
            None => (self.shown, self.failed) = (None, None),
        }
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The path could not be read: {failed}"));
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The demo's two filtered PWM outputs drawn against each other, a point per sample. It closes with the demo's scene."
                .to_owned(),
            ..FrameSpec::default()
        }
    }
}
