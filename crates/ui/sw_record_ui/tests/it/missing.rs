//! A device of whose API this app does not know every part: the panel stays usable (REC-1).

use crate::until;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_fake_device::FakePortwright;
use sw_record_testkit::Bench;
use sw_record_ui::{RECORD, RecordPanel, STOP, WIDE_FROM};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// The heights of a low panel: at the last one Record, Stop and a row do not fit together.
const HEIGHTS: [f32; 3] = [300.0, 160.0, 90.0];
/// The width of a narrow panel.
const NARROW: f32 = 300.0;
/// The role of the device; it comes last in the list.
const ROLE: &str = "zz0";
/// The parts nobody defines.
const PARTS: usize = 12;

/// A panel of `size` over a session with a device of [PARTS] unknown parts.
fn panel(bench: &Bench, size: egui::Vec2) -> Harness<'static, RecordPanel> {
    let device = FakePortwright::with_model(|model| {
        sw_fake_device::leave_out(model, "plug");
        let plug = model.root.items.iter().find(|item| item.ident == "plug").expect("the part").clone();
        for at in 1..PARTS {
            let mut part = plug.clone();
            part.ident = format!("part{at}");
            part.id.0 = 100 + u32::try_from(at).expect("few");
            model.root.items.push(part);
        }
    });
    bench.commands.mount(ROLE, Arc::new(device)).expect("a role of its own");
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let shown = RecordPanel::new(bench.api.clone().promises(runtime), Vec::new());
    let mut h = sw_ui_testkit::settled_with(size, (manual, bench.tasks.clone()), RecordPanel::ui, shown);
    ve_theme::setup(&h.ctx);
    h.run_steps(2);
    until(&mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
    h
}

/// Scrolls until the control `label` is wholly in view.
fn reach(h: &mut Harness<'_, RecordPanel>, size: egui::Vec2, label: &str) {
    let in_view = |h: &Harness<'_, RecordPanel>| {
        let rect = h.get_by_label(label).rect();
        rect.top() >= 0.0 && rect.bottom() <= size.y + 0.5 && rect.left() >= 0.0 && rect.right() <= size.x + 0.5
    };
    if !in_view(h) {
        h.get_by_label(label).scroll_to_me();
    }
    until(h, label, |h| in_view(h));
}

/// The round button of the last input of the list.
fn last_input(bench: &Bench) -> String {
    let sources = bench.sources();
    let is_uart = |path: &str| path.starts_with("uart[");
    let last = sources
        .iter()
        .rfind(|source| source.source.role.0.as_str() == ROLE && is_uart(source.source.path.as_str()));
    format!("Record {}", last.expect("the device has inputs").name.as_str())
}

#[test]
fn unknown_parts_bury_neither_record_nor_the_inputs() {
    for size in HEIGHTS.map(|height| vec2(NARROW, height)).into_iter().chain([vec2(WIDE_FROM + 80.0, 300.0)]) {
        let bench = Bench::new();
        let mut h = panel(&bench, size);
        let last = last_input(&bench);
        for label in [last.as_str(), RECORD, STOP] {
            reach(&mut h, size, label);
        }
    }
}

#[test]
fn the_parts_of_a_device_are_one_line_that_unfolds() {
    let bench = Bench::new();
    let mut h = panel(&bench, vec2(NARROW, 300.0));
    let line = format!("{ROLE}: {PARTS} parts of its API are not known to this app");
    until(&mut h, "the line of the device", |h| h.query_by_label(&line).is_some());
    let reason = "A newer Scopewright may know";
    assert!(h.query_by_label_contains(reason).is_none(), "folded, it is one line");
    reach(&mut h, vec2(NARROW, 300.0), &line);

    h.get_by_label(&line).click_accesskit();
    h.run_steps(4);
    assert_eq!(h.query_all_by_label_contains(reason).count(), 1, "the reason stands once");
    for part in (1..PARTS).map(|at| format!("part{at}")).chain(["plug".to_owned()]) {
        assert_eq!(h.query_all_by_label(&part).count(), 1, "{part} is listed");
    }
    assert!(!h.get_by_label(RECORD).accesskit_node().is_hidden(), "Record stays");
}
