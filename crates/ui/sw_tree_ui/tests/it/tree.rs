//! The tree as it shows: the device's API, a device not connected, the modes of arrays.

use crate::{Bench, ROLE, click, disabled};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_fake_device::FakePortwright;

#[test]
fn the_view_shows_the_api_of_the_device_of_its_role() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    h.get_by_label("FakePortwrightApi");
    for control in [
        "Call set_mode",
        "Watch ticks",
        "Read bank[0].threshold",
        "Write bank[0].enabled",
        "Read plug.vbus",
    ] {
        assert!(!disabled(&h, control), "{control} is enabled");
    }
    let colors = ve_theme::Tokens::of(&h.ctx, h.ctx.theme()).colors;
    for bracket in ["[", "]"] {
        assert!(sw_ui_testkit::writes_in(&h, bracket, colors.text_muted), "{bracket} is quiet: red is for trouble");
    }
    for control in ["Read bank[0].threshold", "Watch ticks", "Call set_mode"] {
        click(&mut h, control);
    }
    h.snapshot_options("device_api", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_read_only_property_keeps_write_disabled() {
    let bench = Bench::new(true);
    let h = bench.view();
    assert!(disabled(&h, "Write plug.vbus"), "the plug's VBUS is read-only");
    assert!(h.query_by_label("Value of plug.vbus").is_none(), "no editor for what cannot be written");
}

#[test]
fn a_device_not_connected_is_offered_a_reconnect() {
    let bench = Bench::new(false);
    let mut h = bench.view();
    h.get_by_label(&waiting());
    click(&mut h, "Reconnect");
    h.run_steps(6);
    h.get_by_label("FakePortwrightApi");
    assert!(h.query_by_label(&format!("Reaching {ROLE}…")).is_none());
}

/// What the view says while no device is connected as [ROLE].
fn waiting() -> String {
    format!("No device connected as {ROLE}, waiting")
}

/// The view follows its role (DEV-14): it waits while the device is away and opens it by itself when it comes.
#[test]
fn the_view_opens_its_device_when_it_connects_and_waits_while_it_is_away() {
    let bench = Bench::new(false);
    let mut h = bench.view();
    h.get_by_label(&waiting());
    bench.connect();
    h.run_steps(6);
    h.get_by_label("FakePortwrightApi");
    assert!(h.query_by_label(&waiting()).is_none());

    h.get_by_label("Next of bank").click();
    h.run_steps(6);
    h.get_by_label("Read bank[1].threshold");
    bench.disconnect();
    h.run_steps(6);
    h.get_by_label(&waiting());
    assert!(h.query_by_label("FakePortwrightApi").is_none());

    bench.connect();
    h.run_steps(6);
    h.get_by_label("FakePortwrightApi");
    h.get_by_label("Read bank[1].threshold");
}

#[test]
fn unrolled_arrays_show_every_bank_folded_and_stacked_one_open() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    assert!(h.query_by_label("Dedicated views of bank[1]").is_none(), "stacked, the first bank alone shows");
    h.get_by_label("Read bank[0].threshold");
    click(&mut h, "Unroll");
    h.get_by_label("Dedicated views of bank[0]");
    h.get_by_label("Dedicated views of bank[1]");
    assert!(h.query_by_label("Read bank[0].threshold").is_none(), "unrolled, each trait folds");
    click(&mut h, "Stack");
    h.get_by_label("Read bank[0].threshold");
    assert!(h.query_by_label("Dedicated views of bank[1]").is_none());
}

#[test]
fn the_index_selector_steps_to_the_next_valid_bank() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    let lower = h.get_by_label("Previous of bank");
    assert!(lower.accesskit_node().is_disabled(), "no bank below the first");
    h.get_by_label("Next of bank").click();
    h.run_steps(6);
    h.get_by_label("Read bank[1].threshold");
    let higher = h.get_by_label("Next of bank");
    assert!(higher.accesskit_node().is_disabled(), "no bank past the last");
}

#[test]
fn a_view_saved_with_json_values_opens_with_rust() {
    let settings: sw_tree_ui::Settings = serde_json::from_str(r#"{"arrays":"Stack","values":"Json"}"#).expect("the old setting reads");
    assert_eq!(settings.values, sw_tree_ui::Values::Rust);
}

#[test]
fn the_docs_show_above_their_items_until_switched_off() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    assert!(h.query_by_label("The USB plug.").is_some());
    click(&mut h, "Docs");
    assert!(h.query_by_label("The USB plug.").is_none());
    assert!(h.state().settings.hide_docs, "saved with the view");
}

#[test]
fn a_part_without_a_definition_says_so_and_the_rest_works() {
    let device = FakePortwright::with_model(|model| sw_fake_device::leave_out(model, "plug"));
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    h.get_by_label("closed: not known to this app");
    h.get_by_label("This device: 1 part of its API is not known to this app");
    h.get_by_label("Watch ticks");
    h.snapshot_options("tree_hole", &sw_ui_testkit::snapshot_options());
}

#[test]
fn many_parts_without_a_definition_share_one_line() {
    let device = FakePortwright::with_model(|model| {
        sw_fake_device::leave_out(model, "plug");
        let plug = model.root.items.iter().find(|item| item.ident == "plug").expect("the part").clone();
        for at in 0..2_u32 {
            let mut part = plug.clone();
            part.ident = format!("part{at}");
            part.id.0 = 100 + at;
            model.root.items.push(part);
        }
    });
    let bench = Bench::with(true, device);
    let mut h = bench.view();
    let reason = "A newer Scopewright may know them";
    assert!(h.query_by_label_contains(reason).is_none(), "folded");
    h.get_by_label("This device: 3 parts of its API are not known to this app").click_accesskit();
    h.run_steps(6);
    assert_eq!(h.query_all_by_label_contains(reason).count(), 1, "the reason stands once");
}

#[test]
fn rows_wrap_at_every_width_of_the_view() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    let mut over = Vec::new();
    for width in (460..900).step_by(7) {
        let width = width as f32;
        h.set_size(egui::vec2(width, 420.0));
        h.run_steps(3);
        for node in h.root().children_recursive() {
            let node = node.accesskit_node();
            let right = node.bounding_box().map_or(0.0, |bounds| bounds.x1);
            if right > f64::from(width) {
                over.push((width, right, node.label().or(node.value())));
            }
        }
    }
    assert!(over.is_empty(), "past the right edge: {over:#?}");
}
