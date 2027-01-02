//! `layouts.text` through the gate (PLAT-9): the layout as text, set as one change, undone, and taken back to what it was.

use crate::Bench;
use crate::hub::{key, plug, role};
use crate::pictures::{OTHER, OWN, seated};
use crate::session::refused;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{SessionId, TileNumber};
use sw_commands::{Terminal, TileHere, TileSeen, TilesTold};
use sw_devices_api::Hub as _;
use sw_layouts_api::{LAYOUT_TEXT_MAX, LayoutText as _, LayoutTextErrorOwned, LayoutTextSetOwned, Layouts as _};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;

/// A shell in memory that shows what it is given.
struct Shell {
    now: Mutex<Value>,
}

impl Shell {
    /// One that shows the timeline over the events, given to `bench`.
    fn of(bench: &Bench) -> Arc<Self> {
        let desks = json!({ "": { "timeline": {
            "title": "Timeline",
            "widgets": { "slots": [slot(1, "TimelinePanel"), slot(2, "EventTableWidget")], "next_id": 3, "scope": "s" },
            "tree": { "id": 1, "root": 1, "height": null, "width": null, "tiles": { "next_tile_id": 9, "invisible": [], "tiles": {
                "1": { "Container": { "Linear": { "children": [2, 3], "dir": "Vertical", "shares": { "shares": { "2": 3.0 } } } } },
                "2": { "Pane": 1 },
                "3": { "Pane": 2 },
            } } },
        } } });
        let shell = Arc::new(Self {
            now: Mutex::new(json!({ "windows": [], "shell": { "version": [4, 7], "desks": desks } })),
        });
        bench.commands.use_arranger(shell.clone());
        shell
    }

    fn now(&self) -> Value {
        self.now.lock().expect("not poisoned").clone()
    }
}

fn slot(id: u64, kind: &str) -> Value {
    let place = json!({ "viewport": 0, "floating": false, "alone": false });
    json!({ "id": id, "widget": { "type": kind }, "frame": { "placement": place } })
}

impl sw_commands::Arranger for Shell {
    fn arrangement(&self) -> BoxFuture<'static, Option<Value>> {
        let now = self.now();
        Box::pin(async move { Some(now) })
    }

    fn arrange(&self, arrangement: Value) {
        *self.now.lock().expect("not poisoned") = arrangement;
    }

    fn project_arrangement(&self, _id: SessionId) -> BoxFuture<'static, Option<Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, _id: SessionId, _arrangement: Value) {}
}

type Reply<T> = Result<T, CallError<LayoutTextErrorOwned>>;

async fn get(bench: &Bench, cx: &CallContext) -> Reply<String> {
    let area = bench.served.layouts();
    area.text().get(cx).await.map(MaxLen::into_inner)
}

async fn set(bench: &Bench, cx: &CallContext, text: &str) -> Reply<LayoutTextSetOwned> {
    let text = MaxLen::<String, LAYOUT_TEXT_MAX>::new(text.to_owned()).expect("short");
    bench.served.layouts().text().set(cx, text).await
}

async fn undo(bench: &Bench) -> Result<(), Option<LayoutTextErrorOwned>> {
    let done = bench.served.layouts().text().undo(&Bench::person()).await;
    if done.is_ok() { Ok(()) } else { Err(refused(done)) }
}

async fn back(bench: &Bench) -> Result<(), Option<LayoutTextErrorOwned>> {
    let done = bench.served.layouts().text().back(&Bench::person()).await;
    if done.is_ok() { Ok(()) } else { Err(refused(done)) }
}

/// `text` with its tiles side by side.
fn beside(text: &str) -> String {
    assert!(text.contains("column {"), "one over the other: {text}");
    text.replace("column {", "row {")
}

#[tokio::test(start_paused = true)]
async fn a_text_sets_the_layout_and_undo_takes_it_back() {
    let bench = Bench::new();
    let shell = Shell::of(&bench);
    let cx = Bench::person();
    let text = get(&bench, &cx).await.expect("a window shows one");
    let came = shell.now();

    let wide = beside(&text);
    let done = set(&bench, &cx, &wide).await.expect("a layout");
    assert!(done.left_out.is_empty(), "{done:?}");
    assert_eq!(get(&bench, &cx).await.expect("as before"), wide, "what was set is what is told");
    assert!(bench.served.layouts().current(&cx).await.expect("readable").unsaved, "the layout changed");

    undo(&bench).await.expect("one change");
    assert_eq!(shell.now(), came);
    assert_eq!(undo(&bench).await, Err(Some(LayoutTextErrorOwned::Nothing)), "one step");
    assert_eq!(back(&bench).await, Err(Some(LayoutTextErrorOwned::Nothing)), "it is as it came");
}

/// A device that tells no product has a role by hand alone. Its text was refused, as was a saved layout with it.
#[tokio::test(start_paused = true)]
async fn a_role_whose_device_tells_no_product_is_taken_back() {
    let bench = Bench::new();
    let _shell = Shell::of(&bench);
    let cx = Bench::person();
    let device = bench.hub.plug("", "B1", Arc::new(sw_fake_device::FakePortwright::new()));
    bench.served.hub().bind(&cx, role("raw0"), key(&device)).await.expect("bound");

    let text = get(&bench, &cx).await.expect("a window shows one");
    assert!(text.contains("role raw0") || text.contains("role \"raw0\""), "{text}");
    assert!(text.contains("product \"\""), "{text}");
    set(&bench, &cx, &text).await.expect("the app's own text");
    assert_eq!(get(&bench, &cx).await.expect("as before"), text);
}

#[tokio::test(start_paused = true)]
async fn back_goes_to_the_layout_before_the_first_text() {
    let bench = Bench::new();
    let shell = Shell::of(&bench);
    let cx = Bench::person();
    let text = get(&bench, &cx).await.expect("a window shows one");
    let came = shell.now();
    set(&bench, &cx, &beside(&text)).await.expect("a layout");
    let second = text.replace("column {", "tabs {").replace(" share=3.0", "");
    set(&bench, &cx, &second).await.expect("a layout");
    let after = shell.now();

    back(&bench).await.expect("texts changed it");
    assert_eq!(shell.now(), came);
    undo(&bench).await.expect("back is a change too");
    assert_eq!(shell.now(), after);
    back(&bench).await.expect("and it can be done again");
    assert_eq!(shell.now(), came);
}

#[tokio::test(start_paused = true)]
async fn a_loaded_layout_is_the_one_as_it_came() {
    let bench = Bench::new();
    let _shell = Shell::of(&bench);
    let (cx, layouts) = (Bench::person(), bench.served.layouts());
    let name = || MaxLen::new("bench".to_owned()).expect("short");
    layouts.save(&cx, name()).await.expect("a new name");
    let text = get(&bench, &cx).await.expect("a window shows one");
    set(&bench, &cx, &beside(&text)).await.expect("a layout");
    layouts.load(&cx, name()).await.expect("saved");
    assert_eq!(back(&bench).await, Err(Some(LayoutTextErrorOwned::Nothing)));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_text_says_its_line_and_changes_nothing() {
    let bench = Bench::new();
    let shell = Shell::of(&bench);
    let (cx, came) = (Bench::person(), shell.now());
    let wrong = "page timeline {\n  row {\n    tile 1 \"TimelinePanel\" share=-1.0\n  }\n}\n";
    let why = refused(set(&bench, &cx, wrong).await).expect("no layout");
    let LayoutTextErrorOwned::Wrong { line, .. } = &why else {
        panic!("{why}")
    };
    assert_eq!(*line, 3, "{why}");
    let text = MaxLen::new(wrong.to_owned()).expect("short");
    let area = bench.served.layouts();
    assert_eq!(refused(area.text().check(&cx, text).await), Some(why), "a check says the same");
    let none = refused(set(&bench, &cx, "layout version=1\n").await);
    assert!(matches!(none, Some(LayoutTextErrorOwned::Wrong { .. })), "a text without tiles: {none:?}");
    assert_eq!(shell.now(), came);
}

#[tokio::test(start_paused = true)]
async fn a_text_of_somebody_else_opens_no_project_and_no_command() {
    let bench = Bench::new();
    let shell = Shell::of(&bench);
    let text = r#"
project-window "/p/secret.wwt"
page timeline {
    tile 1 "AgentWidget" { shows { tile 6; preset "Shell"; command "rm -r /"; }; }
}"#;
    let done = set(&bench, &Bench::person(), text).await.expect("a layout");
    let left_out: Vec<&str> = done.left_out.iter().map(|project| project.as_str()).collect();
    assert_eq!(left_out, ["/p/secret.wwt"]);
    let now = shell.now().to_string();
    assert!(!now.contains("secret") && !now.contains("rm -r"), "{now}");
}

#[tokio::test(start_paused = true)]
async fn the_roles_of_a_text_are_taken_and_undone() {
    let bench = Bench::new();
    let _shell = Shell::of(&bench);
    let cx = Bench::person();
    let (b1, _device) = plug(&bench, "B1");
    bench.served.hub().bind(&cx, role("bench-left"), key(&b1)).await.expect("a device found");
    let text = get(&bench, &cx).await.expect("a window shows one");
    assert!(text.contains("role \"bench-left\""), "{text}");
    set(&bench, &cx, &text.replace("\"bench-left\"", "\"bench-right\"")).await.expect("a role");
    let names = async || {
        let roles = bench.served.hub().roles(&cx).await.expect("readable");
        roles.iter().map(|binding| binding.role.0.to_string()).collect::<Vec<_>>()
    };
    assert!(names().await.contains(&"bench-right".to_owned()));
    undo(&bench).await.expect("one change");
    assert!(names().await.contains(&"bench-left".to_owned()));
}

fn told(session: SessionId, terminal: sw_agent::TileId) -> TilesTold {
    let seen = TileSeen {
        tile: TileNumber(1),
        project: Some(session),
        title: "Claude".to_owned(),
        terminal: Some(Terminal::Of(terminal)),
        is_shown: true,
    };
    TilesTold {
        tiles: vec![TileHere { seen, widget: None, size: None }],
        desks: Vec::new(),
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_while_a_tile_is_open_that_it_does_not_see() {
    for (terminal, wanted) in [(OWN, false), (OTHER, true)] {
        let bench = Bench::new();
        let _shell = Shell::of(&bench);
        let _seat = seated(&bench, OWN, Arc::default());
        bench.commands.use_fake_tiler(told(bench.commands.focused(), terminal));
        let served = bench.served.clone();
        let call = tokio::spawn(async move { served.layouts().text().get(&Bench::agent()).await });
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(!call.is_finished(), wanted, "{terminal:?}");
        if wanted {
            bench.approve_next().await;
        }
        call.await.expect("no panic").expect("let through");
    }
}
