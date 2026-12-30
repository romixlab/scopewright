//! The line around what is filmed, in the window that shows it, and the light it shares with its chip.
//!
//! It lies beside the subject, never on it, so it is on no film of the subject, and it takes no click.

use egui::{Area, Context, CornerRadius, Id, Order, Pos2, Rect, Stroke, StrokeKind};
use sw_across::{Across, WindowId};
use sw_api::sw_picture_api::video::ClipId;
use ve_picture::{Holds, tell};
use ve_theme::Tokens;

/// Between the subject and the line, in points: a pixel that the edge of the subject only touches stays free of the line.
pub(crate) const GAP: f32 = 1.0;

/// How near the line the pointer lights it, in points.
const NEAR: f32 = 4.0;

/// A film whose subject is in a window.
#[derive(Debug, Clone, PartialEq)]
pub struct Filmed {
    /// The film.
    pub clip: ClipId,
    /// Where the subject is, in the window's points.
    pub place: Rect,
    /// Whether it is the whole window: nothing lies beside it, so the chip alone tells of the film.
    pub is_window: bool,
}

/// Draws the line around `filmed` in the window `ctx` draws, over its tiles.
pub fn outline(ctx: &Context, filmed: &Filmed) {
    if filmed.is_window {
        return;
    }
    let t = Tokens::of(ctx, ctx.theme());
    let inner = filmed.place.expand(GAP);
    let near = ctx
        .pointer_latest_pos()
        .is_some_and(|at| filmed.place.expand(NEAR).contains(at) && !filmed.place.contains(at));
    let is_lit = light(ctx, (filmed.clip, false), near);
    let width = if is_lit { t.stroke.thick } else { t.stroke.medium };
    let area = Area::new(Id::unique(("sw_video_ui.outline", filmed.clip.0)).with(ctx.viewport_id()));
    area.order(Order::Foreground)
        .interactable(false)
        .fixed_pos(Pos2::ZERO)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            let painter = ui.painter().with_clip_rect(ctx.content_rect());
            painter.rect_stroke(inner, CornerRadius::ZERO, Stroke::new(width, t.colors.accent), StrokeKind::Outside);
            // the app's own line: in a film of the window it is seen
            for side in sides(inner, width) {
                tell(ui, side, Holds::Plain, |_| None);
            }
        });
}

/// The four sides of a line `width` wide around `inner`, outside it.
pub(crate) fn sides(inner: Rect, width: f32) -> [Rect; 4] {
    let outer = inner.expand(width);
    [
        Rect::from_min_max(outer.min, Pos2::new(outer.max.x, inner.min.y)),
        Rect::from_min_max(Pos2::new(outer.min.x, inner.max.y), outer.max),
        Rect::from_min_max(outer.min, Pos2::new(inner.min.x, outer.max.y)),
        Rect::from_min_max(Pos2::new(inner.max.x, outer.min.y), outer.max),
    ]
}

/// The film the pointer is on, and where: in which window, and whether on its chip.
#[derive(Default)]
struct Light(Option<(ClipId, WindowId, bool)>);

/// Lights the film `clip` in every window while `is_hovered`, its chip or, with `is_chip` false, its line; whether it is
/// lit now. An outline takes no click, so it has no response to link by.
pub(crate) fn light(ctx: &Context, (clip, is_chip): (ClipId, bool), is_hovered: bool) -> bool {
    let across = Across::of(ctx);
    let own = Some((clip, WindowId::of(ctx), is_chip));
    let lit = across.show(ctx, |light: &mut Light| light.0);
    let next = match lit {
        _ if is_hovered => own,
        lit if lit == own => None,
        lit => lit,
    };
    if next != lit {
        across.change(|light: &mut Light| light.0 = next);
        ctx.request_repaint();
    }
    next.is_some_and(|(of, ..)| of == clip)
}

/// Whether the film `clip` is lit, by its line or its chip in any window.
pub(crate) fn is_lit(ctx: &Context, clip: ClipId) -> bool {
    Across::of(ctx).show(ctx, |light: &mut Light| light.0).is_some_and(|(of, ..)| of == clip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn no_side_of_the_line_is_on_the_subject() {
        let subject = Rect::from_min_max(pos2(10.5, 20.25), pos2(110.5, 90.75));
        // the pixels a film takes: every one the subject touches
        let film = Rect::from_min_max(subject.min.floor(), subject.max.ceil());
        for side in sides(subject.expand(GAP), 3.0) {
            assert!(side.is_positive());
            assert!(!side.intersect(film).is_positive(), "{side:?} is on {film:?}");
        }
    }
}
