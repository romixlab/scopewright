//! A 3D mouse steers the timeline (TL-247): the app reads the puck and gives each frame what it asks the content to
//! do ([give_puck]). The active timeline of the window with the focus takes it, as it takes the keys. Along time the puck
//! pans, across it scrolls the lanes, and a push or pull zooms.

use eventfull_time::FloatSecs;
use eventfull_timeline::active;
use eventfull_timeline::widget::Timeline;
use eventfull_view::{Orientation, ViewState, Viewport};
use sw_panels::across::Across;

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

/// The puck given for a frame, one for the app's windows: the app gives it only while it has the focus.
#[derive(Default)]
struct Given(Option<Puck>);

/// Gives the timelines what the puck asks of this frame, and wakes the window whose timeline takes it. The app calls it
/// before they draw.
pub fn give_puck(ctx: &egui::Context, puck: Puck) {
    Across::of(ctx).change(|Given(given)| *given = Some(puck));
}

/// Forgets what the app gave and no timeline took. The app calls it before it gives a frame's puck.
pub fn forget_puck(ctx: &egui::Context) {
    Across::of(ctx).with(|Given(given)| *given = None);
}

/// What the app gave for this frame and no timeline took yet.
pub fn given_puck(ctx: &egui::Context) -> Option<Puck> {
    Across::of(ctx).with(|Given(given)| *given)
}

impl crate::drawn::Drawn {
    /// Moves the view and the lanes as this frame's puck asks, about where the lanes were last frame, while the
    /// timeline is the active one of the window with the focus.
    pub(crate) fn steer(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if !active::takes_keys(ctx, self.timeline.id()) {
            return Ok(());
        }
        let Some(puck) = Across::of(ctx).show(ctx, |Given(given)| given.take()) else {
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
