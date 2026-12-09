//! The layouts through the gate: the person saves and loads them; an agent's layout files stay in the layouts
//! folder (AI-9).

use crate::Bench;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_layouts_api::{LayoutError, Layouts as _};
use sw_view_api::View as _;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// The agent's `layouts.export(name, path)`, approved by the person.
async fn agent_exports(bench: &Bench, name: &str, path: &str) -> Result<(), CallError<LayoutError>> {
    let served = Arc::clone(&bench.served);
    let (name, path) = (text(name), text(path));
    let call = tokio::spawn(async move { served.layouts().export(&Bench::agent(), name, path).await });
    bench.approve_next().await;
    call.await.expect("the task ends")
}

/// The agent's `layouts.import(path)`, approved by the person.
async fn agent_imports(bench: &Bench, path: &str) -> Result<String, CallError<LayoutError>> {
    let served = Arc::clone(&bench.served);
    let path = text(path);
    let call = tokio::spawn(async move { served.layouts().import(&Bench::agent(), path).await });
    bench.approve_next().await;
    call.await.expect("the task ends").map(|info| info.name.into_inner())
}

#[tokio::test(start_paused = true)]
async fn the_person_saves_and_loads_a_layout() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let widget = layouts.open_widget(&cx, text("terminal"), None).await.expect("a known kind");
    layouts.save(&cx, text("UART debug")).await.expect("a new name");
    let listed = layouts.list(&cx).await.expect("readable").into_inner();
    let [saved] = listed.as_slice() else {
        panic!("one layout: {listed:?}")
    };
    assert_eq!((saved.name.as_str(), saved.current, saved.unsaved), ("UART debug", true, false));

    layouts.close_widget(&cx, widget).await.expect("open");
    assert!(layouts.current(&cx).await.expect("readable").unsaved, "closing changed the layout");
    layouts.load(&cx, text("UART debug")).await.expect("saved");
    assert!(!layouts.current(&cx).await.expect("readable").unsaved, "loaded as saved");
    let view = bench.served.view().get(&cx).await.expect("readable");
    assert_eq!(view.layout.as_ref().map(|name| name.as_str()), Some("UART debug"), "the view names it");
}

#[tokio::test(start_paused = true)]
async fn a_name_that_names_a_path_is_refused() {
    let bench = Bench::new();
    let saved = bench.served.layouts().save(&Bench::person(), text("../escape")).await;
    assert!(matches!(saved, Err(CallError::Common(_))), "an invalid argument: {saved:?}");
    assert!(!bench.root.path().join("escape.json").exists(), "nothing written beside the folder");
}

#[tokio::test(start_paused = true)]
async fn an_agents_export_stays_in_the_layouts_folder() {
    let bench = Bench::new();
    bench.served.layouts().save(&Bench::person(), text("a")).await.expect("a new name");
    let outside = bench.root.path().join("outside.json");
    let absolute = outside.to_str().expect("a UTF-8 scratch path");
    for path in ["../outside.json", absolute] {
        let exported = agent_exports(&bench, "a", path).await;
        assert!(matches!(exported, Err(CallError::Api(LayoutError::PathRefused))), "{path}: {exported:?}");
    }
    assert!(!outside.exists(), "nothing written outside the layouts folder");

    agent_exports(&bench, "a", "for-anna.json").await.expect("inside the layouts folder");
    assert!(bench.root.path().join("layouts").join("for-anna.json").exists());
}

#[tokio::test(start_paused = true)]
async fn an_agent_imports_only_from_the_layouts_folder() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    layouts.save(&Bench::person(), text("a")).await.expect("a new name");
    let outside = bench.root.path().join("b.json");
    let path = outside.to_str().expect("a UTF-8 scratch path");
    layouts.export(&Bench::person(), text("a"), text(path)).await.expect("a person's path");

    let imported = agent_imports(&bench, "../b.json").await;
    assert!(matches!(imported, Err(CallError::Api(LayoutError::PathRefused))), "{imported:?}");
    agent_exports(&bench, "a", "in.json").await.expect("inside the layouts folder");
    assert_eq!(agent_imports(&bench, "in.json").await.expect("inside the layouts folder"), "in");
    let saved: Vec<_> = layouts
        .list(&Bench::person())
        .await
        .expect("readable")
        .iter()
        .map(|info| info.name.to_string())
        .collect();
    assert_eq!(saved, vec!["a", "in"], "the import is saved");
}

#[tokio::test(start_paused = true)]
async fn the_person_exports_anywhere() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    layouts.save(&Bench::person(), text("a")).await.expect("a new name");
    let path = bench.root.path().join("a.json");
    let path = path.to_str().expect("a UTF-8 scratch path");
    layouts.export(&Bench::person(), text("a"), text(path)).await.expect("a person's path");
    let again = layouts.export(&Bench::person(), text("a"), text(path)).await;
    assert!(matches!(again, Err(CallError::Api(LayoutError::Exists))), "never over a file: {again:?}");
}
