use super::{AreaWanted, Board, HostOffer, drawing_taken, offer_drawing, take_area_wanted};
use egui::{Context, RawInput, ViewportId, pos2};
use sw_across::{Across, WindowId};
use sw_api_types::SessionId;
use sw_areas_ui::menu::Choice;
use ve_picture::{Outline, Tool};

fn drawn() -> Outline {
    Outline::new(ViewportId::ROOT, Tool::Rectangle, &[pos2(10.0, 10.0), pos2(90.0, 60.0)]).expect("a drag")
}

/// A frame of a window without a timeline, which asks for the answer at its start.
fn frame(ctx: &Context) -> Option<bool> {
    let mut answer = None;
    let mut output = ctx.run_ui(RawInput::default(), |ui| answer = drawing_taken(ui.ctx()));
    output.textures_delta.clear();
    answer
}

#[test]
fn a_drawing_in_a_window_without_a_timeline_is_the_apps_after_a_whole_frame() {
    let ctx = Context::default();
    frame(&ctx);
    offer_drawing(&ctx, WindowId::of(&ctx), (&drawn(), true));
    assert_eq!(frame(&ctx), None, "a timeline of this frame may draw after the question");
    let answers: Vec<_> = (0..2).map(|_| frame(&ctx)).collect();
    assert!(answers.contains(&Some(false)), "{answers:?}");
}

#[test]
fn a_drawing_in_a_closed_window_is_the_apps_at_once() {
    let ctx = Context::default();
    frame(&ctx);
    offer_drawing(&ctx, WindowId::at(&ctx, ViewportId::from_hash_of("closed")), (&drawn(), true));
    assert_eq!(drawing_taken(&ctx), Some(false));
}

#[test]
fn what_the_app_is_to_do_is_taken_once() {
    let ctx = Context::default();
    let wanted = AreaWanted {
        session: SessionId(3),
        window: WindowId::of(&ctx),
        outline: drawn(),
        number: 1,
        choice: Choice::Report,
    };
    Across::of(&ctx).change(|board: &mut Board| board.area = Some(wanted.clone()));
    assert_eq!(take_area_wanted(&ctx), Some(wanted));
    assert_eq!(take_area_wanted(&ctx), None);
}

#[test]
fn the_app_does_nothing_until_it_says_so() {
    let host = HostOffer::default();
    assert!([host.start_agent, host.report, host.picture, host.video].iter().all(Result::is_err));
}
