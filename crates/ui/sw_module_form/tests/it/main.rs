//! The form of a step of the app, from its model to what the step takes.

use core::cell::RefCell;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_module_api::GroupValueOwned;
use serde_json::json;
use std::rc::Rc;
use sw_module_form::{ModuleForm, Refused};

const GROUP: &str = "tech.vhrd.scopewright-steps.baseline";

fn form() -> ModuleForm {
    form_of("baseline").drawn(GROUP, "left_out")
}

/// The form of the step `id` of the app.
fn form_of(id: &str) -> ModuleForm {
    let module = sw_steps::built_in();
    let shape = module.shape().expect("the module describes itself");
    let steps = module.steps().steps;
    let ids = &steps.iter().find(|step| step.id == id).expect("the step").settings;
    ModuleForm::new(&shape.groups, ids)
}

fn defaults() -> Vec<GroupValueOwned> {
    form().values().expect("its own values")
}

#[test]
fn a_value_written_reaches_the_step_and_the_reset_takes_it_back() {
    let form = Rc::new(RefCell::new(form()));
    let shown = Rc::clone(&form);
    let mut harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
        shown.borrow_mut().ui(ui, None);
    });
    harness.run();
    assert!(harness.query_by_label_contains("Left out").is_none(), "what is drawn has no row");
    let field = harness.get_all_by_role(Role::TextInput).next().expect("the asymmetry");
    field.focus();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_all_by_role(Role::TextInput).next().expect("the asymmetry").type_text("5000");
    harness.run();
    let values = form.borrow().values().expect("a value");
    assert_ne!(values, defaults());
    assert_eq!(form.borrow().own()[GROUP], json!({ "asymmetry": 5000.0 }));

    harness.get_by_label("Reset Asymmetry").click();
    harness.run();
    assert_eq!(form.borrow().values().expect("a value"), defaults());
}

#[test]
fn what_is_drawn_reaches_the_step() {
    let mut form = form();
    form.set(GROUP, "left_out", Some(json!({ "unit": "1/cm", "regions": [{ "from": 1.0, "to": 2.0 }] })));
    assert_ne!(form.values().expect("a value"), defaults());
}

#[test]
fn a_refusal_stands_at_its_row_or_under_its_group() {
    for field in ["asymmetry", "gone"] {
        let mut form = form();
        let mut harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
            form.ui(ui, Some(Refused { group: GROUP, field, why: "It is too much." }));
        });
        harness.run();
        assert_eq!(harness.query_all_by_label_contains("It is too much.").count(), 1, "{field}");
    }
}

/// Drags the slider named `name` from its middle by `by` points, and leaves the button down.
fn drag(harness: &mut Harness<'_>, name: &str, by: f32) {
    let middle = harness.get_by_role_and_label(Role::Slider, name).rect().center();
    harness.drag_at(middle);
    harness.run();
    harness.hover_at(middle + egui::vec2(by, 0.0));
    harness.run();
}

#[test]
fn a_slider_sets_its_value_while_it_is_dragged_and_leaves_a_written_one_alone() {
    let form = Rc::new(RefCell::new(form()));
    let shown = Rc::clone(&form);
    let mut harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
        shown.borrow_mut().ui(ui, None);
    });
    harness.run();
    let module = form.borrow().value(GROUP, "asymmetry").and_then(serde_json::Value::as_f64).expect("a number");
    drag(&mut harness, "Slide Asymmetry", 20.0);
    let dragged = form.borrow().value(GROUP, "asymmetry").and_then(serde_json::Value::as_f64).expect("a number");
    assert!(dragged > module, "{dragged} is not above {module} before the button is up");
    assert_eq!(form.borrow().own()[GROUP], json!({ "asymmetry": dragged }));

    let past = json!({ GROUP: { "asymmetry": module * 1e4 } });
    let past = past.as_object().expect("groups").clone().into_iter().collect();
    harness.drop_at(egui::Pos2::ZERO);
    harness.run();
    form.borrow_mut().set_own(past);
    harness.run();
    let kept = form.borrow().value(GROUP, "asymmetry").and_then(serde_json::Value::as_f64);
    assert_eq!(kept, Some(module * 1e4), "a value past the ends of the slider stays");
}

#[test]
fn an_optional_number_has_a_slider_once_it_is_set() {
    const FIT: &str = "tech.vhrd.scopewright-steps.fit";
    let form = Rc::new(RefCell::new(form_of("fit")));
    let shown = Rc::clone(&form);
    let mut harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
        shown.borrow_mut().ui(ui, None);
    });
    harness.run();
    assert!(harness.query_by_label("Slide Noise").is_none(), "there is no number to slide");
    form.borrow_mut().set(FIT, "noise", Some(json!(50.0)));
    harness.run();
    let noise = |form: &RefCell<ModuleForm>| form.borrow().value(FIT, "noise").and_then(serde_json::Value::as_f64).expect("a number");
    drag(&mut harness, "Slide Noise", 10.0);
    let first = noise(&form);
    assert!(first > 50.0, "{first}");
    harness.run();
    assert_eq!(noise(&form), first, "a pointer at rest leaves the value alone");
}

#[test]
fn a_count_with_a_unit_has_a_slider() {
    const SMOOTH: &str = "tech.vhrd.scopewright-steps.smooth";
    let form = Rc::new(RefCell::new(form_of("smooth")));
    let shown = Rc::clone(&form);
    let mut harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
        shown.borrow_mut().ui(ui, None);
    });
    harness.run();
    let before = form.borrow().values().expect("its own values");
    drag(&mut harness, "Slide Window", 10.0);
    assert!(form.borrow().own()[SMOOTH].get("window").is_some(), "the rows of the window are set");
    assert_ne!(form.borrow().values().expect("a value of the type"), before);
}
