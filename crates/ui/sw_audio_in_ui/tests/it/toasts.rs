//! The toasts of a window over a recording of the fake card that loses frames, then goes away.

use super::{AT_96K, Bench, click, until, until_shown};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{FakeEndpoint, FakeStep, StopCauseOwned};
use sw_audio_in::Act;
use sw_audio_in_ui::TakeToasts;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};

/// A window's toasts, and the role whose panel was asked for.
struct Window {
    toasts: TakeToasts,
    asked: Option<String>,
}

/// A window with the toasts of `bench`'s session, past their first read.
fn window(bench: &Bench) -> Harness<'static, Window> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let window = Window {
        toasts: TakeToasts::new(bench.api.clone().promises(runtime)),
        asked: None,
    };
    let frame = |window: &mut Window, ui: &mut egui::Ui| {
        window.toasts.poll(ui.ctx());
        window.asked = window.toasts.show(ui.ctx()).or(window.asked.take());
    };
    let mut h = bench.settled(vec2(720.0, 400.0), manual, frame, window);
    h.run_steps(20);
    h
}

#[test]
fn a_gap_and_a_device_gone_raise_a_toast_each() {
    let endpoint = FakeEndpoint::umc202hd()
        .with_step(3, FakeStep::Skip(960))
        .with_step(3, FakeStep::Flag)
        .with_step(8, FakeStep::Gone);
    let bench = Bench::new(endpoint);
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = window(&bench);
    assert!(h.query_by_label_contains("UMC202HD 192k:").is_none(), "nothing happened yet");

    bench.act(Act::Record);
    bench.until_stopped(&StopCauseOwned::DeviceGone);
    until_shown(&mut h, "UMC202HD 192k: device gone");
    until_shown(&mut h, "UMC202HD 192k: 960 frames lost");
    h.run_steps(2);
    h.snapshot_options("08_toasts_dark", &sw_ui_testkit::snapshot_options());

    h.get_all_by_label("Show in UMC202HD 192k").last().expect("a link in each").click();
    h.run_steps(2);
    assert_eq!(h.state().asked.as_deref(), Some("audio0"));
    until(&mut h, "the gap's toast goes after a while", |h| {
        // two labels name the gap while its toast is there
        h.query_all_by_label_contains("frames lost").next().is_none()
    });
}

#[test]
fn a_toast_closes_on_its_cross_and_a_stop_asked_raises_none() {
    let bench = Bench::new(FakeEndpoint::umc202hd().with_step(5, FakeStep::Gone));
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = window(&bench);
    bench.act(Act::Record);
    bench.until_stopped(&StopCauseOwned::DeviceGone);
    until_shown(&mut h, "UMC202HD 192k: device gone");
    // an egui area finds its place in its first frames
    h.run_steps(2);

    click(&mut h, "Close the notice of UMC202HD 192k");
    h.run_steps(20);
    assert!(h.query_by_label_contains("device gone").is_none(), "closed and not raised again");

    let bench = Bench::new(FakeEndpoint::umc202hd());
    bench.act(Act::Format(Some(AT_96K)));
    let mut h = window(&bench);
    bench.act(Act::Record);
    h.run_steps(10);
    bench.act(Act::Stop);
    bench.until_stopped(&StopCauseOwned::Caller);
    h.run_steps(20);
    assert!(h.query_by_label_contains("UMC202HD 192k:").is_none(), "the person asked for it");
}
