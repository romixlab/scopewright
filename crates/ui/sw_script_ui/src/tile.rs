//! The parts of the script tile around its text: the list of scripts, the buttons, and the text of another writer.

use crate::manage::WAITS;
use crate::output;
use crate::view::{ScriptAsk, ScriptView, written_out};
use egui::{RichText, Role, ScrollArea, TextEdit, Ui, WidgetInfo};
use sw_commands::Commands;
use sw_panels::{Api, Home};
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptRunOn, ScriptRunOwned, ScriptRunStateOwned, ScriptUse};
use ve_theme::icons::ph;
use ve_theme::split::{Split, SplitState};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ve_widget::context::Context;

/// The other writer's text to a screen reader and to a test.
pub(crate) const THEIR_TEXT: &str = "The other text";

/// The window that a widget in the context `cx` opens in, and the widget's tile as `make` makes it over the session's
/// commands; `None` in a context without a session.
pub(crate) fn opened<T>(cx: &Context, make: impl FnOnce(Api, Commands) -> T) -> (Home, Option<T>) {
    let home = Home::of(cx);
    let tile = sw_panels::api(cx, &home).zip(sw_panels::commands(cx));
    (home, tile.map(|(api, commands)| make(api, commands)))
}

/// What the person picks in a tile without a script.
pub(crate) enum Choice {
    Open(ScriptId),
    New(ScriptUse),
}

/// The word for what a script is for.
fn use_word(used_as: ScriptUse) -> &'static str {
    match used_as {
        ScriptUse::Program => "program",
        ScriptUse::Analysis => "analysis",
        ScriptUse::Decoder => "decoder",
        ScriptUse::Look => "look",
        // what a newer app has and this build cannot name
        _ => "script",
    }
}

/// Offers `scripts` and New for each use. `is_gone`: the script the tile showed is not in the project. `is_waiting`: a
/// request of the tile has no answer yet.
pub(crate) fn choose(ui: &mut Ui, scripts: &[ScriptInfoOwned], (is_gone, is_waiting): (bool, bool)) -> Option<Choice> {
    if is_gone {
        ve_theme::props::notice(ui, Tone::Warn, "The script this tile showed is not in this project any more.");
    }
    let choice = ui.horizontal_wrapped(|ui| new_ones(ui, is_waiting)).inner;
    if scripts.is_empty() {
        ve_theme::props::hint(ui, "The project has no scripts yet.");
        return choice;
    }
    ui.section_header("Scripts of the project", "The programs, analyses, decoders and looks kept in the project");
    ScrollArea::vertical()
        .id_salt("scripts")
        .auto_shrink([false; 2])
        .show(ui, |ui| listed(ui, scripts, None))
        .inner
        .or(choice)
}

/// New for each use. One click makes one script: they are off until the last request is answered.
pub(crate) fn new_ones(ui: &mut Ui, is_waiting: bool) -> Option<Choice> {
    let mut choice = None;
    for (used_as, help) in [
        (ScriptUse::Program, "A program calls commands: it sets devices, captures and measures. You run it."),
        (ScriptUse::Analysis, "An analysis reads a track and writes others. It calls no commands."),
        (ScriptUse::Decoder, "A decoder reads items and writes decoded ones. It calls no commands."),
        (ScriptUse::Look, "A look says how the items of a track are shown. It calls no commands."),
    ] {
        let button = ActionButton::new(format!("New {}", use_word(used_as)), help);
        if ui.add(button.disabled_because(is_waiting.then_some(WAITS))).clicked() {
            choice = Some(Choice::New(used_as));
        }
    }
    choice
}

/// The `scripts`, each a button that opens it; the one `shown` is off.
pub(crate) fn listed(ui: &mut Ui, scripts: &[ScriptInfoOwned], shown: Option<ScriptId>) -> Option<Choice> {
    let mut choice = None;
    for info in scripts {
        ui.horizontal(|ui| {
            let why = (shown == Some(info.script)).then_some("the tile shows it now");
            let button = ActionButton::new(sw_panels::shown(&info.name), "Shows this script in the tile");
            if ui.add(button.disabled_because(why)).clicked() {
                choice = Some(Choice::Open(info.script));
            }
            ui.muted_label(use_word(info.used_as));
            if info.is_old {
                ui.badge("older version", Tone::Warn, "It is read here and does not run before the Data page brings it in.");
            } else if info.waits {
                ui.badge("came with the project", Tone::Warn, "It has not run here yet. Read it before you run it.");
            }
        });
    }
    choice
}

/// The buttons of the script and its state in words. `is_waiting`: a request of the tile has no answer yet. `as_start`:
/// whether the row of a start page shows, which the run menu switches on. `open`: what
/// the system does not close to a script.
pub(crate) fn strip(ui: &mut Ui, view: &ScriptView, (is_waiting, as_start): (bool, &mut bool), open: Option<&str>) -> Vec<ScriptAsk> {
    let mut asks = Vec::new();
    let waiting = is_waiting.then_some(WAITS);
    ui.horizontal_wrapped(|ui| {
        run(ui, view, (waiting, as_start), &mut asks);
        if let Some(open) = open {
            ui.badge("not closed off", Tone::Warn, open);
        }
        let running = view.running();
        let why = waiting.or_else(|| running.is_none().then_some("nothing runs"));
        let is_paused = view.is_held() || running.is_some_and(|run| matches!(run.state, ScriptRunStateOwned::Paused));
        let (label, help) = if is_paused {
            ("Go on", "Lets the script go on where it was held")
        } else {
            ("Pause", "Holds the script before its next step. The device keeps its state.")
        };
        let is_pressed = ui.add(ActionButton::new(label, help).disabled_because(why)).clicked();
        asks.extend(running.filter(|_| is_pressed).map(|run| ScriptAsk::Pause { run: run.run, paused: !is_paused }));
        // a stop never waits for another request
        let why = running.is_none().then_some("nothing runs");
        let help = "Ends the script. What it set for its end with `on_end` still runs.";
        let is_pressed = ui.add(ActionButton::new("Stop", help).disabled_because(why)).clicked();
        asks.extend(running.filter(|_| is_pressed).map(|run| ScriptAsk::Stop { run: run.run }));
        unguard(ui, running, waiting, &mut asks);
        let why = waiting.or_else(|| view.why_no_save());
        if ui
            .add(ActionButton::new("Save", "Keeps the text in the project. Run saves it too.").disabled_because(why))
            .clicked()
        {
            asks.extend(view.save());
        }
        if view.is_edited() {
            ui.badge("not saved", Tone::Warn, "The text differs from the one the project has");
        }
        if let Some(run) = view.run() {
            let (tone, words) = if view.is_held() {
                (Tone::Warn, "paused, the device keeps its state".to_owned())
            } else {
                output::state(run)
            };
            ui.badge(words, tone, "What the run of this script does");
        }
    });
    asks
}

/// The button that lets the outputs of `running` go on without the app. It says what is lost by that.
fn unguard(ui: &mut Ui, running: Option<&ScriptRunOwned>, waiting: Option<&'static str>, asks: &mut Vec<ScriptAsk>) {
    let guarded = running.and_then(|run| run.guarded.as_ref());
    let levels = guarded.map(|guarded| guarded.levels.iter().map(|level| sw_panels::shown(level)).collect::<Vec<_>>().join(", "));
    let help = format!(
        "Now, if Scopewright or this PC dies, {} sets its outputs to its own safe values by itself. After a click it no longer \
         does: the outputs stay as the script left them. Nothing else changes: when the script ends, is stopped, hangs or \
         fails, Scopewright still sets the script's safe values.",
        levels.as_deref().unwrap_or("the device")
    );
    let refused = guarded.and_then(|guarded| guarded.no_leave.as_ref().map(|why| why.as_str()));
    let why = waiting.or_else(|| running.is_none().then_some("nothing runs"));
    let why = why.or_else(|| guarded.is_none().then_some("no device guards the outputs of this script"));
    let button = ActionButton::new("Unguard outputs", help).disabled_because(why.or(refused));
    let is_pressed = ui.add(button).clicked();
    asks.extend(running.filter(|_| is_pressed).map(|run| ScriptAsk::LeaveUnguarded { run: run.run }));
}

/// Run and its menu.
fn run(ui: &mut Ui, view: &ScriptView, (waiting, as_start): (Option<&'static str>, &mut bool), asks: &mut Vec<ScriptAsk>) {
    let (label, help) = if view.waits_for_yes() {
        (
            "Allow and run",
            "This script came with the project and has not run here. Read it first: this lets it run on your tracks.",
        )
    } else {
        ("Run", "Runs the text shown on this session and its devices. An edited text is saved first.")
    };
    let why = waiting.or_else(|| view.why_no_run(ScriptRunOn::Session));
    if ui.add(ActionButton::new(label, help).primary().disabled_because(why)).clicked() {
        asks.extend(view.start(ScriptRunOn::Session, None));
    }
    let menu = ui.menu_button(ph::CARET_DOWN, |ui| {
        let why = waiting.or_else(|| view.why_no_run(ScriptRunOn::Demo));
        let help = "Runs it on a demo dongle in a session of its own. No device of yours is touched.";
        if ui.add(ActionButton::new("Try on the demo", help).disabled_because(why)).clicked() {
            asks.extend(view.start(ScriptRunOn::Demo, None));
            ui.close();
        }
        let why = view.why_no_start(*as_start);
        let help = "Checks the text for what a start page may not do, and offers to play it by itself on the start page of this PC.";
        if ui.add(ActionButton::new("As a start page...", help).disabled_because(why)).clicked() {
            *as_start = true;
            ui.close();
        }
    });
    menu.response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Other ways to run"));
    Tip::new("Other ways to run").show(menu.response);
}

/// Says who changed the script elsewhere, with what the person can do about it.
pub(crate) fn changed(ui: &mut Ui, view: &mut ScriptView, commands: &Commands) {
    if let Some(theirs) = view.theirs() {
        let who = writer(&theirs.info, commands);
        let says = format!("{who} changed the script while you edited it. Both texts are below and nothing is overwritten.");
        ve_theme::props::notice(ui, Tone::Warn, says);
        ui.horizontal_wrapped(|ui| {
            let help = "Your text stays, and the next save replaces the other one";
            if ui.add(ActionButton::new("Keep my text", help)).clicked() {
                view.keep_mine();
            }
            let help = "Shows the other text in the editor. Undo brings yours back until you edit.";
            if ui.add(ActionButton::new("Take the other text", help)).clicked() {
                view.take_theirs();
            }
        });
    } else if let Some(changed) = view.changed() {
        let (lines, removed) = (changed.lines.len(), changed.removed);
        let who = writer(view.info(), commands);
        let word = if lines == 1 { "line" } else { "lines" };
        ve_theme::props::notice(ui, Tone::Neutral, format!("{who} changed this script: {lines} {word} new, {removed} gone."));
        ui.horizontal_wrapped(|ui| {
            if ui.add(ActionButton::new("Accept", "Keeps the change; its lines are no longer coloured")).clicked() {
                view.accept();
            }
            let help = "Puts the text before the change back in the editor. Save keeps it.";
            if ui.add(ActionButton::new("Undo the change", help)).clicked() {
                view.undo();
            }
        });
    }
}

/// The name of who changed the script last.
fn writer(info: &ScriptInfoOwned, commands: &Commands) -> String {
    let actors = commands.actors().list();
    let found = info.changed_by.and_then(|id| actors.into_iter().find(|actor| actor.id == id));
    found.map_or_else(|| "Another writer".to_owned(), |actor| sw_panels::shown(&actor.name))
}

/// The editor, drawn by `editor`, and beside it the other writer's text while both changed.
pub(crate) fn texts<R>(
    ui: &mut Ui,
    view: &mut ScriptView,
    both: &mut SplitState,
    editor: impl FnOnce(&mut Ui, &mut ScriptView) -> Option<R>,
) -> Option<R> {
    let Some(theirs) = view.theirs().map(|theirs| written_out(&theirs.text)) else {
        return editor(ui, view);
    };
    let mut answer = None;
    Split::horizontal("both texts").names("Your text", THEIR_TEXT).show(
        ui,
        both,
        |ui| {
            ui.label(RichText::new("Your text").strong());
            answer = editor(ui, view);
        },
        |ui| {
            ui.label(RichText::new(THEIR_TEXT).strong());
            ScrollArea::both().id_salt("their text").auto_shrink([false; 2]).show(ui, |ui| {
                let mut read_only = theirs.as_str();
                let text = ui.add(TextEdit::multiline(&mut read_only).code_editor().desired_width(f32::INFINITY));
                text.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, THEIR_TEXT));
            });
        },
    );
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use sw_script_api::GuardedOwned;
    use ww_api::prelude::MaxLen;

    /// P2482#24dec-1041c
    #[test]
    fn beside_run_stands_what_the_system_leaves_open() {
        for (open, is_shown) in [(None, false), (Some("the system does not close files to it"), true)] {
            let view = ScriptView::new(crate::view::tests::kept(1, "a"));
            let harness = Harness::builder().with_context_setup(ve_theme::install_icon_font).build_ui(move |ui| {
                strip(ui, &view, (false, &mut false), open);
            });
            assert_eq!(harness.query_by_label("not closed off").is_some(), is_shown);
        }
    }

    /// Presses the button for a run that shows `guarded`: whether it is on, and what is asked then.
    fn unguards(guarded: Option<GuardedOwned>) -> (bool, Vec<ScriptAsk>) {
        let mut run = crate::output::tests::going(ScriptRunStateOwned::Waiting, 1);
        run.guarded = guarded;
        let mut harness = Harness::new_ui_state(
            move |ui, asks: &mut Vec<ScriptAsk>| {
                unguard(ui, Some(&run), None, asks);
            },
            Vec::new(),
        );
        let button = harness.get_by_label("Unguard outputs");
        let is_on = !button.accesskit_node().is_disabled();
        button.click();
        harness.run_steps(2);
        (is_on, harness.state().clone())
    }

    #[test]
    fn a_person_unguards_only_what_a_device_guards_and_lets_go() {
        let guarded = |no_leave: Option<&str>| GuardedOwned {
            levels: MaxLen::new(vec![MaxLen::new("pw0.channel[0]".to_owned()).expect("short")]).expect("one"),
            no_leave: no_leave.map(|why| MaxLen::new(why.to_owned()).expect("short")),
        };
        assert_eq!(unguards(None), (false, Vec::new()), "no device guards it");
        assert_eq!(unguards(Some(guarded(Some("the device refuses it")))), (false, Vec::new()));
        let (is_on, asks) = unguards(Some(guarded(None)));
        assert!(is_on, "the device allows it");
        assert!(matches!(asks.as_slice(), [ScriptAsk::LeaveUnguarded { .. }]), "{asks:?}");
    }
}
