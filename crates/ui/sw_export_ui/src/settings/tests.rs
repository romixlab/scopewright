//! The rows of a module the app has never seen, drawn from the model its settings group gives.

use super::*;
use crate::layers::text;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_module_trial_api::SETTINGS_MODEL;
use serde_json::{Value, json};
use sw_api::sw_session_api::ExportUnfitOwned;
use sw_api_types::ww_si::Count;
use ww_api::prelude::MaxLen;

const TRIAL: &str = "test.trial";
const SIZE: egui::Vec2 = egui::vec2(640.0, 640.0);

struct Window {
    own: Groups,
    drafts: Drafts,
    below: Below,
    groups: Vec<GroupForm>,
    format: ExportFormatOwned,
    told: Option<ExportPreviewOwned>,
}

fn groups(value: Value) -> Groups {
    match value {
        Value::Object(groups) => groups,
        other => panic!("no object: {other}"),
    }
}

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

fn form(id: &str, shared: bool) -> GroupForm {
    GroupForm::new((id.to_owned(), format!("Label of {id}")), shared, Ok(SETTINGS_MODEL))
}

/// The window over the settings of a module the app does not know, and `project`'s.
fn window(project: Value) -> Window {
    let defaults = json!({ "separator": ";", "digits": null, "header": true, "ending": "Lf", "pause": "1 s" });
    Window {
        own: Groups::new(),
        drafts: Drafts::new(),
        below: Below {
            module: groups(json!({ TRIAL: defaults, "shared.lines": defaults, "test.other": defaults })),
            program: groups(json!({ TRIAL: { "ending": "CrLf" } })),
            project: groups(project),
        },
        groups: vec![form(TRIAL, false)],
        format: ExportFormatOwned {
            id: short("test.trial/lines"),
            says_label: short("Trial lines"),
            says_about: short("Lines of a trial"),
            extension: short("txt"),
            groups: MaxLen::new(vec![short(TRIAL)]).expect("one group"),
        },
        told: None,
    }
}

fn told(refused: Option<ExportUnfitOwned>, dropped: Vec<ExportUnfitOwned>) -> ExportPreviewOwned {
    ExportPreviewOwned {
        title: short("Trial"),
        columns_total: Count::new(0),
        rows_total: None,
        columns: MaxLen::default(),
        rows: MaxLen::default(),
        facts: MaxLen::default(),
        says_losses: MaxLen::default(),
        says_refused: refused,
        dropped: MaxLen::new(dropped).expect("few"),
    }
}

fn unfit(field: &str, reason: &str) -> ExportUnfitOwned {
    ExportUnfitOwned { group: short(TRIAL), field: short(field), reason: short(reason) }
}

fn draw(ui: &mut Ui, window: &mut Window) {
    let given = Given {
        groups: &window.groups,
        below: &window.below,
        format: &window.format,
        told: window.told.as_ref(),
    };
    if let Some(project) = rows(ui, (&mut window.own, &mut window.drafts), given) {
        window.below.project = project;
    }
}

fn shown_in(window: Window) -> Harness<'static, Window> {
    let mut h = Harness::builder().with_size(SIZE).wgpu().build_ui_state(draw, window);
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    h
}

fn click(h: &mut Harness<'_, Window>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

fn write(h: &mut Harness<'_, Window>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, label).type_text(text);
    h.run_steps(4);
}

fn is_off(h: &Harness<'_, Window>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn an_unknown_module_gets_a_row_for_each_setting() {
    let mut start = window(json!({ TRIAL: { "digits": 3 } }));
    start.own = groups(json!({ TRIAL: { "separator": "|" } }));
    start.told = Some(told(Some(unfit("separator", "The separator is in the names too")), Vec::new()));
    let mut h = shown_in(start);
    for name in ["Separator", "Digits", "Header", "Ending", "Pause"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name} has a row");
    }
    for layer in ["this export", "project", "program", "module"] {
        assert!(h.query_all_by_label(layer).next().is_some(), "a value comes from: {layer}");
    }
    h.get_by_label("0 to 255");
    h.get_by_label("The separator is in the names too");
    h.snapshot_options("export_settings", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_tooltip_says_what_a_setting_is_its_unit_range_and_default() {
    let start = window(json!({}));
    let of = |name: &str| {
        let group = start.groups.first().expect("the group");
        let fields = group.fields.as_ref().expect("a form");
        let row = fields.rows.iter().find(|row| row.name == name).expect("a row");
        about(fields, row, fields.in_force(TRIAL, row, &[(Layer::Module, &start.below.module)]).as_ref())
    };
    assert_eq!(of("Pause"), "The time between two lines, with its unit.\n\nUnit: s\nDefault: 1 s");
    let digits = of("Digits");
    assert!(digits.ends_with("Range: 0 to 255\nDefault: none"), "{digits}");
    assert!(of("Separator").ends_with("Default: ;"), "{}", of("Separator"));
}

#[test]
fn a_change_is_of_this_export_and_goes_back() {
    let mut h = shown_in(window(json!({})));
    assert!(is_off(&h, "Reset Separator"), "nothing sets it");
    write(&mut h, "Pause", "5 ms");
    assert_eq!(text(&h.state().own), r#"{"test.trial":{"pause":"5 ms"}}"#);
    click(&mut h, "Reset Pause");
    assert_eq!(text(&h.state().own), "", "the value of the module is in force again");
    // the program says CrLf: Lf is a value of this export
    click(&mut h, "Lf");
    assert_eq!(text(&h.state().own), r#"{"test.trial":{"ending":"Lf"}}"#);
    click(&mut h, "Reset Ending");
    assert_eq!(text(&h.state().own), "");
}

#[test]
fn a_reset_of_the_projects_setting_changes_the_project() {
    let mut h = shown_in(window(json!({ TRIAL: { "digits": 3, "gone": 1 }, "tech.vhrd.mf4": { "a": 1 } })));
    h.get_by_label_contains("gone: The project sets it");
    click(&mut h, "Reset Digits");
    let left = Value::Object(h.state().below.project.clone());
    assert_eq!(left, json!({ "tech.vhrd.mf4": { "a": 1 } }), "the field no module has went with the change");
}

#[test]
fn what_is_no_value_stays_written_and_is_not_taken() {
    let mut h = shown_in(window(json!({})));
    write(&mut h, "Pause", "5 V");
    h.get_by_label("This is no value: the export takes the last one that was");
    assert_eq!(text(&h.state().own), "");
    click(&mut h, "Reset Pause");
    assert!(h.query_by_label_contains("This is no value").is_none(), "it was taken back");
}

#[test]
fn a_shared_group_the_format_does_not_use_is_off_and_one_of_another_module_is_not_listed() {
    let mut start = window(json!({}));
    start.groups = vec![form("shared.lines", true), form("test.other", false)];
    let h = shown_in(start);
    h.get_by_label("Label of shared.lines");
    assert!(
        h.get_by_role_and_label(Role::TextInput, "Separator").accesskit_node().is_disabled(),
        "the format does not use the shared group"
    );
    assert!(h.query_all_by_label("Trial lines does not use it").next().is_some(), "it says why");
    assert!(h.query_by_label("Label of test.other").is_none(), "a group of another module");
}

#[test]
fn a_dropped_setting_is_named_at_its_field_or_its_group() {
    let mut start = window(json!({}));
    let dropped = vec![
        unfit("pause", "In the settings of the program: no time"),
        unfit("old", "the module has no such field"),
    ];
    start.told = Some(told(None, dropped));
    let h = shown_in(start);
    h.get_by_label("In the settings of the program: no time");
    h.get_by_label("old: the module has no such field");
}

#[test]
fn the_settings_of_a_module_that_is_not_installed_are_kept_until_removed() {
    let start = window(json!({ TRIAL: { "digits": 3, "gone": 1 }, "tech.vhrd.mf4": { "level": 9 } }));
    let own = groups(json!({ TRIAL: { "separator": "|" } }));
    let saved = json!({ TRIAL: { "digits": 3, "separator": "|" }, "tech.vhrd.mf4": { "level": 9 } });
    assert_eq!(Value::Object(kept(&own, &start.below, &start.groups)), saved);
    let untouched = kept(&Groups::new(), &start.below, &start.groups);
    assert_eq!(untouched, start.below.project, "a group that did not change keeps the field no module has");
    let mut h = shown_in(start);
    h.get_by_label("Settings of tech.vhrd.mf4, not installed");
    click(&mut h, "Remove Settings of tech.vhrd.mf4, not installed");
    assert!(!h.state().below.project.contains_key("tech.vhrd.mf4"), "the person removed them");
    assert!(h.state().below.project.contains_key(TRIAL), "the others stay");
}

#[test]
fn a_model_without_a_form_gives_the_reason() {
    let mut start = window(json!({}));
    start.groups = vec![GroupForm::new((TRIAL.to_owned(), "Trial".to_owned()), false, Ok(&[0xff; 8]))];
    let h = shown_in(start);
    h.get_by_label_contains("The settings of Trial cannot be shown");
}
