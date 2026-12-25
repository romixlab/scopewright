//! The shell's watch on the waiting calls: the news of each call, from its start to how it ended, the count, its blink.

use crate::{Bench, Call};
use egui::RawInput;
use std::sync::Arc;
use sw_actors_ui::{News, Waiting};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId};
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
fn a_call_that_starts_to_wait_is_told_once_and_counted() {
    let bench = Bench::new();
    let ctx = egui::Context::default();
    let mut watch = waiting(&bench, &ctx);
    assert!(at(&ctx, 0.0, |ctx| watch.poll(ctx)).is_empty(), "nothing waits yet");
    assert_eq!(watch.ids().count(), 0);

    let _call = bench.agent_cycles();
    assert!(ctx.has_requested_repaint(), "the actors woke the window");
    let news = at(&ctx, 1.0, |ctx| watch.poll(ctx));
    let call = watch.ids().next().expect("one call waits");
    let text = "claude-code#1 waits for your answer: plug vbus cycle on pw0".to_owned();
    assert_eq!(news, [News::Waits { call, text }]);
    assert_eq!(watch.ids().count(), 1);
    assert!(at(&ctx, 1.1, |ctx| watch.poll(ctx)).is_empty(), "the same call is told once");

    answer(&bench, call, AnswerOwned::Once);
    let text = "claude-code#1: plug vbus cycle on pw0, approved".to_owned();
    assert_eq!(at(&ctx, 2.0, |ctx| watch.poll(ctx)), [News::Ended { call, text }]);
    assert_eq!(watch.ids().count(), 0, "the answered call waits no more");
    assert!(at(&ctx, 2.1, |ctx| watch.poll(ctx)).is_empty(), "its end is told once");
}

/// The person's `answer` to `call`.
fn answer(bench: &Bench, call: ApprovalId, answer: AnswerOwned) {
    futures_lite::future::block_on(bench.served.actors().answer(&CallContext::local(), call, answer)).expect("the person answers");
}

#[test]
fn a_call_that_is_over_says_how_it_ended() {
    let ends: [(&str, fn(&Bench, ApprovalId, Call)); 4] = [
        ("refused", |bench, id, _call| answer(bench, id, Waiting::refusal())),
        ("expired without an answer", |bench, id, _call| bench.commands.actors().expire(id)),
        ("withdrawn, as its caller left", |bench, _, _call| bench.commands.actors().leave(crate::AGENT)),
        ("withdrawn before an answer", |_, _, call| drop(call)),
    ];
    for (said, end) in ends {
        let bench = Bench::new();
        let ctx = egui::Context::default();
        let mut watch = waiting(&bench, &ctx);
        let asked = bench.agent_cycles();
        at(&ctx, 0.0, |ctx| watch.poll(ctx));
        let call = watch.ids().next().expect("one call waits");
        end(&bench, call, asked);
        let text = format!("claude-code#1: plug vbus cycle on pw0, {said}");
        assert_eq!(at(&ctx, 1.0, |ctx| watch.poll(ctx)), [News::Ended { call, text }]);
    }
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
