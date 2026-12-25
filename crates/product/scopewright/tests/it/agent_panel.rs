//! The Agent panel of the left rail (AI-38): it starts an agent in a tile beside it, goes on with the last one, and opens
//! the start page, in each window. The agents are shell scripts in a real pseudo terminal, which end once the test says so.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_agent::{Here, KeptHere, Preset, Remote, TileId};
use sw_agent_ui::tile_of;
use sw_api::sw_api_types::SessionId;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};
use crate::windows::bench_in_its_window;

type App = Harness<'static, Settled>;

/// The name of the rail's icon.
pub(crate) const PANEL: &str = "Agent";
/// The card of the last one, which is Gemini in these tests.
const LAST: &str = "Go on with Gemini";
/// What the line with the folder and the PC begins with.
const PLACE: &str = "Folder and PC";
pub(crate) const ALL: &str = "All settings";

/// A script in `folder` for each agent the panel starts, so what this PC has installed decides nothing: it prints what it was
/// started with, notes its folder in `ran`, and ends once `go` is in the folder.
fn programs(folder: &Path) -> Here {
    let script = folder.join("agent");
    let text = format!(
        "#!/bin/sh\necho \"started: $*\"\npwd >> '{0}/ran'\nwhile [ ! -e '{0}/go' ]; do sleep 0.05; done\n",
        folder.display()
    );
    std::fs::write(&script, text).expect("the scratch folder takes it");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
    Here {
        programs: ["claude", "codex", "gemini"].map(|name| (name.to_owned(), script.clone())).into(),
        ..Here::default()
    }
}

/// The agents of `session` are kept as `here` in `folder`.
fn keep(session: &TestSession, here: &Here, folder: &Path) {
    let file: PathBuf = folder.join("agents.json");
    here.write(&file).expect("the scratch folder takes it");
    session.commands().agents().keep_in(file);
    session.commands().agents().keep_projects_in(folder.join("projects"));
}

/// Clicks the button `label` of the window `at`: 0 is the main one.
pub(crate) fn press(h: &mut App, label: &str, at: usize) {
    let mut buttons = h.query_all_by_label(label).filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button);
    buttons.nth(at).unwrap_or_else(|| panic!("no button {label} in window {at}")).click();
    drop(buttons);
    h.run_steps(2);
}

/// Whether the button `label` of the window `at` is on.
fn is_on(h: &App, label: &str, at: usize) -> bool {
    let mut buttons = h.query_all_by_label(label).filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button);
    buttons.nth(at).is_some_and(|button| !button.accesskit_node().is_disabled())
}

/// Opens the panel of the window `at`, and waits until it knows the programs.
fn open(h: &mut App, at: usize) {
    press(h, PANEL, at);
    until(h, "the programs of this PC", |h| is_on(h, "Gemini", at));
}

/// Opens the fields of the folder and the PC.
fn open_fields(h: &mut App) {
    h.get_by_label_contains(PLACE).click();
    h.run_steps(2);
}

/// The text on the screens of the agents.
fn screens(h: &App) -> String {
    h.query_all_by_label("Terminal").filter_map(|screen| screen.accesskit_node().value()).collect()
}

/// The numbers of the agent tiles in the main window, `None` for a start page.
fn tiles(h: &App) -> Vec<Option<TileId>> {
    h.state()
        .app()
        .shell()
        .widgets()
        .filter(|widget| widget.typetag_name() == "AgentWidget")
        .map(tile_of)
        .collect()
}

/// The folders the scripts of `folder` started in, in that order.
fn ran(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(folder.join("ran")).unwrap_or_default().lines().map(PathBuf::from).collect()
}

/// `folder` as the shell names it.
fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().expect("it is there")
}

/// The scripts of `folder` end.
fn end(h: &mut App, (session, folder): (&TestSession, &Path)) {
    std::fs::write(folder.join("go"), "").expect("the scratch folder takes it");
    until(h, "the agent ends", |_| session.commands().agents().seats().is_empty());
}

#[test]
fn a_click_starts_an_agent_in_a_tile_beside_the_panel() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    keep(&session, &programs(folder.path()), folder.path());
    let mut h = app_on(session.clone());
    open(&mut h, 0);
    assert!(!is_on(&h, LAST, 0), "nothing ran here yet");
    press(&mut h, "Gemini", 0);
    until(&mut h, "Gemini in its tile", |h| screens(h).contains("started:"));
    let seats = session.commands().agents().seats();
    assert_eq!(
        seats.iter().map(|seat| Some(seat.tile)).collect::<Vec<_>>(),
        tiles(&h),
        "one tile, and it runs there"
    );
    assert!(is_on(&h, "Claude", 0), "the panel stays, for one more");
    let projects = folder.path().join("projects");
    assert_eq!(ran(folder.path()), [real(&projects)], "an untitled project: where the app keeps them, made now");

    press(&mut h, "Claude", 0);
    until(&mut h, "Claude in a second tile", |_| session.commands().agents().seats().len() == 2);
    assert_eq!(tiles(&h).len(), 2);
    end(&mut h, (&session, folder.path()));
}

#[test]
fn the_last_one_goes_on_in_its_own_tile() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    keep(&session, &programs(folder.path()), folder.path());
    let mut h = app_on(session.clone());
    open(&mut h, 0);
    press(&mut h, "Gemini", 0);
    until(&mut h, "Gemini in its tile", |h| screens(h).contains("started:"));
    let tile = tiles(&h);
    assert!(!is_on(&h, LAST, 0), "it still runs");
    end(&mut h, (&session, folder.path()));
    until(&mut h, "the panel offers it", |h| is_on(h, LAST, 0));
    std::fs::remove_file(folder.path().join("go")).expect("it was written");

    press(&mut h, LAST, 0);
    until(&mut h, "it runs again", |_| session.commands().agents().seats().len() == 1);
    until(&mut h, "with its conversation", |h| screens(h).contains("--resume"));
    assert_eq!(tiles(&h), tile, "in the tile it ran in");
    end(&mut h, (&session, folder.path()));
}

#[test]
fn all_settings_opens_one_start_page_with_the_folder_of_the_panel() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    keep(&session, &programs(folder.path()), folder.path());
    let mut h = app_on(session);
    open(&mut h, 0);
    open_fields(&mut h);
    h.get_by_label("Folder").focus();
    h.run_steps(2);
    h.get_by_label("Folder").type_text("/deeper");
    h.run_steps(2);
    press(&mut h, ALL, 0);
    until(&mut h, "the start page", |h| h.query_by_label("Command line").is_some());
    let folders = |h: &App| h.query_all_by_label("Folder").filter_map(|n| n.accesskit_node().value()).collect::<Vec<_>>();
    until(&mut h, "both show the folder typed", |h| {
        let folders = folders(h);
        folders.len() == 2 && folders.iter().all(|folder| folder.contains("/deeper"))
    });
    press(&mut h, ALL, 0);
    h.run_steps(4);
    assert_eq!(tiles(&h), [None], "a second click brings the same one to the front");
}

/// An agent of the project `bench` that ran in the bench's own window and ended, once the panels of both windows offer it.
/// The bench's window lies over the main one, card and all, so the pointer reaches the cards of the bench's window alone.
fn ended_in_the_benchs_window(root: &Path) -> (TestSession, App, SessionId) {
    let (session, mut h, bench) = bench_in_its_window(root);
    keep(&session, &programs(root), root);
    open(&mut h, 0);
    open(&mut h, 1);
    press(&mut h, "Gemini", 1);
    until(&mut h, "Gemini in the bench's window", |h| screens(h).contains("started:"));
    assert_eq!(seated(&session), [bench]);
    assert!(tiles(&h).is_empty(), "the main window has no tile of it");
    assert_eq!(ran(root), [real(root)], "in the folder of the project's file");
    end(&mut h, (&session, root));
    until(&mut h, "both panels offer it", |h| is_on(h, LAST, 0) && is_on(h, LAST, 1));
    std::fs::remove_file(root.join("go")).expect("it was written");
    (session, h, bench)
}

/// The projects of the agents that run.
fn seated(session: &TestSession) -> Vec<SessionId> {
    session.commands().agents().seats().iter().map(|seat| seat.session).collect()
}

#[test]
fn a_projects_own_window_starts_its_agents_in_its_project() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = ended_in_the_benchs_window(root.path());
    press(&mut h, LAST, 1);
    until(&mut h, "it goes on there", |_| seated(&session) == [bench]);
    until(&mut h, "with its conversation", |h| screens(h).contains("--resume"));
    end(&mut h, (&session, root.path()));
}

#[test]
fn the_main_windows_panel_goes_on_in_the_tile_of_another_window() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = ended_in_the_benchs_window(root.path());
    h.query_all_by_label(LAST).next().expect("the main window's card").click_accesskit();
    until(&mut h, "it runs again", |_| !seated(&session).is_empty());
    assert_eq!(seated(&session), [bench], "for the project of its tile");
    until(&mut h, "with its conversation", |h| screens(h).contains("--resume"));
    assert!(tiles(&h).is_empty(), "the main window opened no second tile of it");
    end(&mut h, (&session, root.path()));
}

/// The window that had the tile went, and the tile with it.
#[test]
fn the_main_windows_panel_opens_the_tile_that_no_window_has() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = bench_in_its_window(folder.path());
    let mut here = programs(folder.path());
    let kept = KeptHere {
        preset: Some(Preset::Gemini),
        folder: Some(folder.path().to_owned()),
        ..KeptHere::default()
    };
    here.tiles.insert(TileId(7), kept);
    keep(&session, &here, folder.path());
    press(&mut h, PANEL, 0);
    until(&mut h, "the panel offers it", |h| is_on(h, LAST, 0));
    h.get_by_label(LAST).click_accesskit();
    until(&mut h, "it runs", |_| !seated(&session).is_empty());
    assert_ne!(seated(&session), [bench], "for the project of the window clicked");
    assert_eq!(tiles(&h), [Some(TileId(7))]);
    end(&mut h, (&session, folder.path()));
}

#[test]
fn an_agent_starts_in_the_folder_typed_for_the_project_and_this_pc_keeps_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let work = root.path().join("work");
    std::fs::create_dir(&work).expect("a folder to work in");
    let (session, mut h, _bench) = bench_in_its_window(root.path());
    keep(&session, &programs(root.path()), root.path());
    press(&mut h, PANEL, 1);
    until(&mut h, "the programs of this PC", |h| is_on(h, "Gemini", 0));
    assert!(h.query_by_label("Folder").is_none(), "one line says it until a click");
    open_fields(&mut h);
    let shown = |h: &App| h.query_all_by_label("Folder").filter_map(|n| n.accesskit_node().value()).collect::<Vec<_>>();
    assert_eq!(shown(&h), [root.path().display().to_string()], "the project's own at first");
    h.get_by_label("Folder").focus();
    h.run_steps(2);
    h.key_press(egui::Key::End);
    h.get_by_label("Folder").type_text("/work");
    h.run_steps(2);
    press(&mut h, "Gemini", 0);
    until(&mut h, "it ran there", |_| ran(root.path()) == [real(&work)]);
    until(&mut h, "and it is kept", |_| {
        Here::read(&root.path().join("agents.json")).is_ok_and(|here| here.folder_of(&root.path().join("bench.wwt")) == Some(&work))
    });
    end(&mut h, (&session, root.path()));
}

/// A prompt with a folder of a Nerd Font (U+F115) and a sign: the app's own fonts have neither.
#[test]
fn a_shells_symbols_are_glyphs_in_the_agent_tile() {
    /// The family of the fonts that `ve_terminal` bundles; it adds them once a program prints a symbol.
    const SYMBOLS: &str = "ve-terminal-symbols";
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let here = programs(folder.path());
    let script = folder.path().join("agent");
    let text = std::fs::read_to_string(&script)
        .expect("it was written")
        .replace("started:", "\u{f115} src \u{276f} started:");
    std::fs::write(&script, text).expect("the scratch folder takes it");
    keep(&session, &here, folder.path());
    let mut h = app_on(session.clone());
    open(&mut h, 0);
    press(&mut h, "Gemini", 0);
    until(&mut h, "the prompt", |h| screens(h).contains("\u{f115} src \u{276f}"));
    let family = egui::FontFamily::Name(SYMBOLS.into());
    until(&mut h, "the bundled symbols", |h| {
        h.ctx.fonts(|fonts| fonts.definitions().families.contains_key(&family))
    });
    let font = egui::FontId::new(12.0, family);
    for symbol in ['\u{f115}', '\u{276f}'] {
        assert!(h.ctx.fonts_mut(|fonts| fonts.has_glyph(&font, symbol)), "{symbol:?} is a glyph, not a box");
    }
    end(&mut h, (&session, folder.path()));
}

/// The panel at its first width and dragged narrow and wide, with a last one and another PC.
#[test]
fn panel_snapshots() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock));
    let remote = Remote {
        name: "Codex on build".to_owned(),
        host: "ann@build.example.org".to_owned(),
        preset: Preset::Codex,
        command: "codex".to_owned(),
        folder: "~/bench".to_owned(),
    };
    let last = KeptHere {
        preset: Some(Preset::Gemini),
        folder: Some("/work/portwright/firmware/bring-up".into()),
        used: 1,
        ..KeptHere::default()
    };
    let here = Here {
        tiles: [(TileId(7), last)].into(),
        remotes: vec![remote],
        ..programs(folder.path())
    };
    keep(&session, &here, folder.path());
    // the picture shows it, and nothing starts there
    session.commands().agents().keep_projects_in("/home/ann/Scopewright/projects".into());
    let mut h = app_on(session);
    open(&mut h, 0);
    until(&mut h, "the last one", |h| is_on(h, LAST, 0));
    h.run_steps(8);
    crate::picture::picture(&mut h, "agent_panel");
    for (name, by) in [
        ("agent_panel_wide", egui::Key::ArrowRight),
        ("agent_panel_narrow", egui::Key::ArrowLeft),
    ] {
        resize(&mut h, by);
        crate::picture::picture(&mut h, name);
    }
}

/// Resizes the left panel with the key `by` as far as it goes while open.
fn resize(h: &mut App, by: egui::Key) {
    let width = |h: &App| {
        let edge = h.query_all_by_label_contains("Resize").next().expect("the panel's edge");
        edge.accesskit_node().numeric_value().expect("its width")
    };
    let tokens = ve_theme::Tokens::of(&h.ctx, h.ctx.theme());
    let step = f64::from(tokens.space.xl);
    h.query_all_by_label_contains("Resize").next().expect("the panel's edge").focus();
    h.run_steps(2);
    loop {
        let now = width(h);
        // one step below the least width would fold the panel to its rail
        let is_last = by == egui::Key::ArrowLeft && now - step < f64::from(tokens.chrome.side_panel_min);
        if is_last {
            break;
        }
        h.key_press(by);
        h.run_steps(4);
        if (width(h) - now).abs() < f64::EPSILON {
            break;
        }
    }
    h.run_steps(8);
}
