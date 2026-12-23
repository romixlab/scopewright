//! The tile from its presets to its program's end (AI-25, AI-26).

use crate::{Bench, FAKE, until};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_agent::{Phase, Preset, ShellEnv};
use sw_agent_ui::AgentWidget;
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::Widget as _;

/// The agent tile that a project kept as `kept`, as it opens with the project.
fn restored(bench: &Bench, kept: &str) -> Harness<'static, AgentWidget> {
    let widget: AgentWidget = serde_json::from_str(kept).expect("a kept tile");
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let commands = bench.commands.clone();
    let mut cx = None;
    let ui = move |widget: &mut AgentWidget, ui: &mut egui::Ui| {
        let cx = cx.get_or_insert_with(|| {
            let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
            widget.init(&cx);
            cx
        });
        widget.logic(cx);
        widget.ui(ui, cx, egui::Id::new("tile"));
    };
    let mut h = sw_ui_testkit::settled(egui::vec2(760.0, 480.0), manual, ui, widget);
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

pub(crate) fn is_off(h: &Harness<'_, AgentWidget>, button: &str) -> bool {
    h.get_by_label(button).accesskit_node().is_disabled()
}

/// The text on the tile's screen; empty while there is none.
fn screen(h: &Harness<'_, AgentWidget>) -> String {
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
fn enter(bench: &Bench, h: &mut Harness<'_, AgentWidget>, line: &str) {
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
    start_fake(&mut h);
    assert!(h.query_by_label("Look again").is_none(), "the terminal took the presets' place");
    assert_eq!(bench.commands.agents().seats().len(), 1, "it sits in the session's table");

    enter(&bench, &mut h, "quit 3");
    until("the end in the tile", || {
        h.step();
        h.query_by_label_contains("ended with exit code 3").map(drop)
    });
    assert!(screen(&h).contains("ready"), "its text stays");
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
