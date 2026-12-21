//! The shell's watch on the waiting calls: a notice per call that starts to wait, the tab's count and its blink.

use crate::Bench;
use egui::RawInput;
use std::sync::Arc;
use sw_actors_ui::Waiting;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::AnswerOwned;
use ve_theme::Tone;
use wire_weaver::CallContext;

/// A frame of `ctx` at `seconds` on the window's clock, running `frame` in it.
fn at<R>(ctx: &egui::Context, seconds: f64, mut frame: impl FnMut(&egui::Context) -> R) -> R {
    let mut out = None;
    let input = RawInput { time: Some(seconds), ..RawInput::default() };
    let mut full = ctx.run_ui(input, |ui| out = Some(frame(ui.ctx())));
    full.textures_delta.clear();
    out.expect("the frame ran")
}

fn waiting(bench: &Bench, ctx: &egui::Context) -> Waiting {
    let commands = bench.commands.clone();
    Waiting::new(bench.commands.actors().clone(), Arc::new(move || commands.now()), ctx)
}

#[test]
fn a_call_that_starts_to_wait_gives_one_notice_and_the_count() {
    let bench = Bench::new();
    let ctx = egui::Context::default();
    let mut watch = waiting(&bench, &ctx);
    assert!(at(&ctx, 0.0, |ctx| watch.poll(ctx)).is_empty(), "nothing waits yet");
    assert_eq!(watch.ids().count(), 0);

    let _call = bench.agent_cycles();
    assert!(ctx.has_requested_repaint(), "the actors woke the window");
    let notices = at(&ctx, 1.0, |ctx| watch.poll(ctx));
    let [notice] = notices.as_slice() else {
        panic!("one notice: {notices:?}")
    };
    assert_eq!(notice.tone, Tone::Warn);
    assert!(notice.text.contains("claude-code#1"), "the notice names the agent: {}", notice.text);
    assert!(notice.text.contains("devices.pw0.plug.vbus_cycle"), "and the call: {}", notice.text);
    assert_eq!(watch.ids().count(), 1);
    assert!(at(&ctx, 1.1, |ctx| watch.poll(ctx)).is_empty(), "the same call is noticed once");

    let approval = watch.ids().next().expect("one call waits");
    futures_lite::future::block_on(bench.served.actors().answer(&CallContext::local(), approval, AnswerOwned::Once))
        .expect("the person answers");
    assert!(at(&ctx, 2.0, |ctx| watch.poll(ctx)).is_empty(), "an answer is no notice");
    assert_eq!(watch.ids().count(), 0, "the answered call waits no more");
}

#[test]
fn the_count_blinks_after_a_call_starts_to_wait_then_stays() {
    let bench = Bench::new();
    let ctx = egui::Context::default();
    let mut watch = waiting(&bench, &ctx);
    let _call = bench.agent_cycles();
    at(&ctx, 10.0, |ctx| watch.poll(ctx));
    assert_eq!(watch.count().get(), 1);
    let lit: Vec<bool> = [10.0, 10.7, 11.3, 30.0].into_iter().map(|t| at(&ctx, t, |ctx| watch.is_lit(ctx))).collect();
    assert_eq!(lit, [true, false, true, true], "on, off, on while it blinks; steady after");
}
