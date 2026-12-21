//! A 3D mouse steers the timeline (TL-247): the app reads the puck and gives each frame what it asks the content to
//! do ([give_puck]). The timeline under the pointer takes it, else the one that had the pointer last, else the first
//! drawn. Along time the puck pans, across it scrolls the lanes, and a push or pull zooms.

use eventfull_time::FloatSecs;
use eventfull_timeline::widget::Timeline;
use eventfull_view::{Orientation, ViewState, Viewport};

/// The longest frame a puck's motion counts: a frame after a pause does not jump the view.
const FRAME_MAX: FloatSecs = FloatSecs::of(0.1);

/// What a 3D mouse asks the content to do now, per second, the device's mapping applied: vhrd_egui ve_spacemouse's
/// `Nav`, without the turns a timeline has no use for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Puck {
    /// The content's motion in screen points per second, x right and y down.
    pub pan_px_per_s: egui::Vec2,
    /// The content's growth, log scale per second: positive zooms in.
    pub zoom_per_s: f32,
}

/// The timeline that steers by the puck: its id and the frame it last drew in.
#[derive(Clone, Copy)]
struct Owner {
    id: egui::Id,
    frame: u64,
}

/// The puck given for a frame, one for the app's windows: the app gives it only while it has the focus.
fn puck_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::puck")
}

fn owner_id() -> egui::Id {
    puck_id().with("owner")
}

/// Gives the timelines what the puck asks of this frame. The app calls it before they draw.
pub fn give_puck(ctx: &egui::Context, puck: Puck) {
    ctx.data_mut(|data| data.insert_temp(puck_id(), puck));
}

/// What the app gave for this frame and no timeline took yet.
pub fn given_puck(ctx: &egui::Context) -> Option<Puck> {
    ctx.data(|data| data.get_temp::<Puck>(puck_id()))
}

/// This frame's puck for the timeline `id` with its lanes in `lanes`: it takes the puck with the pointer over its
/// lanes, while it had the pointer last, or while the one that had it is gone.
fn take(ctx: &egui::Context, id: egui::Id, lanes: egui::Rect) -> Option<Puck> {
    let over = ctx.pointer_hover_pos().is_some_and(|p| lanes.contains(p));
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let owner = data.get_temp::<Owner>(owner_id());
        let gone = owner.is_none_or(|o| o.frame + 1 < frame);
        if !(over || gone || owner.is_some_and(|o| o.id == id)) {
            return None;
        }
        data.insert_temp(owner_id(), Owner { id, frame });
        data.remove_temp::<Puck>(puck_id())
    })
}

impl crate::drawn::Drawn {
    /// Moves the view and the lanes of the timeline `id` as this frame's puck asks, about where the lanes were last
    /// frame.
    pub(crate) fn steer(&mut self, ctx: &egui::Context, id: egui::Id) -> Result<(), String> {
        let Some(puck) = take(ctx, id, self.lanes_area) else {
            return Ok(());
        };
        steer(
            puck,
            FloatSecs::of(f64::from(ctx.input(|i| i.stable_dt))),
            (&mut self.view, &mut self.timeline),
            (self.lanes_area, self.layout.arrangement.orientation),
        )
    }
}

/// Moves `view` and `timeline`'s lanes, laid out in `lanes` along `orientation`, as `puck` asks for a frame of
/// `frame`.
fn steer(
    puck: Puck,
    frame: FloatSecs,
    (view, timeline): (&mut ViewState, &mut Timeline),
    (lanes, orientation): (egui::Rect, Orientation),
) -> Result<(), String> {
    // a frame after a pause, or a broken frame time, counts as the longest frame
    let frame = if (0.0..FRAME_MAX.get()).contains(&frame.get()) {
        frame
    } else {
        FRAME_MAX
    }
    .get();
    let ((along, len), across) = match orientation {
        Orientation::Horizontal => ((puck.pan_px_per_s.x, lanes.width()), puck.pan_px_per_s.y),
        Orientation::Vertical => ((puck.pan_px_per_s.y, lanes.height()), puck.pan_px_per_s.x),
    };
    // The content follows the hand: content moved on shows what lies before it, earlier time or earlier lanes.
    if let Some(vp) = Viewport::new(f64::from(len))
        && along != 0.0
    {
        view.pan_px(-f64::from(along) * frame, vp).map_err(|e| e.to_string())?;
    }
    if puck.zoom_per_s != 0.0 {
        view.zoom((f64::from(puck.zoom_per_s) * frame).exp()).map_err(|e| e.to_string())?;
    }
    if across != 0.0 {
        timeline.scroll_lanes(-across * frame as f32);
    }
    Ok(())
}
