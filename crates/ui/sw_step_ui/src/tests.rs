//! What a view does that no pointer reaches in a test of the window: drawn settings, and a page that a run holds.

use super::*;
use egui_kittest::Harness;
use eventfull_dataset::{Column, Columns, Conditions, HeldTable, Role, TableSource, Values};
use serde_json::json;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_modules::InUse;
use sw_plot_ui::DrawnOn;
use sw_session_host::{HeldTasks, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_api::prelude::MaxLen;

const GROUP: &str = "tech.vhrd.scopewright-steps.baseline";

fn table() -> OpenTable {
    let shift = Column::number("shift", "1/cm").role(Role::Independent);
    let columns = Columns::new(vec![shift, Column::number("counts", "")]).expect("two columns");
    let places: Vec<f64> = (0..50).map(f64::from).collect();
    let counts = places.iter().map(|place| 100.0 + place).collect();
    let cells = vec![Values::Numbers(places), Values::Numbers(counts)];
    let source: Arc<dyn TableSource> = Arc::new(HeldTable::new(columns, Conditions::default(), cells).expect("cells that fit"));
    let path = DataPathOwned(MaxLen::new("data/curve".to_owned()).expect("a short path"));
    OpenTable::new(DataRefOwned { place: DataPlaceOwned::Project, path }, source)
}

/// The view of the app's own baseline.
fn baseline() -> StepView {
    let module = InUse::own().steps.remove(0);
    let step = module.offers.iter().position(|step| step.id == "baseline").expect("the app has a baseline");
    StepView::new(vec![table()], module, step).expect("the step is there")
}

fn reader() -> Reader {
    let (runtime, _) = Runtime::manual(Wake::None, Settings::default());
    Reader::new(runtime, Arc::new(HeldTasks::new("sw-data-read", Arc::new(Threads))))
}

/// The regions left out as the plot of `work` takes them.
fn left_out(view: &StepView, work: &Work) -> Option<DrawnOn> {
    let ground = ground(&view.subject, &view.choice, &view.layers, &view.drawings.all);
    let setting = view.drawings.all.first().expect("the regions left out");
    ground.drawable((0, setting), &view.form, &work.plot)
}

#[test]
fn a_drawn_setting_goes_into_the_plot_and_into_the_run() {
    let mut view = baseline();
    let work = view.begun(&reader());
    let before = view.question().expect("all is chosen");
    let empty = left_out(&view, &work).expect("the plot goes along the shift");
    assert!(empty.value.is_empty(), "nothing is drawn yet");
    assert_eq!(empty.value.unit(), "1/cm", "what is drawn next is on this axis");
    assert_eq!(empty.items_max, view.drawings.all[0].items_max);

    view.form
        .set(GROUP, "left_out", Some(json!({ "unit": "1/cm", "regions": [{ "from": 10.0, "to": 20.0 }] })));
    view.settings = view.form.values();
    let drawn = left_out(&view, &work).expect("the plot goes along the shift");
    assert_eq!(drawn.value.len(), 1);
    assert_ne!(view.question().expect("all is chosen"), before, "it is another run");
}

#[test]
fn what_was_drawn_in_another_unit_has_no_handles() {
    let mut view = baseline();
    let work = view.begun(&reader());
    view.form
        .set(GROUP, "left_out", Some(json!({ "unit": "nm", "regions": [{ "from": 10.0, "to": 20.0 }] })));
    assert!(left_out(&view, &work).is_none());
}

#[test]
fn a_page_that_a_run_holds_waits_for_the_end_of_a_drag() {
    let mut view = baseline();
    view.follows_drag = false;
    let reader = reader();
    let frame = move |ui: &mut Ui, view: &mut StepView| {
        view.ui(ui, &reader);
    };
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(900.0, 600.0))
        .build_ui_state(frame, view);
    h.run_steps(2);
    let first = h.state().asked.clone().expect("the first run was asked");

    let at = egui::pos2(450.0, 300.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(at));
    h.event(button(true));
    h.run_steps(1);
    h.state_mut().form.set(GROUP, "width", Some(json!(5000.0)));
    let values = h.state().form.values();
    h.state_mut().settings = values;
    h.run_steps(2);
    assert_eq!(h.state().asked.as_ref(), Some(&first), "nothing new while the pointer is down");
    h.event(button(false));
    h.run_steps(2);
    assert_ne!(h.state().asked.as_ref(), Some(&first), "the setting of the drag's end runs");
}
