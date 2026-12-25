//! The tiles of agents belong to the app (AI-25): they stay where they are whichever project the window shows, and those an
//! older version kept in a project become the app's.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use serde_json::{Value, json};
use std::sync::Arc;
use sw_agent::Preset;
use sw_agent_ui::{is_agent, kept_of};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_commands::Arranger;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;

use crate::agent_ends::{HangUp, close_project, is_asked, screen, start, tiles};
use crate::keep::until;
use crate::project_layout::{on_files, quit};
use crate::settled::TestSession;
use crate::tabs::{at, focused, two_projects};
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// Where the agent's screen lies.
fn place(h: &App) -> egui::Rect {
    h.get_by_label("Terminal").rect()
}

#[test]
fn an_agent_keeps_its_place_and_its_program_as_the_project_in_front_changes() {
    let (root, files) = (tempfile::tempdir().expect("a scratch folder"), tempfile::tempdir().expect("another"));
    let session = two_projects(root.path());
    let mut h = app_on(session.clone());
    let area = session.served();
    block_on(area.session().open(&CallContext::local(), at(&root.path().join("bench.wwt")))).expect("opened");
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    let tile = start(&mut h, &session, (files.path(), HangUp::Ends));
    h.run_steps(8);
    let before = place(&h);
    for name in ["empty", "bench"] {
        h.get_by_label(name).click();
        until(&mut h, name, |h| focused(h, name) && screen(h).contains("ready"));
        h.run_steps(8);
        assert_eq!(tiles(&h), [tile], "{name}");
        let now = place(&h);
        assert!(
            (now.min - before.min).length() < 2.0 && (now.max - before.max).length() < 2.0,
            "{name}: {now} was {before}"
        );
    }
    assert_eq!(
        session.commands().working_project(tile).session(),
        Some(session.commands().focused()),
        "it began in the bench"
    );

    close_project(&mut h);
    until(&mut h, "the empty project in front", |h| focused(h, "empty") && screen(h).contains("ready"));
    assert!(!is_asked(&h));
    assert_eq!((tiles(&h), session.commands().agents().seats().len()), (vec![tile], 1), "tile and program stay");
}

/// The project's own tabs as an older version saved them, agents' tiles among them.
struct Old(Value);

impl Arranger for Old {
    fn arrangement(&self) -> BoxFuture<'static, Option<Value>> {
        let old = json!({"tabs": self.0});
        Box::pin(async move { Some(old) })
    }

    fn arrange(&self, _arrangement: Value) {}

    fn project_arrangement(&self, _id: SessionId) -> BoxFuture<'static, Option<Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, _id: SessionId, _arrangement: Value) {}
}

/// Every agent's tile in `saved` tells its program, as older versions kept them.
fn as_old(saved: &mut Value, next: &mut u64) {
    match saved {
        Value::Object(fields) if fields.get("type").is_some_and(|name| name == "AgentWidget") => {
            *next += 1;
            let preset = if *next % 2 == 0 { "claude" } else { "codex" };
            for (key, value) in [
                ("tile", json!(*next)),
                ("preset", json!(preset)),
                ("name", json!(format!("Old {next}"))),
            ] {
                fields.insert(key.to_owned(), value);
            }
        }
        Value::Object(fields) => fields.values_mut().for_each(|value| as_old(value, next)),
        Value::Array(items) => items.iter_mut().for_each(|value| as_old(value, next)),
        _ => {}
    }
}

#[test]
fn agents_an_older_version_kept_in_a_project_move_to_the_app_once_and_start_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("old.wwt");
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    for _ in 0..3 {
        h.state_mut().app_mut().shell_mut().open_widget(Box::new(sw_agent_ui::AgentWidget::default()));
    }
    h.run_steps(4);
    let mut saved = h.state().app().shell().arrangement().expect("readable");
    let mut count = 0;
    as_old(&mut saved, &mut count);
    assert_eq!(count, 3, "{saved}");
    session.commands().use_arranger(Arc::new(Old(saved)));
    block_on(session.served().session().project().save_as(&CallContext::local(), at(&file))).expect("saved");
    quit(h, session);

    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    let kept = |h: &App| -> Vec<_> { h.state().app().shell().widgets().filter(|widget| is_agent(*widget)).filter_map(kept_of).collect() };
    let presets = |h: &App| kept(h).into_iter().filter_map(|kept| kept.preset).collect::<Vec<_>>();
    let open = || block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    open();
    until(&mut h, "one tile a preset", |h| presets(h).len() == 2);
    h.run_steps(8);
    let there = presets(&h);
    assert!(there.contains(&Preset::Claude) && there.contains(&Preset::Codex), "{there:?}");
    assert!(
        kept(&h).iter().all(|kept| !kept.name.starts_with("Old") && kept.tile.is_none_or(|tile| tile.0 > 3)),
        "{:?}",
        kept(&h)
    );
    assert_eq!(session.commands().agents().seats(), [], "nothing starts");

    close_project(&mut h);
    h.run_steps(8);
    assert_eq!(presets(&h).len(), 2, "they are the app's now");
    open();
    h.run_steps(30);
    assert_eq!(presets(&h).len(), 2, "and come over once");
}

/// The layout's file may give a tile any name: what does not show or turns the text around is written out, and a long
/// one ends with `…`, on the tab and in the tile.
#[test]
fn a_tiles_name_from_a_file_is_written_out_and_cut() {
    let name = format!("Claude\u{202e}2{}", "x".repeat(200));
    let widget: sw_agent_ui::AgentWidget =
        serde_json::from_value(json!({"tile": 7, "preset": "claude", "name": name})).expect("a kept tile");
    let mut h = app_on(TestSession::new("roman", [1; 16]));
    h.state_mut().app_mut().shell_mut().open_widget(Box::new(widget));
    h.run_steps(4);
    let shown = format!(r"Claude\u{{202e}}2{}…", "x".repeat(49));
    let titles: Vec<_> = h.state().app().shell().widgets().map(|widget| widget.widget_text().text().to_owned()).collect();
    assert!(titles.contains(&shown), "{titles:?}");
    h.get_by_label(&format!("{shown} is not running"));
}
