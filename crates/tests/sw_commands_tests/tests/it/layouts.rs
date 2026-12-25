//! The layouts through the gate: the person saves and loads them; an agent's layout files reach as far as the
//! settings `agents.*` let them (AI-9).

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::project::{at, reach};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    DataPathOwned, DataPlaceOwned, DataRefOwned, RoleOwned, RunId, SeriesChannel, SessionId, SourceRefOwned, TrackId, TrackPair, TrackRef,
    WidgetSourceOwned,
};
use sw_devices_api::Hub as _;
use sw_layouts_api::{LayoutError, Layouts as _};
use sw_session_api::{Project as _, Session as _};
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
    let widget = layouts
        .open_widget(&cx, text("terminal"), None, None, None, None)
        .await
        .expect("a known kind")
        .widget;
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
async fn the_widgets_of_the_current_layout_are_listed_in_the_order_they_opened() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let source = WidgetSourceOwned::Device(SourceRefOwned { role: RoleOwned(text("pw0")), path: text("uart[0]") });
    let first = layouts
        .open_widget(&cx, text("terminal"), Some(source.clone()), None, None, None)
        .await
        .expect("a known kind")
        .widget;
    let second = layouts
        .open_widget(&cx, text("terminal"), Some(source), None, None, None)
        .await
        .expect("a known kind")
        .widget;
    assert_eq!(second.instance, 1, "a second terminal on the same source");
    let listed = layouts.widgets(&cx).await.expect("readable").into_inner();
    assert_eq!(listed, [first.clone(), second.clone()]);

    layouts.close_widget(&cx, first).await.expect("open");
    assert_eq!(layouts.widgets(&cx).await.expect("readable").into_inner(), [second]);
}

#[tokio::test(start_paused = true)]
async fn a_widget_on_a_track_keeps_its_track_through_a_save_and_a_load() {
    let track = TrackRef { run: RunId { record: [5; 16], nonce: 9 }, track: TrackId(42) };
    keeps_its_source_through_a_save_and_a_load(WidgetSourceOwned::Track(track)).await;
}

#[tokio::test(start_paused = true)]
async fn a_widget_on_two_channels_keeps_both_through_a_save_and_a_load() {
    let side = |nonce, channel| SeriesChannel {
        run: RunId { record: [5; 16], nonce },
        track: TrackId(42),
        channel,
    };
    let pair = TrackPair { x: side(9, 0), y: side(10, 1) };
    keeps_its_source_through_a_save_and_a_load(WidgetSourceOwned::Pair(pair)).await;
}

#[tokio::test(start_paused = true)]
async fn a_widget_on_an_entry_of_data_keeps_it_through_a_save_and_a_load() {
    for place in [DataPlaceOwned::Project, DataPlaceOwned::Pc, DataPlaceOwned::Attached(text("lab"))] {
        let at = DataRefOwned { place, path: DataPathOwned(text("data/sweeps/efficiency")) };
        keeps_its_source_through_a_save_and_a_load(WidgetSourceOwned::Data(at)).await;
    }
}

/// Opens a widget on `source`, saves the layout, closes the widget and loads the layout: the widget is back on `source`.
async fn keeps_its_source_through_a_save_and_a_load(source: WidgetSourceOwned) {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let opened = layouts
        .open_widget(&cx, text("terminal"), Some(source.clone()), None, None, None)
        .await
        .expect("a known kind")
        .widget;
    assert_eq!(opened.source, Some(source));
    layouts.save(&cx, text("cracks")).await.expect("a new name");
    layouts.close_widget(&cx, opened.clone()).await.expect("open");
    layouts.load(&cx, text("cracks")).await.expect("saved");
    assert_eq!(layouts.widgets(&cx).await.expect("readable").into_inner(), [opened], "bound to the same source");
}

#[tokio::test(start_paused = true)]
async fn a_name_that_names_a_path_is_refused() {
    let bench = Bench::new();
    let saved = bench.served.layouts().save(&Bench::person(), text("../escape")).await;
    assert!(matches!(saved, Err(CallError::Common(_))), "an invalid argument: {saved:?}");
    assert!(!bench.root.path().join("escape.json").exists(), "nothing written beside the folder");
}

#[tokio::test(start_paused = true)]
async fn an_agents_export_stays_in_the_layouts_folder_by_default() {
    let bench = Bench::new();
    bench.served.layouts().save(&Bench::person(), text("a")).await.expect("a new name");
    let outside = bench.root.path().join("outside.json");
    let elsewhere = bench.root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("a folder");
    std::fs::create_dir_all(bench.root.path().join("layouts")).expect("the layouts folder");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, bench.root.path().join("layouts/link")).expect("a link");
    let absolute = outside.to_str().expect("a UTF-8 scratch path");
    for path in ["../outside.json", absolute, "link/outside.json"] {
        let exported = agent_exports(&bench, "a", path).await;
        assert!(matches!(exported, Err(CallError::Api(LayoutError::PathRefused))), "{path}: {exported:?}");
    }
    assert!(!outside.exists(), "nothing written outside the layouts folder");
    assert!(!elsewhere.join("outside.json").exists(), "nothing written through the link");

    agent_exports(&bench, "a", "for-anna.json").await.expect("inside the layouts folder");
    assert!(bench.root.path().join("layouts").join("for-anna.json").exists());
}

#[tokio::test(start_paused = true)]
async fn an_agent_exports_anywhere_with_write_anywhere() {
    let bench = Bench::new();
    reach(&bench, (false, true));
    bench.served.layouts().save(&Bench::person(), text("a")).await.expect("a new name");
    let outside = bench.root.path().join("outside.json");
    agent_exports(&bench, "a", outside.to_str().expect("a UTF-8 scratch path"))
        .await
        .expect("a write anywhere");
    assert!(outside.exists(), "the agent's absolute path, as given");
    agent_exports(&bench, "a", "../beside.json").await.expect("a write anywhere");
    assert!(bench.root.path().join("beside.json").exists(), "relative to the layouts folder");
}

#[tokio::test(start_paused = true)]
async fn an_agent_imports_anywhere_by_default() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    layouts.save(&Bench::person(), text("a")).await.expect("a new name");
    for name in ["b", "c"] {
        let file = bench.root.path().join(format!("{name}.json"));
        layouts
            .export(&Bench::person(), text("a"), text(file.to_str().expect("text")))
            .await
            .expect("a person's path");
    }
    let absolute = bench.root.path().join("b.json");
    assert_eq!(agent_imports(&bench, absolute.to_str().expect("text")).await.expect("a read anywhere"), "b");
    assert_eq!(agent_imports(&bench, "../c.json").await.expect("a read anywhere"), "c");
}

#[tokio::test(start_paused = true)]
async fn an_agent_imports_only_from_the_layouts_folder_without_read_anywhere() {
    let bench = Bench::new();
    reach(&bench, (false, true));
    let layouts = bench.served.layouts();
    layouts.save(&Bench::person(), text("a")).await.expect("a new name");
    let outside = bench.root.path().join("b.json");
    let path = outside.to_str().expect("a UTF-8 scratch path");
    layouts.export(&Bench::person(), text("a"), text(path)).await.expect("a person's path");

    for out in ["../b.json", path] {
        let imported = agent_imports(&bench, out).await;
        assert!(matches!(imported, Err(CallError::Api(LayoutError::PathRefused))), "{out}: {imported:?}");
    }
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

/// The session's roles: name, device and pin.
async fn roles(bench: &Bench) -> Vec<(String, Option<String>, bool)> {
    let roles = bench.served.hub().roles(&Bench::person()).await.expect("readable").into_inner();
    let shown = |binding: &sw_api_types::RoleBindingOwned| {
        let device = binding.device.as_ref().map(|key| key.0.to_string());
        (binding.role.0.to_string(), device, binding.pinned)
    };
    roles.iter().map(shown).collect()
}

#[tokio::test(start_paused = true)]
async fn a_layout_brings_back_its_pinned_roles() {
    let bench = Bench::new();
    let (b1, _device) = plug(&bench, "B1");
    let (hub, cx) = (bench.served.hub(), Bench::person());
    hub.bind(&cx, role("bench-left"), key(&b1)).await.expect("a device found");
    hub.pin(&cx, role("bench-left"), true).await.expect("bound");
    bench.served.layouts().save(&cx, text("bench")).await.expect("a new name");
    let file = std::fs::read_to_string(bench.root.path().join("layouts/saved/bench.json")).expect("saved");
    assert!(file.contains("\"pin\": \"B1\""), "the pin is in the file: {file}");

    hub.remove(&cx, role("bench-left")).await.expect("a role");
    assert_eq!(roles(&bench).await, vec![("portwright0".to_owned(), Some(b1.clone()), false)], "named on arrival");
    bench.served.layouts().load(&cx, text("bench")).await.expect("saved");
    let back = roles(&bench).await;
    assert!(back.contains(&("bench-left".to_owned(), Some(b1), true)), "pinned to B1 again: {back:?}");
}

#[tokio::test(start_paused = true)]
async fn a_pinned_role_of_a_layout_waits_for_its_device() {
    let bench = Bench::new();
    let (cx, layouts) = (Bench::person(), bench.served.layouts());
    let (b1, _device) = plug(&bench, "B1");
    bench.served.hub().bind(&cx, role("bench-left"), key(&b1)).await.expect("a device found");
    bench.served.hub().pin(&cx, role("bench-left"), true).await.expect("bound");
    layouts.save(&cx, text("bench")).await.expect("a new name");
    bench.served.hub().remove(&cx, role("bench-left")).await.expect("a role");
    bench.hub.unplug(&b1);
    let (b2, _device) = plug(&bench, "B2");

    layouts.load(&cx, text("bench")).await.expect("saved");
    let waiting = roles(&bench).await;
    assert!(waiting.contains(&("bench-left".to_owned(), None, true)), "B2 is not its device: {waiting:?}");
    assert!(
        waiting.iter().any(|(_, device, _)| device.as_deref() == Some(b2.as_str())),
        "B2 has a role of its own"
    );
}

/// A shell in memory: its arrangement, the arrangements it was given, and whether it answers at all.
#[derive(Default)]
struct FakeShell {
    now: std::sync::Mutex<serde_json::Value>,
    arranged: std::sync::Mutex<Vec<serde_json::Value>>,
    /// The projects' arrangements handed over, by session.
    projects: std::sync::Mutex<Vec<(SessionId, serde_json::Value)>>,
    hung: bool,
}

impl sw_commands::Arranger for FakeShell {
    fn arrangement(&self) -> wire_weaver::call::BoxFuture<'static, Option<serde_json::Value>> {
        let now = self.now.lock().expect("not poisoned").clone();
        if self.hung {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move { Some(now) })
    }

    fn arrange(&self, arrangement: serde_json::Value) {
        self.arranged.lock().expect("not poisoned").push(arrangement);
    }

    fn project_arrangement(&self, _id: SessionId) -> wire_weaver::call::BoxFuture<'static, Option<serde_json::Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, id: SessionId, arrangement: serde_json::Value) {
        self.projects.lock().expect("not poisoned").push((id, arrangement));
    }
}

/// A project saved where a window shows it keeps that window's arrangement, and an open hands it to the window that
/// will show it (PLAT-8).
#[tokio::test(start_paused = true)]
async fn a_project_keeps_its_windows_arrangement_and_opens_with_it() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("laid_out.wwt");
    let cx = Bench::person();
    {
        let bench = Bench::on_files();
        let shell = Arc::new(FakeShell::default());
        *shell.now.lock().expect("not poisoned") = serde_json::json!({"desks": {"session": ["event-table"]}});
        bench.commands.use_arranger(shell);
        bench.served.session().project().save_as(&cx, at(&file)).await.expect("saved");
    }

    let bench = Bench::on_files();
    let shell = Arc::new(FakeShell::default());
    bench.commands.use_arranger(shell.clone());
    let opened = bench.served.session().open(&cx, at(&file)).await.expect("opened");
    let projects = shell.projects.lock().expect("not poisoned").clone();
    assert_eq!(
        projects,
        vec![(opened, serde_json::json!({"desks": {"session": ["event-table"]}}))],
        "once, for its session"
    );
    assert!(shell.arranged.lock().expect("not poisoned").is_empty(), "the app's other windows stay as they are");
}

/// A shell that notes whether a project is still being opened when its arrangement comes.
struct Noting {
    commands: sw_commands::Commands,
    opening: std::sync::Mutex<Vec<(SessionId, bool)>>,
}

impl sw_commands::Arranger for Noting {
    fn arrangement(&self) -> wire_weaver::call::BoxFuture<'static, Option<serde_json::Value>> {
        Box::pin(async { Some(serde_json::json!({"desks": {}})) })
    }

    fn arrange(&self, _arrangement: serde_json::Value) {}

    fn project_arrangement(&self, _id: SessionId) -> wire_weaver::call::BoxFuture<'static, Option<serde_json::Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, id: SessionId, _arrangement: serde_json::Value) {
        self.opening.lock().expect("not poisoned").push((id, self.commands.opens(id)));
    }
}

/// The layout of a project comes before its first frame, while the empty session it replaces is still there; a project
/// with a window of its own waits for the end of the opening, so the main window is not left on that one (PLAT-73).
#[tokio::test(start_paused = true)]
async fn a_layout_comes_while_its_project_opens_and_the_untitled_one_is_gone_after() {
    let bench = Bench::on_files();
    let shell = Arc::new(Noting {
        commands: bench.commands.clone(),
        opening: std::sync::Mutex::default(),
    });
    bench.commands.use_arranger(shell.clone());
    let (cx, session) = (Bench::person(), bench.served.session());
    let file = bench.root.path().join("laid_out.wwt");
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    session.project().close(&cx).await.expect("nothing to save");
    let left = session.current(&cx).await.expect("readable").id;
    session.tab(&cx, left).await.expect("a tab");
    let opened = session.open(&cx, at(&file)).await.expect("opened");
    assert_eq!(*shell.opening.lock().expect("not poisoned"), [(opened, true)], "once, before the opening ends");
    assert!(!bench.commands.opens(opened), "the opening has ended");
    assert!(bench.commands.session_info(left).is_none(), "the untitled project is gone");
}

/// A save whose window does not answer keeps the project's data all the same, with the layout it had.
#[tokio::test(start_paused = true)]
async fn a_project_saves_when_its_window_does_not_answer() {
    let kept = tempfile::tempdir().expect("a scratch folder");
    let bench = Bench::on_files();
    bench.commands.use_arranger(Arc::new(FakeShell { hung: true, ..FakeShell::default() }));
    let saved = bench.served.session().project().save_as(&Bench::person(), at(&kept.path().join("hung.wwt"))).await;
    assert!(saved.is_ok(), "saved without a layout: {saved:?}");
}

#[tokio::test(start_paused = true)]
async fn a_layout_keeps_the_shells_arrangement_and_gives_it_back() {
    let bench = Bench::new();
    let shell = Arc::new(FakeShell::default());
    *shell.now.lock().expect("not poisoned") = serde_json::json!({"page": "devices"});
    bench.commands.use_arranger(shell.clone());
    let (cx, layouts) = (Bench::person(), bench.served.layouts());
    layouts.save(&cx, text("devices")).await.expect("a new name");

    *shell.now.lock().expect("not poisoned") = serde_json::json!({"page": "session"});
    layouts.load(&cx, text("devices")).await.expect("saved");
    let arranged = shell.arranged.lock().expect("not poisoned").clone();
    assert_eq!(arranged, vec![serde_json::json!({"page": "devices"})], "the saved arrangement, once");
}

#[tokio::test(start_paused = true)]
async fn a_layout_without_an_arrangement_leaves_the_shell() {
    let bench = Bench::new();
    let (cx, layouts) = (Bench::person(), bench.served.layouts());
    layouts.save(&cx, text("headless")).await.expect("a new name, saved with no shell");
    let shell = Arc::new(FakeShell::default());
    bench.commands.use_arranger(shell.clone());
    layouts.load(&cx, text("headless")).await.expect("saved");
    assert!(shell.arranged.lock().expect("not poisoned").is_empty(), "nothing to arrange");
}

#[tokio::test(start_paused = true)]
async fn a_save_gives_up_on_a_shell_that_does_not_answer() {
    let bench = Bench::new();
    bench.commands.use_arranger(Arc::new(FakeShell { hung: true, ..FakeShell::default() }));
    let saved = bench.served.layouts().save(&Bench::person(), text("never")).await;
    assert!(matches!(saved, Err(CallError::Unavailable(_))), "{saved:?}");
    let listed = bench.served.layouts().list(&Bench::person()).await.expect("readable");
    assert!(listed.is_empty(), "nothing saved");
}

#[tokio::test(start_paused = true)]
async fn an_agent_exports_a_layout_file_alone() {
    let bench = Bench::new();
    bench.served.layouts().save(&Bench::person(), text("a")).await.expect("a new name");
    let folder = bench.root.path().join("layouts");
    for name in ["notes.md", ".a.json", ".kept/a.json"] {
        let refused = agent_exports(&bench, "a", name).await;
        assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument, {name}: {refused:?}");
        assert!(!folder.join(name).exists(), "{name}");
    }
    agent_exports(&bench, "a", "for-anna").await.expect("a name without an extension");
    assert!(folder.join("for-anna.json").is_file(), "takes the one of a layout");
}
