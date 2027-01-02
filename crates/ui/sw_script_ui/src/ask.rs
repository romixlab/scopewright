//! The card before a first run (SCR-1): what a script will do, in words, for a person to run it or not.
//!
//! Its rules:
//!
//! - A call the check cannot name stands first, then what the script did in no run of the person here.
//! - Nothing is left out in silence: what has no room lies under a fold that says how much it holds, and a report that
//!   is not whole says so.
//! - The words never replace the command: each line gives the command and its lines in the text on hover.
//! - Return never runs a script. Run takes a click, or the space bar once it has the focus.

use egui::{Key, Response, RichText, ScrollArea, Ui};
use sw_api_types::Effects;
use sw_script::effects::is_harmless;
use sw_script_api::{CheckReportOwned, CommandCallOwned, FindingOwned, SafeValueOwned, Severity};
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

/// Shows what `report` says that the script called `of` will do, and gives the person's answer once there is one.
pub(crate) fn show(ui: &mut Ui, report: &CheckReportOwned, of: &str) -> Option<Answer> {
    let entries = entries(&report.calls);
    let answer = ui.push_id("sw_script_ui::ask", |ui| {
        ui.vertical(|ui| {
            Tip::new(sw_panels::shown_name(of))
                .text("The commands the check found in its text. A command that is not here asks when the script calls it")
                .show(ui.label(RichText::new("This script will").strong()));
            list(ui, &entries);
            safe(ui, &report.safe);
            notes(ui, report);
            buttons(ui)
        })
        .inner
    });
    answer.inner
}

/// The list of `calls` in words, as the card of a script shows them, for a card over several scripts. Give each script an
/// id of its own.
pub fn commands_list(ui: &mut Ui, calls: &[CommandCallOwned]) {
    list(ui, &entries(calls));
}

/// The lines of the list: each command that does more than read, or reads a file of this PC, once, in the order they are
/// shown.
fn entries(calls: &[CommandCallOwned]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for call in calls.iter().filter(|call| {
        let path = call.path.as_ref().map(|path| path.as_str());
        path.is_none() || !is_harmless(path, call.effects)
    }) {
        let path = call.path.as_ref().map(|path| path.as_str());
        let by_agent = call.changed_by.is_some();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.path.as_deref() == path) {
            entry.lines.push(call.at.line);
            entry.by_agent |= by_agent;
            entry.is_new |= call.is_new;
        } else {
            let path = path.map(str::to_owned);
            entries.push(Entry {
                path,
                effects: call.effects,
                lines: vec![call.at.line],
                by_agent,
                is_new: call.is_new,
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

/// What a command of the app does, in words, for those that have some.
const APP_WORDS: [(&str, &str); 33] = [
    ("session.open", "open a project file of this PC"),
    ("session.tapes.file_time", "read a file of this PC"),
    ("session.tapes.onto_tracks", "read a file of this PC"),
    ("data.preview_import", "read a file of this PC"),
    ("data.import", "bring a file of this PC into the project"),
    ("data.create", "make a table in the project"),
    ("data.create_whole", "make a table with its rows in the project"),
    ("data.append", "add rows to a table of the project"),
    ("data.finish", "end a table of the project"),
    ("data.plot", "open a plot of a table"),
    ("data.recipes.run", "run a recipe on a table and keep its result"),
    ("data.recipes.run_each", "run a recipe on many tables and keep a summary of them"),
    ("session.jobs.cancel", "stop a job"),
    ("layouts.import", "take in a layout from a file of this PC"),
    ("session.tapes.open_sound", "open a sound file"),
    ("session.tapes.open_file", "open a file"),
    ("session.tapes.open_file_onto", "open a file"),
    ("session.exports.start", "write exported data to a file in the projects folder"),
    ("session.project.save_as", "write the project to a file in the projects folder"),
    ("picture.save", "write a picture to a file in the projects folder"),
    ("picture.save_window", "write a picture of the whole window to a file in the projects folder"),
    ("picture.video.save", "write a film to a file in the projects folder"),
    ("picture.video.start_with_voice", "film what is on the screen, with your voice"),
    ("picture.video.start_window", "film the whole window"),
    ("picture.video.start_private_tile", "film a tile it may not see by itself"),
    ("camera.see_frames", "see the frames of the cameras of the project"),
    ("charts.read", "read the numbers of a chart, also from a file of this PC"),
    ("charts.open", "open a chart, also of a file of this PC"),
    ("charts.set", "change an open chart, also to a file of this PC"),
    ("charts.draw", "write a chart to a file in the projects folder"),
    ("layouts.export", "write a layout to a file in the layouts folder"),
    ("session.history.undo", "undo your last change"),
    ("session.history.redo", "redo a change you undid"),
];

/// What the command `path` does, in words. One without words of its own is named as the script writes it.
fn words(path: &str) -> String {
    let (role, command) = split(path);
    let Some(role) = role else {
        let known = APP_WORDS.iter().find(|(path, _)| *path == command);
        return known.map_or_else(|| format!("call {command}"), |(_, words)| (*words).to_owned());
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
            .text("The check found no command that does more than read, and none that reads a file of this PC")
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
                Some(None) => heading(ui, "Scopewright", "What these commands read or change is in the app or on this PC, not on a device"),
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
            ui.badge("new", Tone::Accent, "The script did not do this in any run you started here");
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

/// The values the script declares as safe, and who sets them. Nothing for a script that declares none.
fn safe(ui: &mut Ui, values: &[SafeValueOwned]) {
    if values.is_empty() {
        return;
    }
    Tip::new("Safe values")
        .text("However the script ends, Scopewright sets each of these that the script wrote. It leaves the others as they are")
        .show(ui.label(RichText::new("When it ends, Scopewright will set").strong()));
    let (shown, rest) = values.split_at(values.len().min(SHOWN_MAX));
    safe_rows(ui, shown);
    if !rest.is_empty() {
        let header = format!("{} further safe values", rest.len());
        let (fold, _) = ve_basics::fold_rest(ui, "sw_script_ui::ask::safe", header, |ui| {
            ScrollArea::vertical()
                .id_salt("sw_script_ui::ask::safe_scroll")
                .max_height(REST_HEIGHT_MAX_POINTS)
                .show(ui, |ui| safe_rows(ui, rest));
        });
        Tip::new("The rest of the safe values").text("Click to read them before you run it").show(fold);
    }
    Tip::new("A device may guard its outputs itself")
        .text(
            "Once Scopewright is silent for too long, it sets the values its maker declared for that. Any other device keeps what \
               the script set last. The output of the run names each value that would differ, before the script does anything.",
        )
        .show(ui.label("If Scopewright or this PC dies, a device that guards its outputs sets its own safe values, not these"));
}

fn safe_rows(ui: &mut Ui, values: &[SafeValueOwned]) {
    for safe in values {
        let (role, property) = split(&safe.path);
        let of = role.map(|role| format!(" of {role}")).unwrap_or_default();
        let value = sw_panels::shown(&safe.value);
        let label = ui.add(egui::Label::new(format!("\u{2022} {property}{of} to {value}")).wrap());
        Tip::new(safe.path.as_str()).text(places(&[safe.at.line])).show(label);
    }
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
pub(crate) mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use sw_api_types::ActorId;
    use sw_panel_testkit::shows;
    use sw_script_api::{CallListId, ScriptErrorOwned, ScriptRevision, TextPlace};
    use ww_api::prelude::MaxLen;

    fn call(line: u32, path: Option<&str>, effects: Effects) -> CommandCallOwned {
        CommandCallOwned {
            at: TextPlace { line, column: 1 },
            path: path.map(|path| MaxLen::new(path.to_owned()).expect("a short path")),
            effects,
            changed_by: None,
            is_new: false,
        }
    }

    fn acts(line: u32, path: &str) -> CommandCallOwned {
        call(line, Some(path), Effects::ACTUATE)
    }

    pub(crate) fn report(calls: Vec<CommandCallOwned>) -> CheckReportOwned {
        CheckReportOwned {
            revision: ScriptRevision(1),
            findings: MaxLen::new(Vec::new()).expect("none"),
            calls: MaxLen::new(calls).expect("few"),
            safe: MaxLen::new(Vec::new()).expect("none"),
            more: false,
            seen: false,
            list: CallListId(7),
        }
    }

    /// The card over a report the test can change, and the last answer.
    fn card(report: CheckReportOwned) -> Harness<'static, (CheckReportOwned, Option<Answer>)> {
        let draw = |ui: &mut Ui, (report, answer): &mut (CheckReportOwned, Option<Answer>)| {
            if let Some(given) = show(ui, report, "sweep") {
                *answer = Some(given);
            }
        };
        let mut h = Harness::builder()
            .with_context_setup(ve_theme::setup)
            .with_size(egui::vec2(480.0, 640.0))
            .build_ui_state(draw, (report, None));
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
            ("data.preview_import", "read a file of this PC"),
            ("data.create", "make a table in the project"),
            ("data.recipes.run", "run a recipe on a table and keep its result"),
            ("data.recipes.run_each", "run a recipe on many tables and keep a summary of them"),
            ("session.exports.start", "write exported data to a file in the projects folder"),
            ("session.project.save_as", "write the project to a file in the projects folder"),
            ("picture.save", "write a picture to a file in the projects folder"),
            ("picture.save_window", "write a picture of the whole window to a file in the projects folder"),
            ("layouts.export", "write a layout to a file in the layouts folder"),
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
            CommandCallOwned { is_new: true, ..acts(4, "devices.pw1.relay") },
            call(5, None, Effects::DESTRUCTIVE),
            acts(6, "devices.pw1.led"),
            call(7, Some("devices.pw0.info"), Effects::READ),
        ];
        let entries = entries(&calls);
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
    fn a_read_of_a_file_of_this_pc_is_listed_in_words() {
        for path in sw_script::effects::READING_FILES {
            assert_eq!(entries(&[call(1, Some(path), Effects::READ)]).len(), 1, "{path}");
            assert!(APP_WORDS.iter().any(|(known, _)| *known == path), "{path} has words");
        }
        let h = card(report(vec![call(3, Some("data.preview_import"), Effects::READ)]));
        h.get_by_label_contains("read a file of this PC");
        assert!(h.query_by_label("only read, and change nothing").is_none());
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
    fn the_safe_values_are_shown_with_who_sets_them() {
        let calls = || vec![acts(3, "devices.pw0.plug.vbus_mode")];
        assert!(!shows(&card(report(calls())), "dies"), "a script without any says nothing of them");
        let safe = |line: u32, path: &str, value: &str| SafeValueOwned {
            at: TextPlace { line, column: 1 },
            path: MaxLen::new(path.to_owned()).expect("a short path"),
            value: MaxLen::new(value.to_owned()).expect("a short value"),
        };
        let mut declares = report(calls());
        let off = safe(2, "devices.pw0.plug.vbus_mode", "\"ForceOff\"");
        declares.safe = MaxLen::new(vec![off]).expect("one");
        let h = card(declares);
        assert!(shows(&h, "plug.vbus_mode of pw0 to \"ForceOff\""), "the property and its value");
        assert!(
            shows(
                &h,
                "If Scopewright or this PC dies, a device that guards its outputs sets its own safe values, not these"
            ),
            "the limit is plain"
        );
    }

    #[test]
    fn what_the_script_never_did_is_marked() {
        let mut changed = acts(2, "devices.pw0.relay");
        (changed.changed_by, changed.is_new) = (Some(ActorId(2)), true);
        let h = card(report(vec![acts(1, "devices.pw0.led"), changed]));
        assert_eq!(h.query_all_by_label("new").count(), 1, "only the relay is");
        assert!(shows(&h, "changed by an agent"), "and it says who brought it");
    }
}
