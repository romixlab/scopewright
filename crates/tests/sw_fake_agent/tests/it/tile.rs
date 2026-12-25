//! The tile from its presets to its program's end (AI-25, AI-26).

use crate::{Bench, FAKE, until};
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use sw_agent::{Here, Phase, Preset, ShellEnv};
use sw_agent_ui::AgentWidget;
use sw_commands::{Commands, Window};
use sw_session_host::{HeldTasks, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget as _;

/// The agent tile that a project kept as `kept`, as it opens with the project.
pub(crate) fn restored(bench: &Bench, kept: &str) -> Harness<'static, AgentWidget> {
    restored_in(&bench.commands, kept)
}

/// [restored] in the window of `commands`, which also draws its notices.
fn restored_in(commands: &Commands, kept: &str) -> Harness<'static, AgentWidget> {
    let widget: AgentWidget = serde_json::from_str(kept).expect("a kept tile");
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let commands = commands.clone();
    let mut cx = None;
    let ui = move |widget: &mut AgentWidget, ui: &mut egui::Ui| {
        let cx = cx.get_or_insert_with(|| {
            let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
            widget.init(&cx);
            cx
        });
        widget.logic(cx);
        widget.ui(ui, cx, egui::Id::new("tile"));
        sw_panels::notice::show(ui.ctx());
    };
    let mut h = sw_ui_testkit::settled(egui::vec2(760.0, 480.0), manual, ui, widget);
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// Two agent tiles side by side in one window.
fn pair(bench: &Bench) -> Harness<'static, [AgentWidget; 2]> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let commands = bench.commands.clone();
    let mut cx = None;
    let ui = move |widgets: &mut [AgentWidget; 2], ui: &mut egui::Ui| {
        let cx = cx.get_or_insert_with(|| {
            let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
            widgets.iter_mut().for_each(|widget| widget.init(&cx));
            cx
        });
        ui.columns(2, |columns| {
            for (at, (column, widget)) in columns.iter_mut().zip(widgets).enumerate() {
                widget.logic(cx);
                widget.ui(column, cx, egui::Id::new(("tile", at)));
            }
        });
    };
    let mut h = sw_ui_testkit::settled(egui::vec2(1400.0, 1000.0), manual, ui, Default::default());
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// The answer of `call`, whose work runs on other threads.
fn answer<T>(call: impl Future<Output = T>) -> T {
    let mut call = pin!(call);
    until("the answer of a call", || match call.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => Some(answer),
        Poll::Pending => None,
    })
}

/// A second window of `bench` that shows a second project.
fn second_project(bench: &Bench) -> Window {
    let window = bench.commands.window().expect("a window opens");
    let person = window.commands().caller();
    let first = answer(person.session().current(&person.cx())).expect("a project");
    let second = answer(person.session().new(&person.cx(), first.name)).expect("room for one more");
    assert_eq!((bench.commands.focused(), window.commands().focused()), (first.id, second));
    window
}

/// A bench on this PC that has a Gemini: a script that repeats what it is typed. The work called `held` waits.
fn with_gemini(held: &'static str) -> (Bench, Arc<HeldTasks>) {
    let tasks = Arc::new(HeldTasks::new(held, Arc::new(Threads)));
    let bench = Bench::on(tasks.clone());
    let gemini = bench.folder.path().join("gemini");
    std::fs::write(&gemini, "#!/bin/sh\nexec cat\n").expect("a scratch file");
    std::fs::set_permissions(&gemini, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
    let file = bench.folder.path().join("agents.json");
    let here = Here {
        programs: [("gemini".to_owned(), gemini)].into(),
        ..Here::default()
    };
    here.write(&file).expect("a scratch file");
    bench.commands.agents().keep_in(file);
    (bench, tasks)
}

/// Clicks the button `label` of the tile `at` in the window, scrolled to.
pub(crate) fn press<S>(h: &mut Harness<'_, S>, label: &str, at: usize) {
    let button = |h: &Harness<'_, S>, act: fn(&egui_kittest::Node<'_>)| {
        act(&h.get_all_by_label(label).nth(at).expect("one in each tile"));
    };
    button(h, |button| button.scroll_to_me());
    h.run_steps(4);
    button(h, |button| button.click());
    h.run_steps(2);
}

pub(crate) fn is_off(h: &Harness<'_, AgentWidget>, button: &str) -> bool {
    h.get_by_label(button).accesskit_node().is_disabled()
}

/// The text on the tile's screen; empty while there is none.
pub(crate) fn screen(h: &Harness<'_, AgentWidget>) -> String {
    h.query_by_label("Terminal").and_then(|screen| screen.accesskit_node().value()).unwrap_or_default()
}

/// The tab's title.
fn title(h: &Harness<'_, AgentWidget>) -> String {
    h.state().widget_text().text().to_owned()
}

/// Waits until the page looked at this PC.
pub(crate) fn looked(h: &mut Harness<'_, AgentWidget>) {
    until("the programs of this PC", || {
        h.step();
        (h.query_all_by_label_contains("looking for the programs").count() == 0).then_some(())
    });
}

/// Starts `line` with Command. The page is longer than the tile on a PC without agents, so it is scrolled as needed.
pub(crate) fn command(h: &mut Harness<'_, AgentWidget>, line: &str) {
    looked(h);
    h.get_by_label("Command line").focus();
    h.run_steps(2);
    h.get_by_label("Command line").type_text(line);
    h.run_steps(2);
    h.get_by_label("Command").scroll_to_me();
    h.run_steps(4);
    h.get_by_label("Command").click();
}

/// Starts the fake agent with Command, and waits for its prompt.
pub(crate) fn start_fake(h: &mut Harness<'_, AgentWidget>) {
    command(h, FAKE);
    until("the program's prompt", || {
        h.step();
        screen(h).contains("ready").then_some(())
    });
}

/// Hands the program `line` and presses Enter in its terminal.
pub(crate) fn enter(bench: &Bench, h: &mut Harness<'_, AgentWidget>, line: &str) {
    let tile = bench.commands.agents().seats().first().expect("a program runs").tile;
    bench.commands.agents().tell(tile, line).expect("it takes a line");
    h.get_by_label("Terminal").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

#[test]
fn a_typed_command_runs_in_the_tile_and_says_how_it_ended() {
    let bench = Bench::new();
    let mut h = bench.tile();
    assert!(is_off(&h, "Command"), "no command line is typed");
    assert_eq!(h.state().frame_spec().icon, None, "no program has a sign yet");
    start_fake(&mut h);
    assert!(h.state().frame_spec().icon.is_some(), "the tab shows the program's sign");
    assert!(h.query_by_label("Look again").is_none(), "the terminal took the presets' place");
    assert_eq!(bench.commands.agents().seats().len(), 1, "it sits in the session's table");

    enter(&bench, &mut h, "quit 3");
    until("the end in the tile", || {
        h.step();
        h.query_by_label_contains("ended with exit code 3").map(drop)
    });
    assert!(screen(&h).contains("ready"), "its text stays");
    h.step(); // it may have ended between the tile's look at it and its drawing
    assert!(title(&h).ends_with(", failed"), "{}", title(&h));
    assert!(is_off(&h, "Resume"), "the app knows no conversation of a command");
    assert!(!is_off(&h, "Start again"));

    h.get_by_label("Start again").click();
    until("the second program", || {
        h.step();
        h.query_by_label("Start again").is_none().then_some(())
    });
    assert_eq!(bench.commands.agents().seats().len(), 1, "it took the seat of the first");
}

#[test]
fn another_program_brings_the_presets_back() {
    let bench = Bench::new();
    let mut h = bench.tile();
    start_fake(&mut h);
    enter(&bench, &mut h, "quit 0");
    until("the end in the tile", || {
        h.step();
        h.query_by_label("Another program").map(drop)
    });
    h.get_by_label("Another program").click();
    h.run_steps(3);
    assert!(h.query_by_label("Look again").is_some());
    assert_eq!(title(&h), "Agent");
}

#[test]
fn every_preset_is_shown_and_one_not_found_says_so() {
    let bench = Bench::new();
    let mut h = bench.tile();
    looked(&mut h);
    let env = ShellEnv::ask();
    let path = env.variables.get("PATH").map(std::ffi::OsStr::new);
    for preset in [Preset::Claude, Preset::Codex, Preset::Gemini] {
        let name = preset.name();
        let program = preset.program().expect("an agent has a program");
        let is_there = sw_agent::find(program, path, None).is_ok();
        assert_eq!(is_off(&h, name), !is_there, "{name}");
        let help = format!("How to install {name}");
        assert_eq!(h.query_by_label(&help).is_some(), !is_there, "{name}");
    }
    assert!(!is_off(&h, "Shell"), "a shell is always there");
}

#[test]
fn a_program_that_does_not_start_says_why_on_the_page() {
    let bench = Bench::new();
    let mut h = bench.tile();
    command(&mut h, "sw-no-such-program");
    until("the reason", || {
        h.step();
        h.query_by_label_contains("Command did not start").map(drop)
    });
    assert!(bench.commands.agents().seats().is_empty());
}

#[test]
fn the_title_says_what_the_program_does() {
    let bench = Bench::new();
    let mut h = bench.tile();
    start_fake(&mut h);
    until("the state in the title", || {
        h.step();
        title(&h).ends_with(", done").then_some(())
    });
    let (_, words) = h.state().frame_spec().led.expect("a light");
    assert_eq!(words, "done", "the light has its state in words");
    let tile = bench.commands.agents().seats().first().expect("it runs").tile;
    assert_eq!(bench.commands.agents().phase(tile), Some(Phase::Done));

    enter(&bench, &mut h, "more");
    until("the answer", || {
        h.step();
        screen(&h).contains("got more").then_some(())
    });
    assert_eq!(title(&h), "Command", "what the person typed goes on from what was done");
}

#[test]
fn a_tile_of_a_project_opened_again_starts_nothing() {
    let bench = Bench::new();
    let mut h = restored(&bench, r#"{"tile":7,"preset":"claude","name":"Claude 2"}"#);
    looked(&mut h);
    assert!(h.query_by_label_contains("Claude 2 is not running").is_some());
    assert!(bench.commands.agents().seats().is_empty(), "nothing starts without a click");
    assert_eq!(title(&h), "Claude 2");
    assert!(is_off(&h, "Resume"), "this PC knows no conversation of the tile");
    assert!(h.query_by_label("Folder").is_some());
}

#[test]
fn a_shell_has_nothing_to_resume_and_starts_again() {
    let bench = Bench::new();
    let mut h = restored(&bench, r#"{"tile":7,"preset":"shell","name":"Shell"}"#);
    looked(&mut h);
    assert!(is_off(&h, "Resume"), "a shell has no conversation");
    assert!(!is_off(&h, "Start again"));
}

#[test]
fn a_tile_built_again_shows_the_program_that_runs() {
    let bench = Bench::new();
    let mut first = bench.tile();
    start_fake(&mut first);
    let kept = serde_json::to_string(first.state()).expect("a tile is kept");
    assert!(!kept.contains(FAKE), "a project keeps no command line");
    let mut second = restored(&bench, &kept);
    drop(first);
    until("its text in the other window", || {
        second.step();
        screen(&second).contains("ready").then_some(())
    });
    assert_eq!(bench.commands.agents().seats().len(), 1, "no second program started");
}

#[test]
fn a_call_to_the_app_shows_as_working_in_the_title() {
    let bench = Bench::new();
    let mut h = bench.tile();
    // a program that says nothing of itself
    command(&mut h, "cat");
    let tile = until("the program", || {
        h.step();
        h.query_by_label("Terminal")?;
        bench.commands.agents().seats().first().map(|seat| seat.tile)
    });
    assert_eq!(title(&h), "Command");
    drop(bench.commands.agents().call(tile));
    h.step();
    assert_eq!(title(&h), "Command, working");
    assert_eq!(bench.commands.agents().phase(tile), Some(Phase::Working), "closing it asks");
}

#[test]
fn a_copy_of_a_tile_in_another_project_shows_and_ends_nothing_of_it() {
    let bench = Bench::new();
    let mut first = bench.tile();
    start_fake(&mut first);
    let seat = bench.commands.agents().seats().first().expect("it runs").clone();
    // what Save As and a layout keep of the tile
    let kept = serde_json::to_string(first.state()).expect("a tile is kept");
    let window = second_project(&bench);
    let mut second = restored_in(window.commands(), &kept);
    looked(&mut second);
    assert!(second.query_by_label_contains("is not running").is_some());
    assert!(second.query_by_label("Terminal").is_none(), "nothing of the first project's program shows");

    second.get_by_label("Command line").focus();
    second.run_steps(2);
    second.get_by_label("Command line").type_text("cat");
    second.run_steps(2);
    press(&mut second, "Start again", 0);
    until("the program of the second project", || {
        second.step();
        second.query_by_label("Terminal").map(drop)
    });
    let seats = bench.commands.agents().seats();
    assert_eq!(seats.len(), 2, "the first goes on");
    assert!(seats.contains(&seat));
    let other = seats.iter().find(|other| other.tile != seat.tile).expect("the copy got a number of its own");
    assert_eq!(other.session, window.commands().focused());
    enter(&bench, &mut first, "still here");
    until("the first program's answer", || {
        first.step();
        screen(&first).contains("got still here").then_some(())
    });
}

#[test]
fn a_layout_loaded_in_another_project_does_not_get_a_program_just_left() {
    let bench = Bench::new();
    let mut first = bench.tile();
    start_fake(&mut first);
    let kept = serde_json::to_string(first.state()).expect("a layout keeps the tile");
    let window = second_project(&bench);
    // no tile shows the program for a moment, as while a layout is loaded
    drop(first);
    let second = restored_in(window.commands(), &kept);
    assert!(second.query_by_label_contains("is not running").is_some());
    assert!(second.query_by_label("Terminal").is_none());
}

#[test]
fn a_tile_built_again_during_the_start_shows_the_program() {
    let tasks = Arc::new(HeldTasks::new("sw-agent-start", Arc::new(Threads)));
    let bench = Bench::on(tasks.clone());
    let mut first = bench.tile();
    command(&mut first, FAKE);
    let start = until("the start", || {
        first.step();
        tasks.take()
    });
    let kept = serde_json::to_string(first.state()).expect("a tile is kept");
    drop(first);
    let mut second = restored(&bench, &kept);
    assert!(second.query_all_by_label_contains("Starting Command").count() > 0, "the tile says what goes on");
    assert!(is_off(&second, "Shell"), "nothing starts beside it");

    answer(start);
    until("the program in the other window", || {
        second.step();
        screen(&second).contains("ready").then_some(())
    });
    assert_eq!(bench.commands.agents().seats().len(), 1);
}

#[test]
fn the_command_that_connects_gemini_runs_once_however_often_it_is_clicked() {
    let (bench, tasks) = with_gemini("sw-agent-connect");
    let mut h = bench.tile();
    looked(&mut h);
    press(&mut h, "Connect", 0);
    press(&mut h, "Run it", 0);
    assert!(is_off(&h, "Run it"), "it starts");
    press(&mut h, "Run it", 0);
    let first = tasks.take().expect("it was started");
    assert!(!tasks.has_held(), "once");

    press(&mut h, "Close", 0);
    press(&mut h, "Connect", 0);
    answer(first);
    h.run_steps(4);
    assert!(h.query_by_label("Terminal").is_none(), "what was closed does not come back");
    assert!(!is_off(&h, "Run it"));
}

#[test]
fn two_start_pages_of_one_window_share_no_keyboard() {
    let (bench, _tasks) = with_gemini("");
    let mut h = pair(&bench);
    until("the programs of this PC", || {
        h.step();
        (h.query_all_by_label("Connect").count() == 2).then_some(())
    });
    for at in 0..2 {
        press(&mut h, "Connect", at);
        press(&mut h, "Run it", at);
        until("the command's terminal", || {
            h.step();
            (h.query_all_by_label("Terminal").count() == at + 1).then_some(())
        });
    }
    let text = |h: &Harness<'_, [AgentWidget; 2]>, at: usize| {
        let screen = h.get_all_by_label("Terminal").nth(at).expect("one in each tile");
        screen.accesskit_node().value().unwrap_or_default()
    };
    for (at, typed) in ["left", "right"].into_iter().enumerate() {
        h.get_all_by_label("Terminal").nth(at).expect("one in each tile").focus();
        h.run_steps(2);
        h.event(egui::Event::Text(typed.to_owned()));
        until("the typed text", || {
            h.step();
            text(&h, at).contains(typed).then_some(())
        });
    }
    assert!(!text(&h, 1).contains("left"), "typed before what the right one shows now");
}

#[test]
fn a_paste_too_long_for_the_program_is_told() {
    let bench = Bench::new();
    let mut h = restored(&bench, r#"{"tile":null,"preset":null}"#);
    start_fake(&mut h);
    h.get_by_label("Terminal").focus();
    h.run_steps(2);
    h.event(egui::Event::Paste("a".repeat(ve_pty::SEND_MAX + 1)));
    h.run_steps(3);
    assert!(h.query_all_by_label_contains("Your input was not sent").next().is_some());
    assert!(h.query_all_by_label_contains("at most 1024 KiB").next().is_some());
}
