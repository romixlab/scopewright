//! The time of a comment being written on an area of a window (TL-364): a ghost pin on the ruler and over the lanes shows
//! where the comment goes. While the person picks a time, a click on the ruler or a lane is that time and does nothing
//! else.

use super::along;
use egui::{CursorIcon, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, pos2};
use eventfull_time::Rounding;
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState, Viewport};
use sw_across::Across;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{SessionId, SessionTime};
use sw_capture::Tick;

/// The side of the pin's square on the ruler, in points: more than a marker's, so it shows around one.
const PIN_PX: f32 = 13.0;
/// The dashes of the pin's line over the lanes and the gaps between them, in points.
const DASH_PX: f32 = 4.0;
/// What the ruler and the lanes are to a screen reader while a click on them picks the time.
pub const PICK_LABEL: &str = "Pick the comment's time";
/// What the pin is to a screen reader, before its time.
pub const PIN_LABEL: &str = "The comment goes to";

/// The time asked for a comment on an area, on the timelines of its project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeAsk {
    /// The project the comment is saved in.
    pub session: SessionId,
    /// The time it has now, where the ghost pin is.
    pub pin: Option<SessionTime>,
    /// Whether the next click on a timeline picks another ([take_time_picked]).
    pub is_picking: bool,
}

/// The time asked for, and the one picked until the app takes it.
#[derive(Default)]
struct Asked {
    ask: Option<TimeAsk>,
    picked: Option<(SessionId, SessionTime)>,
}

/// Says what time a comment being written has and whether the person picks another; `None` once none is written. Called
/// each frame, after [take_time_picked], whose time it has then. Only a change wakes the windows with a timeline.
pub fn ask_time(ctx: &egui::Context, ask: Option<TimeAsk>) {
    let across = Across::of(ctx);
    if across.with(|asked: &mut Asked| asked.ask != ask) {
        across.change(|asked: &mut Asked| {
            asked.ask = ask;
            // one picked for a comment that is gone is nobody's
            asked.picked.take_if(|_| ask.is_none());
        });
    }
}

/// The time the person picked on a timeline of the project, once.
pub fn take_time_picked(ctx: &egui::Context) -> Option<(SessionId, SessionTime)> {
    Across::of(ctx).show(ctx, |asked: &mut Asked| asked.picked.take())
}

/// Where a timeline draws the pin and takes the click.
pub(crate) struct Places {
    /// The lanes and the ruler, which run along the same time.
    pub(crate) lanes: Rect,
    pub(crate) ruler: Rect,
    pub(crate) orientation: Orientation,
}

/// Shows the pin of a comment on the project `session` on its timeline at `places`, and takes the click that picks its
/// time. Called after the timeline drew: the click is above all it holds.
pub(crate) fn show(ui: &Ui, theme: &Theme, (view, session): (&ViewState, SessionId), places: &Places) -> Result<(), String> {
    let ctx = ui.ctx();
    let ask = Across::of(ctx).show(ctx, |asked: &mut Asked| asked.ask).filter(|ask| ask.session == session);
    let Some(ask) = ask else { return Ok(()) };
    let len = along(places.ruler.size().to_pos2(), places.orientation);
    let Some(viewport) = Viewport::new(f64::from(len)) else {
        return Ok(());
    };
    if let Some(at) = ask.pin {
        pin(ui, theme, (view, viewport), (places, at))?;
    }
    if ask.is_picking {
        pick(ui, theme, (view, viewport), (places, session))?;
    }
    Ok(())
}

/// Draws the pin at `at` on the ruler and over the lanes; nothing while the window does not show that time.
fn pin(ui: &Ui, theme: &Theme, (view, viewport): (&ViewState, Viewport), (places, at): (&Places, SessionTime)) -> Result<(), String> {
    let tick = Tick(at.raw());
    let visible = view.visible().map_err(|e| e.to_string())?;
    if !(visible.start()..=visible.end()).contains(&tick) {
        return Ok(());
    }
    let px = view.px_at_tick(tick, viewport).map_err(|e| e.to_string())? as f32;
    let head = Rect::from_center_size(on(places.ruler, px, places.orientation), egui::Vec2::splat(PIN_PX));
    let painter = ui.painter().with_clip_rect(places.ruler.union(places.lanes).intersect(ui.clip_rect()));
    line(&painter, theme, (places, px));
    painter.circle(head.center(), PIN_PX / 2.0 - 1.0, theme.colors.surface, stroke(theme));
    painter.circle_filled(head.center(), 2.0, theme.colors.accent);
    let what = format!("{PIN_LABEL} {:#}", Nanos::new(at.raw()));
    let response = ui.interact(head, id(ui, "pin"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &what));
    response.on_hover_text(format!("{what} of the session. Nothing is saved until you press its button"));
    Ok(())
}

/// Takes the click on the ruler or a lane as the time, and shows under the pointer which one it would be.
fn pick(ui: &Ui, theme: &Theme, (view, viewport): (&ViewState, Viewport), (places, session): (&Places, SessionId)) -> Result<(), String> {
    for (area, part) in [(places.ruler, "ruler"), (places.lanes, "lanes")] {
        // drags too: one that began here would select a range under the click
        let response = ui.interact(area, id(ui, part), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{PICK_LABEL} on the {part}")));
        let at = if response.clicked() {
            response.interact_pointer_pos()
        } else {
            response.hover_pos()
        };
        let Some(at) = at else { continue };
        let px = along(at, places.orientation) - along(places.ruler.min, places.orientation);
        let tick = view.tick_at_px(f64::from(px), viewport, Rounding::NearestEven).map_err(|e| e.to_string())?;
        if response.clicked() {
            let time = SessionTime::new(Nanos::new(tick.0));
            Across::of(ui.ctx()).change(|asked: &mut Asked| {
                asked.picked = Some((session, time));
                // the next click is the timeline's again, also before the app says so
                if let Some(ask) = &mut asked.ask {
                    ask.is_picking = false;
                    ask.pin = Some(time);
                }
            });
            ui.ctx().request_repaint();
            return Ok(());
        }
        let painter = ui.painter().with_clip_rect(places.ruler.union(places.lanes).intersect(ui.clip_rect()));
        line(&painter, theme, (places, px));
        response
            .on_hover_cursor(CursorIcon::Crosshair)
            .on_hover_text_at_pointer(format!("Click to put the comment at {:#}. Esc keeps the time it has", Nanos::new(tick.0)));
    }
    Ok(())
}

/// Draws the dashed line at `px` along the lanes.
pub(super) fn line(painter: &Painter, theme: &Theme, (places, px): (&Places, f32)) {
    let lanes = places.lanes;
    let ends = match places.orientation {
        Orientation::Horizontal => [pos2(lanes.left() + px, lanes.top()), pos2(lanes.left() + px, lanes.bottom())],
        Orientation::Vertical => [pos2(lanes.left(), lanes.top() + px), pos2(lanes.right(), lanes.top() + px)],
    };
    painter.extend(Shape::dashed_line(&ends, stroke(theme), DASH_PX, DASH_PX));
}

fn stroke(theme: &Theme) -> Stroke {
    Stroke::new(theme.sizes.emphasis_px, theme.colors.accent)
}

/// The middle of the pin `px` along `ruler`, at its edge next to the lanes.
fn on(ruler: Rect, px: f32, orientation: Orientation) -> Pos2 {
    match orientation {
        Orientation::Horizontal => pos2(ruler.left() + px, ruler.bottom() - PIN_PX / 2.0),
        Orientation::Vertical => pos2(ruler.right() - PIN_PX / 2.0, ruler.top() + px),
    }
}

fn id(ui: &Ui, part: &str) -> Id {
    ui.id().with(("sw-comment-time", part))
}

#[cfg(test)]
mod tests {
    use super::{Asked, TimeAsk, ask_time, take_time_picked};
    use sw_across::Across;
    use sw_api_types::ww_si::Nanos;
    use sw_api_types::{SessionId, SessionTime};

    #[test]
    fn a_time_picked_is_taken_once_and_goes_with_its_comment() {
        let ctx = egui::Context::default();
        let ask = TimeAsk { session: SessionId(3), pin: None, is_picking: true };
        let picked = (ask.session, SessionTime::new(Nanos::new(5)));
        let pick = || Across::of(&ctx).change(|asked: &mut Asked| asked.picked = Some(picked));
        ask_time(&ctx, Some(ask));
        pick();
        assert_eq!(take_time_picked(&ctx), Some(picked));
        assert_eq!(take_time_picked(&ctx), None);
        pick();
        ask_time(&ctx, None);
        assert_eq!(take_time_picked(&ctx), None, "the comment is gone");
    }
}
