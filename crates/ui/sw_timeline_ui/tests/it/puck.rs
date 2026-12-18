//! A 3D mouse steers the timeline (TL-247): along time the puck pans, a push zooms; a frame without it moves nothing.

use crate::{State, cycled, harness, settle};
use egui::{Vec2, vec2};
use egui_kittest::Harness;
use eventfull_view::Window;
use sw_timeline_ui::{Puck, give_puck};

fn window(h: &Harness<'_, State>) -> Window {
    h.state().panel.window().expect("the view is drawn")
}

/// A frame with `puck` given before it.
fn give(h: &mut Harness<'_, State>, puck: Puck) -> Window {
    give_puck(&h.ctx, puck);
    h.step();
    window(h)
}

#[test]
fn the_puck_pans_along_time_and_zooms() {
    let mut h = harness(cycled());
    settle(&mut h);
    let before = window(&h);
    // the content follows the hand: slid left, later time comes in
    let panned = give(&mut h, Puck { pan_px_per_s: vec2(-600.0, 0.0), zoom_per_s: 0.0 });
    assert!(
        panned.start().get() > before.start().get(),
        "later: {:?} after {:?}",
        panned.start(),
        before.start()
    );
    assert_eq!(panned.span().get(), before.span().get(), "a pan keeps the span");
    let zoomed = give(&mut h, Puck { pan_px_per_s: Vec2::ZERO, zoom_per_s: 2.0 });
    assert!(
        zoomed.span().get() < panned.span().get(),
        "a push zooms in: {:?} from {:?}",
        zoomed.span(),
        panned.span()
    );
    let across = give(&mut h, Puck { pan_px_per_s: vec2(0.0, -600.0), zoom_per_s: 0.0 });
    assert_eq!(across, zoomed, "across time the puck scrolls the lanes and leaves the view");
    h.step();
    assert_eq!(window(&h), zoomed, "a frame without the puck moves nothing");
}
