//! The card before a first run (SCR-1): what a script will do, in words, for a person to run it or not.
//!
//! Its rules:
//!
//! - A call the check cannot name stands first, then what is new since the person last ran the script here.
//! - Nothing is left out in silence: what has no room lies under a fold that says how much it holds, and a report that
//!   is not whole says so.
//! - The words never replace the command: each line gives the command and its lines in the text on hover.
//! - Return never runs a script. Run takes a click, or the space bar once it has the focus.

use egui::{Context, Id, Key, Response, RichText, ScrollArea, Ui};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{Effects, SessionId};
use sw_script_api::{CheckReportOwned, CommandCallOwned, FindingOwned, ScriptId, Severity};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Most lines shown before the fold.
const SHOWN_MAX: usize = 12;
/// The height of what the fold holds; longer lists scroll.
const REST_HEIGHT_MAX_POINTS: f32 = 240.0;

/// What the list says of a call it cannot name.
const UNNAMED: &str = "do something this check cannot name, and will ask then";

/// What the person decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Run it.
    Run,
    /// Do not.
    Cancel,
}

/// One line of the list: a command, wherever the script calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// The command; `None` for the calls the check cannot name.
    path: Option<String>,
    effects: Effects,
    /// The lines of the text that call it.
    lines: Vec<u32>,
    /// Whether an agent changed one of them since the person last ran the script.
    by_agent: bool,
    is_new: bool,
}

/// What the person ran a script with, the last time in this window.
#[derive(Clone, Default)]
struct Ran(Arc<BTreeSet<String>>);

/// Where the window keeps what the person ran `script` of `session` with. Another script may get its name.
pub(crate) fn memory(session: SessionId, script: ScriptId) -> Id {
    Id::new(("sw_script_ui::ask", session.0, script.0))
}

/// The commands `report` lists, for [ran].
pub(crate) fn paths(report: &CheckReportOwned) -> BTreeSet<String> {
    entries(&report.calls, None).into_iter().map(|entry| entry.path.unwrap_or_default()).collect()
}

/// Notes in `memory` that a run started which does `paths`: the next list marks what is not among them.
pub(crate) fn ran(ctx: &Context, memory: Id, paths: BTreeSet<String>) {
    ctx.data_mut(|data| data.insert_temp(memory, Ran(Arc::new(paths))));
}

/// Shows what `report` says that the script called `of` will do, and gives the person's answer once there is one.
/// `memory` is the script's.
pub(crate) fn show(ui: &mut Ui, report: &CheckReportOwned, (of, memory): (&str, Id)) -> Option<Answer> {
    let ran = ui.data(|data| data.get_temp::<Ran>(memory));
    let entries = entries(&report.calls, ran.as_ref().map(|ran| &*ran.0));
    let answer = ui.push_id(memory, |ui| {
        ui.vertical(|ui| {
            Tip::new(of)
                .text("The commands the check found in its text. A command that is not here asks when the script calls it")
                .show(ui.label(RichText::new("This script will").strong()));
            list(ui, &entries);
            notes(ui, report);
            buttons(ui)
        })
        .inner
    });
    answer.inner
}

/// The lines of the list: each command that does more than read once, in the order they are shown. `ran` is what the
/// script did when the person last ran it.
fn entries(calls: &[CommandCallOwned], ran: Option<&BTreeSet<String>>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for call in calls.iter().filter(|call| call.path.is_none() || !call.effects.is_read()) {
        let path = call.path.as_ref().map(|path| path.as_str());
        let by_agent = call.changed_by.is_some();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.path.as_deref() == path) {
            entry.lines.push(call.at.line);
            entry.by_agent |= by_agent;
        } else {
            let is_new = ran.is_some_and(|ran| !ran.contains(path.unwrap_or_default()));
            let path = path.map(str::to_owned);
            entries.push(Entry {
                path,
                effects: call.effects,
                lines: vec![call.at.line],
                by_agent,
                is_new,
            });
        }
    }
    // the sort is stable: within a device the order of the text stays
    entries.sort_by(|a, b| rank(a).cmp(&rank(b)));
    entries
}

/// Where `entry` stands: not named, new, then by device with the app last, what cannot be undone first within one.
fn rank(entry: &Entry) -> (bool, bool, bool, Option<&str>, bool) {
    let device = device(entry);
    (entry.path.is_some(), !entry.is_new, device.is_none(), device, !is_final(entry.effects))
}

/// The role of the device `entry` works on; `None` for the app.
fn device(entry: &Entry) -> Option<&str> {
    split(entry.path.as_deref()?).0
}

/// The role and the command within its device, or `None` and the whole path of a command of the app.
fn split(path: &str) -> (Option<&str>, &str) {
    match path.strip_prefix("devices.").and_then(|rest| rest.split_once('.')) {
        Some((role, command)) => (Some(role), command),
        None => (None, path),
    }
}

/// Whether what it does cannot be taken back.
fn is_final(effects: Effects) -> bool {
    [Effects::DESTRUCTIVE, Effects::PERMANENT].into_iter().any(|bit| effects.contains(bit))
}

/// What the command `path` does, in words. One without words of its own is named as the script writes it.
fn words(path: &str) -> String {
    let (role, command) = split(path);
    let Some(role) = role else {
        return match command {
            "session.tapes.open_sound" => "open a sound file".to_owned(),
            "session.tapes.open_file" | "session.tapes.open_file_onto" => "open a file".to_owned(),
            "session.history.undo" => "undo your last change".to_owned(),
            "session.history.redo" => "redo a change you undid".to_owned(),
            other => format!("call {other}"),
        };
    };
    let (bus, last) = command.rsplit_once('.').unwrap_or(("", command));
    match (port(bus), last) {
        (Some(port), "send" | "write") => format!("write to {port} of {role}"),
        (Some(port), "config") => format!("set up {port} of {role}"),
        (None, "vbus_mode" | "vbus_sw_mode") => format!("set the supply of {role}"),
        (None, "vbus_cycle" | "vbus_pulse") => format!("switch the supply of {role} off and on"),
        (None, "usb_cycle") => format!("take the USB data of {role} off and on"),
        _ => format!("call {command} of {role}"),
    }
}

/// `uart[1]` as "UART 1", `uart[*]` as "a UART"; `None` for what is no bus.
fn port(bus: &str) -> Option<String> {
    let (kind, index) = bus.strip_suffix(']')?.split_once('[')?;
    let (kind, one) = match kind {
        "uart" => ("UART", "a UART"),
        "i2c" => ("I2C", "an I2C bus"),
        "spi" => ("SPI", "an SPI bus"),
        _ => return None,
    };
    Some(if index == "*" { one.to_owned() } else { format!("{kind} {index}") })
}

/// The list, its end under a fold when it is long.
fn list(ui: &mut Ui, entries: &[Entry]) {
    if entries.is_empty() {
        Tip::new("It changes nothing")
            .text("The check found no command that does more than read")
            .show(ui.label("only read, and change nothing"));
        return;
    }
    let (shown, rest) = entries.split_at(entries.len().min(SHOWN_MAX));
    rows(ui, shown, None);
    if rest.is_empty() {
        return;
    }
    let (fold, _) = ve_basics::fold_rest(ui, "sw_script_ui::ask::rest", rest_header(rest), |ui| {
        ScrollArea::vertical()
            .id_salt("sw_script_ui::ask::scroll")
            .max_height(REST_HEIGHT_MAX_POINTS)
            .show(ui, |ui| rows(ui, rest, shown.last()));
    });
    Tip::new("The rest of the list")
        .text("The script does these too. Click to read them before you run it")
        .show(fold);
}

/// What the fold over `rest` says, with what must not be missed in it.
fn rest_header(rest: &[Entry]) -> String {
    let count = |of: fn(&Entry) -> bool| rest.iter().filter(|entry| of(entry)).count();
    let mut header = match rest.len() {
        1 => "1 further command".to_owned(),
        count => format!("{count} further commands"),
    };
    for (count, what) in [
        (count(|entry| entry.is_new), "new"),
        (count(|entry| is_final(entry.effects)), "cannot be undone"),
        (count(|entry| entry.by_agent), "changed by an agent"),
    ] {
        if count > 0 {
            header.push_str(&format!(", {count} {what}"));
        }
    }
    header
}

/// The lines of `entries`, which follow the one of `before`, a heading over each device.
fn rows(ui: &mut Ui, entries: &[Entry], before: Option<&Entry>) {
    let group = |entry: &Entry| entry.path.is_some().then(|| device(entry).map(str::to_owned));
    let mut last = before.map(group);
    for entry in entries {
        let now = group(entry);
        if last.as_ref() != Some(&now) {
            match &now {
                Some(Some(role)) => heading(ui, role, "The device these commands go to, by its role"),
                Some(None) => heading(ui, "Scopewright", "What these commands change is in the app, not on a device"),
                None => {}
            }
        }
        last = Some(now);
        row(ui, entry);
    }
}

fn heading(ui: &mut Ui, text: &str, about: &str) {
    Tip::new(text).text(about).show(ui.weak(text));
}

fn row(ui: &mut Ui, entry: &Entry) {
    ui.horizontal_wrapped(|ui| {
        let words = entry.path.as_deref().map_or_else(|| UNNAMED.to_owned(), words);
        let label = ui.label(format!("\u{2022} {words}"));
        let name = entry.path.as_deref().unwrap_or("A command chosen while the script runs");
        Tip::new(name).text(places(&entry.lines)).show(label);
        if entry.is_new {
            ui.badge("new", Tone::Accent, "The script did not do this when you last ran it");
        }
        if entry.path.is_some() && is_final(entry.effects) {
            ui.badge("cannot be undone", Tone::Crit, "The command deletes or changes something for good");
        }
        if entry.by_agent {
            ui.badge(
                "changed by an agent",
                Tone::Warn,
                "An agent changed a line that calls this since you last ran the script",
            );
        }
    });
}

/// Where in the text `lines` are, all of them: "Line 3", "Lines 3, 7, 9". The report holds at most
/// [CALLS_MAX](sw_script_api::CALLS_MAX) calls.
fn places(lines: &[u32]) -> String {
    let mut lines = lines.to_vec();
    lines.dedup();
    if let [line] = lines.as_slice() {
        return format!("Line {line} of the script");
    }
    let named: Vec<_> = lines.iter().map(u32::to_string).collect();
    format!("Lines {} of the script", named.join(", "))
}

/// What the list does not say by itself: first what is said of the whole script, such as the lines an agent took away.
fn notes(ui: &mut Ui, report: &CheckReportOwned) {
    let of_all = |found: &&FindingOwned| found.severity == Severity::Warning && found.error.at.is_none();
    for found in report.findings.iter().filter(of_all) {
        ui.horizontal_wrapped(|ui| {
            ui.badge("warning", Tone::Warn, "The check found this in the script as a whole");
            Tip::new("Said of the whole script")
                .text("No line of the script shows it, so read this before you run it")
                .show(ui.label(sw_panels::shown(&found.error.message)));
        });
    }
    if report.more {
        ui.horizontal_wrapped(|ui| {
            ui.badge("not all", Tone::Warn, "The check found more commands or errors than its report holds");
            Tip::new("The list is not whole")
                .text("The script calls more commands than the check lists. Those ask when the script calls them")
                .show(ui.label("The script does more than this list holds, and will ask then"));
        });
    }
}

/// Run and Cancel.
fn buttons(ui: &mut Ui) -> Option<Answer> {
    ui.horizontal(|ui| {
        let run = ui.add(ActionButton::new("Run", "Runs the script now. It may do what the list says without asking again"));
        let cancel = ui.add(ActionButton::new("Cancel", "Closes the list. The script does not run"));
        if pressed(ui, &run) {
            Some(Answer::Run)
        } else if cancel.clicked() {
            Some(Answer::Cancel)
        } else {
            None
        }
    })
    .inner
}

/// Whether `run` was clicked by something else than Return, which a person may still press for the text below.
fn pressed(ui: &Ui, run: &Response) -> bool {
    run.clicked() && !ui.input(|input| input.key_pressed(Key::Enter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use sw_api_types::ActorId;
    use sw_panel_testkit::shows;
    use sw_script_api::{ScriptErrorOwned, ScriptRevision, TextPlace};
    use ww_api::prelude::MaxLen;

    fn call(line: u32, path: Option<&str>, effects: Effects) -> CommandCallOwned {
        CommandCallOwned {
            at: TextPlace { line, column: 1 },
            path: path.map(|path| MaxLen::new(path.to_owned()).expect("a short path")),
            effects,
            changed_by: None,
        }
    }

    fn acts(line: u32, path: &str) -> CommandCallOwned {
        call(line, Some(path), Effects::ACTUATE)
    }

    fn report(calls: Vec<CommandCallOwned>) -> CheckReportOwned {
        CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(Vec::new()).expect("none"),
            calls: MaxLen::new(calls).expect("few"),
            more: false,
            seen: false,
        }
    }

    /// Where the card of the tests keeps what its script `number` ran with.
    fn of(number: u32) -> Id {
        memory(SessionId(1), ScriptId(number))
    }

    /// The card over a report the test can change, and the last answer.
    fn card(report: CheckReportOwned) -> Harness<'static, (CheckReportOwned, Option<Answer>)> {
        let draw = |ui: &mut Ui, (report, answer): &mut (CheckReportOwned, Option<Answer>)| {
            if let Some(given) = show(ui, report, ("sweep", of(1))) {
                *answer = Some(given);
            }
        };
        let mut h = Harness::builder().with_size(egui::vec2(480.0, 640.0)).build_ui_state(draw, (report, None));
        ve_theme::setup(&h.ctx);
        h.run();
        h
    }

    #[test]
    fn a_command_is_said_in_words() {
        for (path, said) in [
            ("devices.pw0.plug.vbus_mode", "set the supply of pw0"),
            ("devices.pw0.uart[1].send", "write to UART 1 of pw0"),
            ("devices.pw0.uart[*].send", "write to a UART of pw0"),
            ("devices.pw0.led", "call led of pw0"),
            ("devices.bind", "call devices.bind"),
            ("session.tapes.open_sound", "open a sound file"),
            ("session.tapes.remove", "call session.tapes.remove"),
        ] {
            assert_eq!(words(path), said, "the words of {path}");
        }
    }

    #[test]
    fn every_line_that_calls_a_command_is_named() {
        assert_eq!(places(&[3, 3]), "Line 3 of the script", "two calls on one line");
        let lines: Vec<_> = (1..=12).collect();
        assert_eq!(places(&lines), "Lines 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 of the script", "none is left out");
    }

    #[test]
    fn what_cannot_be_named_stands_first_then_what_is_new() {
        let calls = [
            acts(1, "session.history.undo"),
            acts(2, "devices.pw1.led"),
            acts(3, "devices.pw0.led"),
            acts(4, "devices.pw1.relay"),
            call(5, None, Effects::DESTRUCTIVE),
            acts(6, "devices.pw1.led"),
            call(7, Some("devices.pw0.info"), Effects::READ),
        ];
        let ran = ["session.history.undo", "devices.pw1.led", "devices.pw0.led", ""].map(str::to_owned).into();
        let entries = entries(&calls, Some(&ran));
        let order: Vec<_> = entries.iter().map(|entry| entry.path.as_deref()).collect();
        let expected = [
            None,
            Some("devices.pw1.relay"),
            Some("devices.pw0.led"),
            Some("devices.pw1.led"),
            Some("session.history.undo"),
        ];
        assert_eq!(order, expected, "unnamed, new, then by device, the app last; a read is not listed");
        assert_eq!(entries[3].lines, [2, 6], "a command called twice is one line");
        let new: Vec<_> = entries.iter().map(|entry| entry.is_new).collect();
        assert_eq!(new, [false, true, false, false, false], "only what it did not do before");
    }

    #[test]
    fn nothing_is_new_on_a_first_list() {
        assert!(!entries(&[acts(1, "devices.pw0.led")], None)[0].is_new, "all of it is, so no line says it");
    }

    #[test]
    fn return_never_runs_a_script() {
        let mut h = card(report(vec![acts(1, "devices.pw0.led")]));
        h.get_by_label("Run").focus();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().1, None, "Return on the focused button does nothing");
        h.get_by_label("Run").click();
        h.run();
        assert_eq!(h.state().1, Some(Answer::Run), "a click runs it");
    }

    #[test]
    fn cancel_never_runs_a_script() {
        let mut h = card(report(vec![acts(1, "devices.pw0.led")]));
        h.get_by_label("Cancel").click();
        h.run();
        assert_eq!(h.state().1, Some(Answer::Cancel), "it does not run");
    }

    #[test]
    fn a_long_list_never_hides_that_there_is_more() {
        let long = (1..=20).map(|line| acts(line, &format!("devices.pw0.plug.command{line}")));
        let mut long: Vec<_> = long.collect();
        long[19].changed_by = Some(ActorId(2));
        let mut h = card(report(long));
        assert!(shows(&h, "8 further commands, 1 changed by an agent"), "the fold says what it holds");
        assert!(!shows(&h, "command20"), "it is shut at first");
        h.get_by_label_contains("8 further commands").click();
        h.run_steps(30);
        assert!(shows(&h, "command20"), "the last one is there");
    }

    #[test]
    fn a_report_that_is_not_whole_never_looks_whole() {
        let mut cut = report(vec![acts(1, "devices.pw0.led")]);
        cut.more = true;
        assert!(shows(&card(cut), "more than this list holds"), "it says so");
    }

    #[test]
    fn what_no_line_shows_is_said_before_the_run() {
        let message = "an agent changed or took away lines since the person last ran the script: `on_end(off);`";
        let error = ScriptErrorOwned {
            at: None,
            message: MaxLen::new(message.to_owned()).expect("a short text"),
        };
        let mut warned = report(vec![acts(1, "devices.pw0.led")]);
        warned.findings = MaxLen::new(vec![FindingOwned { severity: Severity::Warning, error }]).expect("one");
        assert!(shows(&card(warned), "`on_end(off);`"), "the line that went");
    }

    #[test]
    fn a_list_that_grew_marks_what_is_new() {
        let mut h = card(report(vec![acts(1, "devices.pw0.led")]));
        assert!(!shows(&h, "new"), "a first list has no old part");
        let first = paths(&h.state().0);
        h.get_by_label("Run").click();
        h.run();
        let mut changed = acts(2, "devices.pw0.relay");
        changed.changed_by = Some(ActorId(2));
        h.state_mut().0 = report(vec![acts(1, "devices.pw0.led"), changed]);
        h.run();
        assert!(!shows(&h, "new"), "the click alone ran nothing");
        ran(&h.ctx, of(2), first.clone());
        h.run();
        assert!(!shows(&h, "new"), "another script ran");
        ran(&h.ctx, of(1), first);
        h.run();
        assert!(shows(&h, "new"), "the relay is");
        assert!(shows(&h, "changed by an agent"), "and it says who brought it");
    }
}
