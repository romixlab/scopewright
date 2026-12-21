//! A call that may lose something asks first, under its row (DEV-27): Cancel is the default, Run runs it once, the
//! question goes when the device goes, and the header's switch says whether reset and persist ask.

use crate::{Bench, View, click};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_fake_device::{FakePortwright, StoreCalls};
use wire_weaver::CallContext;
use ww_self::{ApiLevelLocationOwned, Effects};

/// Clicks Call on the store's `name` and lets the question come.
fn call(h: &mut Harness<'_, View>, name: &str) {
    let label = format!("Call store.{name}");
    h.get_by_label(&label).scroll_to_me();
    h.run_steps(6);
    click(h, &label);
    h.run_steps(60);
}

/// The person's questions still open.
fn open(bench: &Bench) -> usize {
    let filter = ApprovalFilter { actor: None, pending: true };
    block_on(bench.api.actors().approvals(&CallContext::local(), filter)).expect("readable").len()
}

#[test]
fn a_destructive_call_asks_and_cancel_leaves_the_device_as_it_was() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    call(&mut h, "erase");
    h.get_by_label_contains("Run store.erase()?");
    h.get_by_label_contains("destructive: ");
    assert_eq!(bench.device.store().calls().erase, 0, "held");
    h.snapshot_options("device_api_question", &sw_ui_testkit::snapshot_options());
    click(&mut h, "Cancel store.erase");
    h.run_steps(60);
    assert_eq!(bench.device.store().calls().erase, 0);
    assert_eq!(open(&bench), 0);
    h.get_by_label_contains("cancelled in the device's view");
    assert!(h.query_by_label("Run store.erase").is_none(), "the question went");
}

#[test]
fn escape_cancels_and_run_runs_once() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    call(&mut h, "lock");
    h.key_press(egui::Key::Escape);
    h.run_steps(60);
    assert_eq!((bench.device.store().calls().lock, open(&bench)), (0, 0), "Escape cancels");

    call(&mut h, "lock");
    click(&mut h, "Run store.lock");
    h.run_steps(60);
    assert_eq!(bench.device.store().calls().lock, 1);
    call(&mut h, "lock");
    assert_eq!(open(&bench), 1, "the next call asks again");
}

#[test]
fn persist_asks_until_the_switch_is_off() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    call(&mut h, "save");
    assert_eq!(open(&bench), 1);
    click(&mut h, "Cancel store.save");
    click(&mut h, "Ask before reset and persist");
    h.run_steps(60);
    call(&mut h, "save");
    call(&mut h, "reboot");
    assert_eq!(open(&bench), 0);
    assert_eq!((bench.device.store().calls().save, bench.device.store().calls().reboot), (1, 1));
    call(&mut h, "erase");
    assert_eq!(open(&bench), 1, "destructive still asks");
}

#[test]
fn outbound_job_and_undeclared_calls_run_without_asking() {
    let device = FakePortwright::with_model(|model| store_item(model, "save").effects = Effects::NONE);
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    for name in ["announce", "calibrate", "save"] {
        call(&mut h, name);
    }
    assert_eq!(open(&bench), 0);
    let calls = StoreCalls { save: 1, announce: 1, calibrate: 1, ..StoreCalls::default() };
    assert_eq!(bench.device.store().calls(), calls);
}

#[test]
fn an_effect_the_app_does_not_know_asks() {
    let unknown = Effects(ww_api::prelude::UNib32(1 << 12));
    let device = FakePortwright::with_model(|model| store_item(model, "announce").effects = unknown);
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    call(&mut h, "announce");
    assert_eq!(open(&bench), 1);
    h.get_by_label_contains("does not know");
}

#[test]
fn the_question_goes_when_the_device_goes() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    call(&mut h, "erase");
    assert_eq!(open(&bench), 1);
    bench.disconnect();
    h.run_steps(60);
    assert_eq!(open(&bench), 0);
    assert!(h.query_by_label("Run store.erase").is_none());
    assert_eq!(bench.device.store().calls().erase, 0);
}

#[test]
fn the_question_goes_with_the_view() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    call(&mut h, "erase");
    assert_eq!(open(&bench), 1);
    drop(h);
    assert_eq!(open(&bench), 0, "withdrawn");
    assert_eq!(bench.device.store().calls().erase, 0);
}

/// The meta of the store's item `name` in `model`.
fn store_item<'m>(model: &'m mut ww_self::ApiBundleOwned, name: &str) -> &'m mut ww_self::MetaOwned {
    let store = model.traits.iter_mut().find_map(|level| match level {
        ApiLevelLocationOwned::InLine { level, .. } if level.trait_name == "StoreApi" => Some(level),
        _ => None,
    });
    let item = store
        .expect("a store")
        .items
        .iter_mut()
        .find(|item| item.ident == name)
        .expect("an item of the store");
    item.meta.as_mut().expect("its effects")
}
