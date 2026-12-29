//! What all lanes of a window share: one painter, and one reader for each project's live values.
//!
//! The panels hold it; the window's egui memory only knows where it is. So it goes with the last panel, and the egui
//! context, which the painter holds, is never kept by its own memory.

use egui::{Color32, Context, Id, Shape, Vec2};
use eventfull_gpu::{GpuLanes, NoWgpu};
use eventfull_timeline::lane::LaneReader;
use eventfull_timeline::surface::{Surface, SurfaceProvider};
use eventfull_timeline::theme::Theme;
use eventfull_view::LayoutOwned;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use sw_capture::eventfull_store::LaneTrack;
use sw_capture::{Captures, Tick};
use sw_commands::{Commands, Listening};
use sw_panels::{Home, LaneHost};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Most projects whose live values a window reads at once: past it the one read longest ago goes.
const READERS_MAX: usize = 8;

/// The lanes' part of a window, `None` while a lane is drawn with it.
type Held = Mutex<Option<Box<WindowLanes>>>;

/// Where the lanes of a window have what they share.
#[derive(Clone)]
pub(crate) struct Slot(Arc<Held>);

/// What a window's memory keeps of a [Slot].
#[derive(Clone)]
struct Known(Weak<Held>);

impl Slot {
    /// That of the window `ctx` draws: made with its first lane.
    pub(crate) fn of(ctx: &Context) -> Self {
        let id = Id::unique(("sw_lane_ui::window", ctx.viewport_id()));
        let known = ctx.data(|data| data.get_temp::<Known>(id)).and_then(|known| known.0.upgrade());
        let held = known.unwrap_or_else(|| {
            let made = Arc::new(Held::default());
            ctx.data_mut(|data| data.insert_temp(id, Known(Arc::downgrade(&made))));
            made
        });
        Self(held)
    }

    /// Takes out what the window's lanes share, to draw one: to be [put](Self::put) back.
    pub(crate) fn take(&self, (ctx, home): (&Context, &Home)) -> Box<WindowLanes> {
        let taken = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mut lanes = taken.unwrap_or_else(|| Box::new(WindowLanes { painter: Err(NoWgpu), readers: Vec::new() }));
        if lanes.painter.is_err() {
            lanes.painter = GpuLanes::new(ctx, home.render_state().as_ref());
        }
        lanes
    }

    pub(crate) fn put(&self, lanes: Box<WindowLanes>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(lanes);
    }

    #[cfg(test)]
    fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What the lanes of one window share.
pub(crate) struct WindowLanes {
    /// What draws the bodies, or why nothing does.
    pub(crate) painter: Result<GpuLanes, NoWgpu>,
    readers: Vec<Reader>,
}

impl WindowLanes {
    /// The reader of `captures`, which followed it to the frame `ctx` draws, and the painter: one that draws nothing
    /// without wgpu.
    pub(crate) fn parts(&mut self, ctx: &Context, host: &LaneHost, captures: &Captures) -> (&mut Reader, Painter<'_>) {
        let frame = ctx.cumulative_frame_nr();
        let known = self.readers.iter().position(|reader| Arc::ptr_eq(reader.lanes.store(), captures.store()));
        let at = known.unwrap_or_else(|| {
            if self.readers.len() >= READERS_MAX {
                let oldest = self.readers.iter().enumerate().min_by_key(|(_, reader)| reader.frame).map(|(at, _)| at);
                if let Some(oldest) = oldest {
                    self.readers.remove(oldest);
                }
            }
            self.readers.push(Reader::new(host, captures));
            self.readers.len() - 1
        });
        let reader = self.readers.get_mut(at).expect("the reader was found or just added");
        if reader.frame != Some(frame) {
            reader.frame = Some(frame);
            reader.follow(ctx, host.commands());
        }
        let painter = self.painter.as_mut().map_or(Painter::Nothing(Nothing), Painter::Gpu);
        (reader, painter)
    }
}

/// The live values of one project as a window's lanes read them.
pub(crate) struct Reader {
    pub(crate) lanes: LaneReader,
    /// The frame it followed the store in last.
    frame: Option<u64>,
    /// [Commands::looks_revision] as the reader's decoders were made.
    looks: u64,
    colours: Colours,
    /// Draws the window again after the answers of a look.
    _answers: Listening,
}

impl Reader {
    fn new(host: &LaneHost, captures: &Captures) -> Self {
        let commands = host.commands();
        let home = host.home().clone();
        let mut lanes = LaneReader::new(Arc::clone(captures.store()), captures.clock().clone());
        // counted before the decoders are made: a change in between makes them once more
        let looks = commands.looks_revision();
        lanes.set_decoders(Arc::new(commands.lane_decoders()));
        Self {
            lanes,
            frame: None,
            looks,
            colours: Colours::default(),
            _answers: commands.on_looks(Arc::new(move || home.repaint())),
        }
    }

    fn follow(&mut self, ctx: &Context, commands: &Commands) {
        let looks = commands.looks_revision();
        if self.looks != looks {
            self.looks = looks;
            self.lanes.set_decoders(Arc::new(commands.lane_decoders()));
        }
        self.colours.follow(commands);
        self.lanes.follow(ctx, Tick(commands.now().raw()));
    }

    /// The colour the person picked for `track` on the timeline.
    pub(crate) fn colour(&self, track: LaneTrack, theme: &Theme) -> Option<Color32> {
        let picked = self.colours.layout.as_ref()?.lane(track.track)?.colour?;
        Some(theme.colors.lane(picked))
    }
}

/// The colours the person picked on the timeline of a project.
#[derive(Default)]
struct Colours {
    /// Which tapes the layout is of and how many entries their project had; `None` before the first read.
    read: Option<(u64, u64)>,
    layout: Option<LayoutOwned>,
}

impl Colours {
    /// Reads the layout again when the project changed.
    fn follow(&mut self, commands: &Commands) {
        let stores = commands.stores();
        let now = Some((stores, commands.captures().store().project().version()));
        if self.read != now {
            self.read = now;
            // a layout of a later version names no colour here: the lanes have the timeline's own
            self.layout = commands.view_layout().and_then(|bytes| LayoutOwned::from_ww_bytes_owned(&bytes).ok());
        }
    }
}

/// What draws the body of a lane.
pub(crate) enum Painter<'a> {
    Gpu(&'a mut GpuLanes),
    Nothing(Nothing),
}

impl Painter<'_> {
    pub(crate) fn provider(&mut self) -> &mut dyn SurfaceProvider {
        match self {
            Self::Gpu(lanes) => *lanes,
            Self::Nothing(nothing) => nothing,
        }
    }
}

/// Draws no body: the lane says why.
pub(crate) struct Nothing;

impl SurfaceProvider for Nothing {
    fn begin(&mut self) {}

    fn surface(&mut self, _theme: &Theme, _surface: &Surface<'_>) {}

    fn finish(&mut self) -> Option<Shape> {
        None
    }

    fn moved(&mut self, _offset: Vec2) -> Option<Shape> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Slot;
    use egui::{Context, RawInput};

    fn slot(ctx: &Context) -> Slot {
        let mut slot = None;
        ctx.run_ui(RawInput::default(), |ui| slot = Some(Slot::of(ui.ctx()))).textures_delta.clear();
        slot.expect("the frame was drawn")
    }

    #[test]
    fn the_lanes_of_a_window_share_and_those_of_two_do_not() {
        let (one, other) = (Context::default(), Context::default());
        let first = slot(&one);
        assert!(slot(&one).is(&first), "a later frame");
        assert!(!slot(&other).is(&first), "another window");
    }

    #[test]
    fn a_window_keeps_nothing_once_its_last_panel_is_gone() {
        let ctx = Context::default();
        let first = slot(&ctx);
        let weak = std::sync::Arc::downgrade(&first.0);
        drop(first);
        assert!(weak.upgrade().is_none());
    }
}
