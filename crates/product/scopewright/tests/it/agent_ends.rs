//! No agent that works ends unasked (AI-25): not with its tile or the app, and not when a layout takes its tile
//! away. A project that closes ends none. The agents are shell scripts in a real pseudo terminal, which start to work once the test says so.

use eframe::App as _;
use egui::{Key, Modifiers, ViewportCommand, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use sw_agent::TileId;
use sw_agent_ui::{AgentWidget, tile_of};
use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use crate::keep::{FRAMES_MAX, close_window, until, while_drawn, window_commands};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::tabs::{at, focused, two_projects};
use crate::ui::{Settled, app_on, rail_button};

/// The app under test.
type App = Harness<'static, Settled>;

/// The answers of the question.
const END: &str = "End them and close";
const KEEP: &str = "Keep open";

/// The longest a program or the app may take for one thing.
const WAIT_MAX: Duration = Duration::from_secs(20);

/// What an agent does at the hang-up.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HangUp {
    Ends,
    Ignores,
}

/// The heading of the question before `what` closes.
fn heading(what: &str) -> String {
    format!("End the agents and close {what}?")
}

/// Whether any question about agents is open.
pub(crate) fn is_asked(h: &App) -> bool {
    h.query_all_by_label_contains("End the agents and close").next().is_some()
}

/// The text on the agent's screen; empty while no tile shows it.
pub(crate) fn screen(h: &App) -> String {
    // the agent panel's button has the name too, and no text of its own
    h.query_all_by_label("Terminal")
        .find_map(|screen| screen.accesskit_node().value())
        .unwrap_or_default()
}

/// The tiles of agents in the main window.
pub(crate) fn tiles(h: &App) -> Vec<TileId> {
    h.state().app().shell().widgets().filter_map(tile_of).collect()
}

/// Opens an agent's tile in the main window and starts a script in it, whose files lie in `folder`; its tile.
pub(crate) fn start(h: &mut App, session: &TestSession, files: (&Path, HangUp)) -> TileId {
    start_in(h, session, files, |h| {
        h.state_mut().app_mut().shell_mut().open_widget(Box::new(AgentWidget::default()));
    })
}

/// [start], in the tile that `open` opens.
fn start_in(h: &mut App, session: &TestSession, (folder, hang_up): (&Path, HangUp), open: impl Fn(&mut App)) -> TileId {
    let trap = if hang_up == HangUp::Ignores { "trap '' HUP" } else { ":" };
    let files = folder.display();
    let script = format!(
        "{trap}\necho $$ > '{files}/pid'\necho ready\nwhile [ ! -e '{files}/go' ]; do sleep 0.05; done\n\
         printf '\\033]7501;state=working\\033\\\\'\necho at work\nsleep 60\nsleep 60\n"
    );
    let file = folder.join("agent.sh");
    std::fs::write(&file, script).expect("the scratch folder takes it");

    session.commands().agents().keep_projects_in(folder.join("projects"));
    open(h);
    until(h, "the start page looked at this PC", |h| {
        h.query_by_label("Command line").is_some() && h.query_all_by_label_contains("looking for the programs").next().is_none()
    });
    h.get_by_label("Command line").focus();
    h.run_steps(2);
    h.get_by_label("Command line").type_text(&format!("/bin/sh '{}'", file.display()));
    h.run_steps(2);
    rail_button(h, "Command").scroll_to_me();
    h.run_steps(4);
    rail_button(h, "Command").click();
    until(h, "the script's first line", |h| screen(h).contains("ready"));
    session.commands().agents().seats().first().expect("it runs").tile
}

/// The agent whose files lie in `folder` starts to work.
pub(crate) fn go(folder: &Path) {
    std::fs::write(folder.join("go"), "").expect("the scratch folder takes it");
}

/// [start], and the agent works; its tile.
fn start_working(h: &mut App, session: &TestSession, (folder, hang_up): (&Path, HangUp)) -> TileId {
    let tile = start(h, session, (folder, hang_up));
    go(folder);
    until(h, "the agent works", |_| session.commands().agents().working().len() == 1);
    assert!(!is_asked(h), "nothing closes yet");
    tile
}

/// Whether the script whose files lie in `folder` still runs.
fn runs(folder: &Path) -> bool {
    let pid = std::fs::read_to_string(folder.join("pid")).expect("the script wrote it");
    let mut kill = Command::new("/bin/sh");
    kill.args(["-c", "kill -0 \"$1\"", "sh", pid.trim()]).stderr(Stdio::null());
    kill.status().expect("a shell starts").success()
}

/// Waits for the question before `what` closes and answers it with `answer`.
fn answer(h: &mut App, what: &str, answer: &str) {
    let heading = heading(what);
    until(h, &heading, |h| h.query_by_label(&heading).is_some());
    h.get_by_label(answer).click();
    until(h, "the question closes", |h| !is_asked(h));
}

/// `close` asks before `what` closes: "Keep open" leaves the agent and its tile, "End them and close" ends both.
fn asks_each_time(h: &mut App, session: &TestSession, (tile, what): (TileId, &str), close: impl Fn(&mut App)) {
    let agents = session.commands().agents();
    close(h);
    answer(h, what, KEEP);
    assert_eq!(tiles(h), [tile], "its tile is there");
    assert!(screen(h).contains("at work"), "and shows the same program: {}", screen(h));
    assert_eq!(agents.working().len(), 1, "which works on");

    close(h);
    answer(h, what, END);
    until(h, "its tile closes", |h| tiles(h).is_empty());
    assert_eq!(agents.seats(), [], "and it was asked to end");
}

/// Saves the layout as `name` while `h` draws the app.
fn save_layout(h: &mut App, session: &TestSession, name: &str) {
    let name = MaxLen::new(name.to_owned()).expect("short");
    while_drawn(h, session.served().layouts().save(&CallContext::local(), name)).expect("a new name");
}

/// Picks Reset layout in the command palette. The person leaves the terminal first: its program gets Ctrl K there.
fn reset_layout(h: &mut App) {
    h.ctx.memory_mut(|memory| memory.focused().inspect(|&id| memory.surrender_focus(id)));
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    assert!(h.state().app().shell().chrome().palette_open(), "Ctrl K opens the palette");
    h.event(egui::Event::Text("Reset layout".to_owned()));
    h.run_steps(4);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

/// Presses the close button in the tab of the agent's tile.
fn close_tab(h: &mut App) {
    let mut named = h.query_all_by_label_contains("Command");
    let tab = named.find(|node| node.accesskit_node().toggled().is_some()).expect("the tile's tab").rect();
    drop(named);
    h.hover_at(tab.center());
    h.run_steps(2);
    let mut buttons = h.query_all_by_label("Close").map(|node| node.rect().center());
    let close = buttons.find(|at| tab.contains(*at)).expect("the tab's close button");
    drop(buttons);
    h.drag_at(close);
    h.step();
    h.drop_at(close);
    h.step();
}

/// Picks Close session in the File menu.
pub(crate) fn close_project(h: &mut App) {
    h.get_by_label("File").click();
    h.run_steps(2);
    rail_button(h, "Close session").click();
    h.step();
}

#[test]
fn a_layout_that_loads_asks_before_a_working_agent_ends() {
    let (root, files) = (tempfile::tempdir().expect("a scratch folder"), tempfile::tempdir().expect("another"));
    let session = on_files(root.path());
    let mut h = app_on(session.clone());
    save_layout(&mut h, &session, "bare");
    let tile = start_working(&mut h, &session, (files.path(), HangUp::Ends));
    asks_each_time(&mut h, &session, (tile, "the tile"), |_| {
        let name = MaxLen::new("bare".to_owned()).expect("short");
        block_on(session.served().layouts().load(&CallContext::local(), name)).expect("saved");
    });
}

#[test]
fn reset_layout_asks_before_a_working_agent_ends() {
    let files = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let tile = start_working(&mut h, &session, (files.path(), HangUp::Ends));
    asks_each_time(&mut h, &session, (tile, "the tile"), reset_layout);
}

#[test]
fn an_idle_agent_ends_with_its_tile_unasked() {
    let files = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    start(&mut h, &session, (files.path(), HangUp::Ends));
    reset_layout(&mut h);
    until(&mut h, "it ends once no tile came", |h| {
        assert!(!is_asked(h), "nothing is lost with it");
        session.commands().agents().seats().is_empty()
    });
    assert_eq!(tiles(&h), [], "its tile stays away");
}

#[test]
fn a_tile_asks_before_its_working_agent_ends() {
    let files = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let tile = start_working(&mut h, &session, (files.path(), HangUp::Ends));
    asks_each_time(&mut h, &session, (tile, "the tile"), close_tab);
}

#[test]
fn a_project_closes_unasked_and_its_working_agent_runs_on() {
    let files = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let tile = start_working(&mut h, &session, (files.path(), HangUp::Ends));
    close_project(&mut h);
    until(&mut h, "the agent has no project", |_| session.commands().working_project(tile).session().is_none());
    for _ in 0..FRAMES_MAX {
        assert!(!is_asked(&h), "nothing ends with it");
        h.step();
    }
    assert_eq!(tiles(&h), [tile], "its tile is there");
    assert!(screen(&h).contains("at work") && runs(files.path()), "with the same program: {}", screen(&h));
}

/// The quit asks, stays on "Keep open", and after "End them and close" waits for a program that ignores the hang-up.
#[test]
fn a_quit_asks_and_waits_until_the_agents_are_gone() {
    let files = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    start_working(&mut h, &session, (files.path(), HangUp::Ignores));

    close_window(&mut h);
    assert!(window_commands(&h).contains(&ViewportCommand::CancelClose), "the window stays to ask");
    answer(&mut h, "Scopewright", KEEP);
    for _ in 0..FRAMES_MAX {
        assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the app stays open");
        h.step();
    }
    assert_eq!(session.commands().agents().working().len(), 1, "the agent works on");

    close_window(&mut h);
    let heading = heading("Scopewright");
    until(&mut h, &heading, |h| h.query_by_label(&heading).is_some());
    h.get_by_label(END).click();
    until(&mut h, "the window closes", |h| window_commands(h).contains(&ViewportCommand::Close));
    assert!(runs(files.path()), "the program goes on until the app exits");
    h.state_mut().on_exit();
    assert!(!runs(files.path()), "the app exits after its program");
}

/// A project in a window of its own on a hidden workspace: only the app's logic runs, no window is drawn.
#[test]
fn an_agent_in_a_hidden_window_is_known_to_work() {
    let (root, files) = (tempfile::tempdir().expect("a scratch folder"), tempfile::tempdir().expect("another"));
    let session = two_projects(root.path());
    let mut h = app_on(session.clone());
    let bench = block_on(session.served().session().open(&CallContext::local(), at(&root.path().join("bench.wwt")))).expect("opened");
    until(&mut h, "the bench's tab, focused", |h| focused(h, "bench"));
    let ctx = h.ctx.clone();
    h.state_mut().app_mut().move_out(bench, None);
    until(&mut h, "the bench in its own window", |h| {
        h.state().app().windowed() == [bench] && h.query_all_by_label(crate::agent_panel::PANEL).count() == 2
    });
    start_in(&mut h, &session, (files.path(), HangUp::Ends), |h| {
        crate::agent_panel::press(h, crate::agent_panel::PANEL, 1);
        crate::agent_panel::press(h, crate::agent_panel::ALL, 0);
    });
    assert!(tiles(&h).is_empty(), "its tile is in the bench's window");

    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().minimized = Some(true);
    h.step();
    assert_eq!(session.commands().agents().working(), [], "it waits for the test");
    go(files.path());
    let mut frame = eframe::Frame::_new_kittest();
    let deadline = Instant::now() + WAIT_MAX;
    while session.commands().agents().working().is_empty() {
        assert!(Instant::now() < deadline, "the app hears that the agent works");
        h.state_mut().logic(&ctx, &mut frame);
        std::thread::sleep(Duration::from_millis(10));
    }
}
