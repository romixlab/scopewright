//! Where a window shows what a camera sees now (CAM-4). It is of no project, and no agent may have it: the app blanks the
//! places on each picture and film it makes for one.
//!
//! A panel tells of each preview as it draws it ([tell]), and the window's app reads them at the end of the same pass ([drawn]).
//! One that is drawn no more is told no more.

use egui::{Context, Id, Rect, Ui};
use ve_picture::Place;

/// The previews one pass of a window drew.
#[derive(Clone, Default)]
struct Previews {
    /// The pass, by the count of the window's context.
    // spirit-level: allow(exact-units-plain-number) compared alone
    pass: u64,
    places: Vec<Place>,
}

fn key(ctx: &Context) -> Id {
    Id::unique(("sw_panels::preview", ctx.viewport_id()))
}

/// Says that `ui` shows what a camera sees in `rect`, in this pass. Called before the picture is drawn.
pub fn tell(ui: &Ui, rect: Rect) {
    let place = Place::of(ui, rect, ui.unique_id());
    if !place.rect.is_positive() {
        return;
    }
    let ctx = ui.ctx();
    // asked before the data is locked: both ask the context too
    let (key, pass) = (key(ctx), ctx.cumulative_pass_nr());
    ctx.data_mut(|data| {
        let previews = data.get_temp_mut_or_default::<Previews>(key);
        if previews.pass != pass {
            *previews = Previews { pass, places: Vec::new() };
        }
        previews.places.push(place);
    });
}

/// The previews drawn so far in the running pass of the window `ctx` draws.
pub fn drawn(ctx: &Context) -> Vec<Place> {
    let (key, pass) = (key(ctx), ctx.cumulative_pass_nr());
    let told = ctx.data(|data| data.get_temp::<Previews>(key));
    told.filter(|previews| previews.pass == pass).map(|previews| previews.places).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, pos2, vec2};

    /// The previews of a pass that shows one in each of `shown`.
    fn pass(ctx: &Context, shown: &[Rect]) -> Vec<Rect> {
        let mut told = Vec::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        let input = RawInput { screen_rect: Some(screen), ..Default::default() };
        let output = ctx.run_ui(input, |ui| {
            for rect in shown {
                tell(ui, *rect);
            }
            told = drawn(ui.ctx()).iter().map(|place| place.rect).collect();
        });
        output.drop_without_applying_deltas();
        told
    }

    #[test]
    fn a_preview_is_told_in_the_passes_that_draw_it_alone() {
        let ctx = Context::default();
        let [one, two] = [20.0, 60.0].map(|left| Rect::from_min_size(pos2(left, 20.0), vec2(30.0, 20.0)));
        assert_eq!(pass(&ctx, &[one, two]), [one, two]);
        assert_eq!(pass(&ctx, &[two]), [two]);
        assert!(pass(&ctx, &[]).is_empty(), "it is forgotten once it is drawn no more");
    }

    #[test]
    fn a_preview_scrolled_out_of_its_window_is_nowhere() {
        let away = Rect::from_min_size(pos2(20.0, 5_000.0), vec2(30.0, 20.0));
        assert!(pass(&Context::default(), &[away]).is_empty());
    }
}
