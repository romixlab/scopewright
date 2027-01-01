//! What the app saves across versions (PLAT-81): the state the last releases wrote reads whole, and a part that does not
//! read costs only itself.
//!
//! The fixtures hold made data that the code of those releases wrote: the storage of an app with a few tiles open, and
//! each widget's own state. A new release adds one; a widget that saves something new gets it in there.

use crate::ui::{MemStorage, Settled, app_saved};
use egui_kittest::Harness;
use scopewright::app::Settings;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use ve_widget::Widget;

/// The releases and what they wrote.
const RELEASES: [(&str, &str); 2] = [
    ("0.36.1", include_str!("../fixtures/saved/0.36.1.json")),
    ("0.37.0-beta.2", include_str!("../fixtures/saved/0.37.0-beta.2.json")),
];
/// The widgets no release has yet: each goes into the fixture of the first one that has it.
const UNRELEASED: [&str; 11] = [
    "CameraWidget",
    "ChartWidget",
    "DataWidget",
    "LayoutTextWidget",
    "LogicWidget",
    "OrientationWidget",
    "PanelFileWidget",
    "RobotWidget",
    "SpiWidget",
    "StagePanel",
    "TerminalWidget",
];
/// The shell's keys of the desks, and of what did not read.
const DESKS: &str = "ve_app_shell";
const UNREAD: &str = "ve_shell_unread";

#[derive(serde::Deserialize)]
struct Fixture {
    storage: BTreeMap<String, String>,
    widgets: Vec<Value>,
}

fn fixtures() -> impl Iterator<Item = (&'static str, Fixture)> {
    RELEASES
        .into_iter()
        .map(|(release, text)| (release, serde_json::from_str(text).expect("a fixture")))
}

fn start(storage: BTreeMap<String, String>) -> Harness<'static, Settled> {
    app_saved(Some(Box::leak(Box::new(MemStorage(storage.into_iter().collect())))))
}

fn save(h: &mut Harness<'static, Settled>) -> MemStorage {
    let mut storage = MemStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    storage
}

/// Asserts that every value of `old` is in `new` at the same place; a field more is fine.
fn holds(new: &Value, old: &Value, at: &str) {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => {
            for (key, value) in old {
                let new = new.get(key).unwrap_or_else(|| panic!("{at}/{key} is gone"));
                holds(new, value, &format!("{at}/{key}"));
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            assert_eq!(old.len(), new.len(), "{at}");
            for (n, (value, new)) in old.iter().zip(new).enumerate() {
                holds(new, value, &format!("{at}/{n}"));
            }
        }
        _ => assert_eq!(old, new, "{at}"),
    }
}

#[test]
fn every_widget_the_last_releases_saved_reads_whole() {
    for (release, fixture) in fixtures() {
        assert!(fixture.widgets.len() > 10, "{release}");
        for old in fixture.widgets {
            let at = format!("{release} {}", old["type"]);
            let widget: Box<dyn Widget> = serde_json::from_value(old.clone()).unwrap_or_else(|e| panic!("{at}: {e}"));
            holds(&serde_json::to_value(&widget).expect("saves"), &old, &at);
        }
    }
}

/// The widgets the app links that no fixture has: each needs its saved state in the fixture of the next release.
#[test]
fn every_widget_that_can_be_opened_is_in_a_fixture() {
    let kinds: Vec<Value> = fixtures().flat_map(|(_, f)| f.widgets).map(|w| w["type"].clone()).collect();
    for info in ve_app::registered_widgets() {
        let kind = (info.spawn_fn)().typetag_name();
        let is_known = kinds.contains(&json!(kind)) || UNRELEASED.contains(&kind);
        assert!(is_known, "{kind} is in no fixture of tests/fixtures/saved");
    }
}

#[test]
fn the_storage_of_the_last_releases_opens_whole() {
    for (release, fixture) in fixtures() {
        let mut h = start(fixture.storage.clone());
        assert!(!save(&mut h).0.contains_key(UNREAD), "{release}: something did not read");
        let now = save(&mut h);
        let settings: Settings = eframe::get_value(&now, eframe::APP_KEY).expect("the settings");
        assert_eq!(settings.projects_folder.as_deref(), Some("/data/bench runs".as_ref()), "{release}");
        assert_eq!(settings.audio_folder.as_deref(), Some("/data/sound".as_ref()), "{release}");
        assert_eq!(settings.last_release.as_deref(), Some("0.36.0"), "{release}");

        let json = |text: &String| serde_json::from_str::<Value>(text).expect("JSON");
        let (mut old, new) = (json(&fixture.storage[DESKS]), json(&now.0[DESKS]));
        // a start is on a new empty session, and the timeline moves to it; its places are in the test of the widgets
        let desks = old["desks"].as_object_mut().expect("owners").values_mut();
        for desk in desks.flat_map(|pages| pages.as_object_mut().expect("pages").values_mut()) {
            for slot in desk["widgets"]["slots"].as_array_mut().expect("slots") {
                slot["widget"].as_object_mut().expect("a widget").remove("places");
            }
        }
        holds(&new["desks"], &old["desks"], release);
    }
}

/// The code page a person chose for LabSpec files is one of this PC: it outlives the app (DATA-13).
#[test]
fn the_code_page_chosen_last_is_kept() {
    let (_, mut fixture) = fixtures().next().expect("one");
    let settings = "(labspec_code_page:Some(\"Windows1251\"))";
    fixture.storage.insert(eframe::APP_KEY.to_owned(), settings.to_owned());
    let read: Settings = eframe::get_value(&save(&mut start(fixture.storage)), eframe::APP_KEY).expect("the settings");
    assert_eq!(read.labspec_code_page.as_deref(), Some("Windows1251"));
}

#[test]
fn a_setting_that_does_not_read_costs_only_itself() {
    let (_, mut fixture) = fixtures().next().expect("one");
    let settings = "(projects_folder:Some(\"/data/runs\"),audio_folder:7,last_release:Some(\"0.36.0\"),theme:\"night\")";
    fixture.storage.insert(eframe::APP_KEY.to_owned(), settings.to_owned());
    let mut h = start(fixture.storage);
    let told = h.state().app().shell().messages().len();
    let now = save(&mut h);
    let read: Settings = eframe::get_value(&now, eframe::APP_KEY).expect("the settings");
    assert_eq!(read.projects_folder.as_deref(), Some("/data/runs".as_ref()));
    assert_eq!((read.audio_folder, read.last_release.as_deref()), (None, Some("0.36.0")));
    assert!(told > 0, "the person is told");
    assert!(now.0.values().any(|text| text.contains("night")), "a newer version's setting is kept");
}

/// What a scopewright on egui 0.36 left when it quit: a tile in a window of its own, the panel on the right open and the
/// light theme. All of it opens on the egui of this version.
#[test]
fn what_an_app_on_egui_0_36_saved_opens() {
    let text = include_str!("../fixtures/saved/egui-0.36.json");
    let storage: BTreeMap<String, String> = serde_json::from_str(text).expect("a map of keys to texts");
    let memory: egui::Memory = eframe::get_value(&MemStorage(storage.clone().into_iter().collect()), "egui").expect("egui's memory reads");
    assert_eq!(memory.options.theme_preference, egui::ThemePreference::Light);

    let mut h = start(storage.clone());
    h.ctx.memory_mut(|now| *now = memory);
    h.run_steps(4);
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    let now = save(&mut h);
    assert!(!now.0.contains_key(UNREAD), "something did not read");
    let json = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
    let mut old = json(&storage[DESKS]);
    // a start is on a new empty session, and the timeline moves to it
    let timeline = &mut old["desks"]["session 1"]["session"]["widgets"]["slots"][0]["widget"];
    timeline.as_object_mut().expect("the timeline").remove("places");
    holds(&json(&now.0[DESKS])["desks"], &old["desks"], "desks");
    holds(&json(&now.0["ve_shell"]), &json(&storage["ve_shell"]), "the look");
}
