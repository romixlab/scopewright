//! The window of a bug report in the real app (PLAT-80): who opens it, what is in it, and that nothing leaves but by the
//! person's click. A report from outside is read only.

use egui::accesskit::Role;
use egui::{Key, Modifiers, OutputCommand, Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_channel::oneshot::{Receiver, channel};
use futures_lite::future::block_on;
use scopewright::ReportFacts;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use sw_actors::Joining;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, cut_list, cut_text};
use sw_api::sw_report_api::{DraftId, DraftOutcome, ReportDraftOwned, ReportError, Reports as _};
use sw_report::{Names, Versions};
use sw_session_ui::{Ask, Picker};
use ve_launch::ReleaseId;
use ve_launch::crash::{CrashNote, Ended};
use ve_report_ui::PICTURE;
use ve_update::{CrashNotice, REPORT, Relaunch};
use vhrd_report::{App, Body, Report, UtcSeconds, read_file};
use wire_weaver::call::{BoxFuture, CallError, ErrorKind};
use wire_weaver::{CallContext, ConnectionId};

use crate::keep::{texts, until, while_drawn};
use crate::lasso::{App as Window, lasso};
use crate::open::Answers;
use crate::report_send::{CREATED, FakeInbox, RECEIPT};
use crate::settled::TestSession;
use crate::ui::{BUILD, app_on, rail_button};

/// The buttons of the ways out.
const ISSUE: &str = "Open a GitHub issue";
pub(crate) const SAVE: &str = "Save as a file…";
pub(crate) const SEND: &str = "Send privately";
const CLOSE: &str = "Close the report";
/// The head of the window's text.
const INTRO: &str = "These parts, and nothing else, are in the report.";
/// Frames in which a change has been on the screen long enough to leave: at least two seconds.
pub(crate) const LOOKED_AT: usize = 140;

/// Frames after which an agent may change its draft again: at least ten seconds.
const AGENT_WAITS: usize = 610;

/// What a report says in a test, on a PC of the user `ada`.
pub(crate) fn facts() -> ReportFacts {
    ReportFacts {
        app: App {
            id: "scopewright".to_owned(),
            version: BUILD.version.to_owned(),
            commit: BUILD.git_sha.to_owned(),
        },
        time: UtcSeconds(1_798_136_405),
        versions: Versions {
            app: BUILD.version.to_owned(),
            commit: BUILD.git_sha.to_owned(),
            system: "Linux, Test OS 1, x86_64".to_owned(),
            gpu: None,
            renderer: None,
        },
        names: Names::new("/home/ada", "ada", "bench-7"),
        lines: vec![
            "10:00:00 INFO started".to_owned(),
            "10:00:01 WARN /home/ada/bench.wwt was not read on bench-7".to_owned(),
        ],
    }
}

/// The app over `session` with the facts of a test.
pub(crate) fn app(session: &TestSession) -> Window {
    let h = app_on(session.clone());
    h.state().app_mut().use_report_facts(facts);
    h
}

pub(crate) fn session() -> TestSession {
    TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock))
}

pub(crate) fn is_open(h: &Window) -> bool {
    h.query_by_label_contains(INTRO).is_some()
}

/// Opens the report as the person does: Help, Report a bug.
pub(crate) fn open(h: &mut Window) {
    rail_button(h, "Help").click();
    h.run_steps(3);
    h.get_by_label_contains("Report a bug…").click();
    until(h, "the report window", is_open);
}

/// The person closes the report.
pub(crate) fn close(h: &mut Window) {
    h.get_by_label(CLOSE).click();
    until(h, "the report closes", |h| !is_open(h));
}

pub(crate) fn write(h: &mut Window, field: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, field).focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, field).type_text(text);
    h.run_steps(2);
}

/// What the title says.
pub(crate) fn title(h: &Window) -> Option<String> {
    h.get_by_role_and_label(Role::TextInput, "Title").accesskit_node().value()
}

pub(crate) fn press(h: &mut Window, button: &str) {
    h.get_by_label(button).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(button).click();
    h.run_steps(3);
}

pub(crate) fn is_off(h: &Window, button: &str) -> bool {
    h.get_by_label(button).accesskit_node().is_disabled()
}

/// The addresses the app asked the browser for in the last frame.
fn addresses(h: &Window) -> Vec<String> {
    let commands = h.output().platform_output.commands.iter();
    let urls = commands.filter_map(|command| match command {
        OutputCommand::OpenUrl(open) => Some(open.url.clone()),
        _ => None,
    });
    urls.collect()
}

pub(crate) fn part<'r>(report: &'r Report, id: &str) -> Option<&'r Body> {
    report.parts.iter().find(|part| part.id == id).map(|part| &part.body)
}

pub(crate) fn text(body: Option<&Body>) -> String {
    match body {
        Some(Body::Text(text)) => text.clone(),
        Some(Body::Lines(lines)) => lines.join("\n"),
        other => panic!("a text, not {other:?}"),
    }
}

/// Agent `claude-code#1` on its connection.
pub(crate) fn agent(session: &TestSession) -> CallContext {
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(sw_actors::Connection(1), &joining, commands.now()).expect("the agent joins");
    CallContext::local().with_connection(ConnectionId(1))
}

fn draft(title: &str) -> ReportDraftOwned {
    ReportDraftOwned {
        title: cut_text(title),
        done: cut_text("opened /home/ada/bench.wwt"),
        expected: cut_text("a curve"),
        seen: cut_text("an empty view"),
        guess: cut_text("the range is empty"),
        areas: cut_list([]),
    }
}

/// The agent's call to fill a report in.
pub(crate) fn fill(h: &mut Window, session: &TestSession, agent: &CallContext, title: &str) -> Result<DraftId, CallError<ReportError>> {
    while_drawn(h, session.served().reports().draft(agent, draft(title)))
}

pub(crate) fn outcome(session: &TestSession, agent: &CallContext, id: DraftId) -> DraftOutcome {
    block_on(session.served().reports().outcome(agent, id)).expect("its own")
}

pub(crate) fn refusal<T>(answer: Result<T, CallError<ReportError>>) -> ReportError {
    match answer {
        Err(CallError::Api(why)) => why,
        Err(other) => panic!("a refusal of the window, not {other}"),
        Ok(_) => panic!("a refusal, not an answer"),
    }
}

#[test]
fn the_person_reads_all_of_it_then_saves_it() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("report.zip");
    let mut h = app(&session());
    let picker = Arc::new(Answers::new(file.clone()));
    h.state().app_mut().use_picker(picker.clone());
    open(&mut h);
    assert!(h.query_by_label_contains("~/bench.wwt was not read on HOST").is_some(), "{}", texts(&h));
    assert!(!texts(&h).contains("bench-7"), "no name of this PC shows");
    assert!(is_off(&h, SEND), "this app was given no inbox");
    write(&mut h, "Title", "The view is empty");
    h.run_steps(LOOKED_AT);
    assert!(!is_off(&h, SAVE), "all of it was on the screen");
    crate::picture::picture(&mut h, "report_window");

    press(&mut h, SAVE);
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    let suggested = picker.suggested();
    assert_eq!(suggested, [PathBuf::from("scopewright-report-2026-12-24-182005.zip")]);
    let report = read_file(&file).expect("it reads back");
    assert!(text(part(&report, "words")).contains("The view is empty"));
    assert!(text(part(&report, "log")).contains("~/bench.wwt"));
    assert_eq!(report.parts.len(), 3, "the words, the versions and the log: {:?}", report.parts);
}

#[test]
fn what_the_person_wrote_outlives_the_window() {
    let mut h = app(&session());
    open(&mut h);
    write(&mut h, "Title", "The view is empty");
    close(&mut h);
    until(&mut h, "it says so", |h| h.query_by_label_contains("Your report is kept until you quit").is_some());
    open(&mut h);
    assert_eq!(title(&h).as_deref(), Some("The view is empty"));
}

/// The person's report is still there after they wrote in the draft of an agent too.
#[test]
fn every_report_the_person_wrote_in_is_kept() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = session();
    let mut h = app(&session);
    h.state().app_mut().use_picker(Arc::new(Answers::new(folder.path().join("report.zip"))));
    let agent = agent(&session);
    open(&mut h);
    write(&mut h, "Title", "Mine");
    close(&mut h);
    fill(&mut h, &session, &agent, "Of the agent").expect("the window opens");
    until(&mut h, "the draft", is_open);
    write(&mut h, "Title", " and mine");
    close(&mut h);
    open(&mut h);
    assert!(title(&h).is_some_and(|title| title.contains("and mine")), "the one closed last");
    h.run_steps(LOOKED_AT);
    press(&mut h, SAVE);
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    close(&mut h);
    open(&mut h);
    assert_eq!(title(&h).as_deref(), Some("Mine"));
}

/// A save dialog that stays open until the test answers it.
struct Slow(Mutex<Option<Receiver<PathBuf>>>);

impl Picker for Slow {
    fn pick(&self, _ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn save(&self, _suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let answer = self.0.lock().expect("not poisoned").take().expect("asked once");
        Box::pin(async move { Ok(answer.await.ok()) })
    }
}

#[test]
fn words_written_while_the_save_dialog_is_open_are_not_lost() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (answer, dialog) = channel();
    let mut h = app(&session());
    h.state().app_mut().use_picker(Arc::new(Slow(Mutex::new(Some(dialog)))));
    open(&mut h);
    write(&mut h, "Title", "It stops");
    h.run_steps(LOOKED_AT);
    press(&mut h, SAVE);
    write(&mut h, "Title", " after a minute");
    let written = title(&h);
    assert_eq!(written.as_deref(), Some("It stops after a minute"));
    answer.send(folder.path().join("report.zip")).expect("the dialog waits");
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    close(&mut h);
    open(&mut h);
    assert_eq!(title(&h), written, "the file has none of the later words, so they are kept");
}

#[test]
fn an_issue_saves_the_file_shows_it_and_opens_the_page() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let reports = folder.path().join("reports");
    let shown: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let mut h = app(&session());
    open(&mut h);
    assert!(is_off(&h, ISSUE), "without a folder for the file");
    let kept = shown.clone();
    let show = move |folder: &Path| {
        kept.lock().expect("not poisoned").push(folder.to_owned());
        Ok(())
    };
    h.state().app_mut().use_report_folder(reports.clone(), show);
    h.run_steps(2);
    write(&mut h, "Title", "The view is empty");
    h.run_steps(LOOKED_AT);

    h.get_by_label(ISSUE).click();
    let mut opened = Vec::new();
    for _ in 0..200 {
        h.step();
        opened.extend(addresses(&h));
        if !opened.is_empty() {
            break;
        }
    }
    let [address] = opened.as_slice() else {
        panic!("one page, not {opened:?}")
    };
    assert!(address.starts_with("https://github.com/romixlab/scopewright/issues/new?"), "{address}");
    assert!(address.contains("view") && !address.contains("bench"), "no log line is in it: {address}");
    assert_eq!(*shown.lock().expect("not poisoned"), [reports.clone()]);
    let files: Vec<_> = std::fs::read_dir(&reports).expect("made").collect();
    assert_eq!(files.len(), 1, "the file to drop into the issue");
}

#[test]
fn an_area_is_in_the_report_without_its_terminals_and_values() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("report.zip");
    let mut h = app(&session());
    h.state().app_mut().use_picker(Arc::new(Answers::new(file.clone())));
    lasso(&mut h, Rect::from_min_size(pos2(300.0, 200.0), vec2(200.0, 100.0)));
    until(&mut h, "the menu", |h| h.query_by_label_contains("Prepare a bug report").is_some());
    h.get_by_label_contains("Prepare a bug report").click();
    until(&mut h, "the report window", is_open);
    until(&mut h, "its picture", |h| h.query_by_label("Terminals in the picture").is_some());
    let is_on = |h: &Window, name: &str| h.get_by_label(name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(is_on(&h, "Recorded data in the picture"));
    assert!(!is_on(&h, "Terminals in the picture"));
    until(&mut h, "it is drawn", |h| !is_off(h, SAVE));
    press(&mut h, SAVE);
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    let report = read_file(&file).expect("it reads back");
    assert!(matches!(part(&report, PICTURE), Some(Body::Png(png)) if png.starts_with(b"\x89PNG")));
    assert!(part(&report, "values").is_none(), "the values stay out until switched on");
}

#[test]
fn an_agent_fills_it_in_and_the_person_alone_lets_it_leave() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("report.zip");
    let session = session();
    let mut h = app(&session);
    let agent = agent(&session);
    let id = fill(&mut h, &session, &agent, "Empty view").expect("the window opens");
    until(&mut h, "the report window", is_open);
    assert!(h.query_all_by_label_contains("Written by claude-code").next().is_some(), "{}", texts(&h));
    assert!(h.query_by_label_contains("Likely cause, a guess").is_some());
    let said = texts(&h);
    assert!(!said.contains("/home/ada"), "its words name nobody either: {said}");

    let person = CallContext::local();
    let path = |file: &Path| cut_text(file.to_str().expect("a text"));
    let at_once = while_drawn(&mut h, session.served().reports().save(&person, path(&file)));
    assert_eq!(refusal(at_once), ReportError::NotNow, "nobody read it yet");
    h.run_steps(LOOKED_AT);
    crate::picture::picture(&mut h, "report_window_by_agent");
    assert!(addresses(&h).is_empty(), "no page opened by itself");
    assert_eq!(outcome(&session, &agent, id), DraftOutcome::Open);
    let nowhere = while_drawn(&mut h, session.served().reports().send(&person));
    assert_eq!(refusal(nowhere), ReportError::NoInbox, "this app was given no inbox");
    let inbox = FakeInbox::new();
    h.state().app_mut().use_report_inbox(inbox.address());
    let by_agent = while_drawn(&mut h, session.served().reports().send(&agent)).expect_err("a person sends");
    assert_eq!(by_agent.kind(), Some(ErrorKind::Denied));
    inbox.answer(CREATED);
    let sent = while_drawn(&mut h, session.served().reports().send(&person)).expect("the person's own command");
    assert_eq!(sent.as_str(), RECEIPT);
    let sent = vhrd_report::read(&inbox.taken()).expect("it reads back");
    assert!(text(part(&sent, "words")).contains("Empty view"));
    assert!(inbox.is_empty(), "the agent's call sent none");
    assert_eq!(outcome(&session, &agent, id), DraftOutcome::Sent);
    let again = while_drawn(&mut h, session.served().reports().send(&person));
    assert_eq!(refusal(again), ReportError::SentAlready);

    while_drawn(&mut h, session.served().reports().save(&person, path(&file))).expect("the person's own command");
    let report = read_file(&file).expect("it reads back");
    let words = text(part(&report, "words"));
    for filled in ["Empty view", "~/bench.wwt", "a curve", "an empty view", "the range is empty"] {
        assert!(words.contains(filled), "{filled:?} is in what leaves: {words}");
    }
    assert!(part(&report, "log").is_some(), "the app added its log lines: {:?}", report.parts);
    assert_eq!(report.parts.len(), 3, "and its versions: {:?}", report.parts);
    assert_eq!(outcome(&session, &agent, id), DraftOutcome::Saved);
    let again = while_drawn(&mut h, session.served().reports().save(&person, path(&file)));
    assert_eq!(refusal(again), ReportError::NotWritten, "no file is replaced");
}

#[test]
fn an_agent_changes_its_draft_but_not_the_persons_words() {
    let session = session();
    let mut h = app(&session);
    let agent = agent(&session);
    let id = fill(&mut h, &session, &agent, "Empty view").expect("the window opens");
    until(&mut h, "the report window", is_open);
    write(&mut h, "Title", " in XY");
    let written = title(&h);
    let at_once = fill(&mut h, &session, &agent, "Another title");
    assert_eq!(refusal(at_once), ReportError::NotNow, "the person gets to read it between two changes");
    h.run_steps(AGENT_WAITS);
    assert_eq!(fill(&mut h, &session, &agent, "Another title").expect("the same one"), id);
    h.run_steps(3);
    assert_eq!(title(&h), written, "the person's title stays");
    close(&mut h);
    assert_eq!(outcome(&session, &agent, id), DraftOutcome::Closed);

    open(&mut h);
    assert_eq!(title(&h), written, "closing it lost none of the person's words");
    assert_eq!(refusal(fill(&mut h, &session, &agent, "One more")), ReportError::Busy, "the person writes one");
}

#[test]
fn a_saved_report_is_shown_and_nothing_in_it_can_be_sent() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("from-outside.zip");
    let mut h = app(&session());
    h.state().app_mut().use_picker(Arc::new(Answers::new(file.clone())));
    open(&mut h);
    write(&mut h, "Title", "The view is empty");
    press(&mut h, SAVE);
    until(&mut h, "the file", |h| h.query_by_label_contains("Saved as").is_some());
    close(&mut h);

    // File, Open asks the same dialog
    h.key_press_modifiers(Modifiers::CTRL, Key::O);
    until(&mut h, "the report from outside", |h| h.query_by_label_contains("From outside").is_some());
    assert!(texts(&h).contains("The view is empty"));
    for button in [ISSUE, SAVE, SEND] {
        assert!(h.query_by_label(button).is_none(), "{button} is not there");
    }
    h.get_by_label(CLOSE).click();
    h.run_steps(4);

    let broken = folder.path().join("broken.zip");
    std::fs::write(&broken, b"no zip").expect("written");
    h.state().app_mut().open_file(broken);
    until(&mut h, "why not", |h| h.query_by_label_contains("broken.zip did not open as a report").is_some());
}

/// A report that an app saved while `ve_report` of vhrd_egui wrote the file.
#[test]
fn a_report_of_an_app_on_egui_0_36_opens() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("report-0.36.zip");
    std::fs::write(&file, include_bytes!("../fixtures/saved/report-0.36.zip")).expect("written");
    let report = read_file(&file).expect("it reads");
    assert!(text(part(&report, "words")).contains("The view is empty"));
    assert!(text(part(&report, "log")).contains("~/bench.wwt"));
    let mut h = app(&session());
    h.state().app_mut().open_file(file);
    until(&mut h, "the old report", |h| h.query_by_label_contains("From outside").is_some());
    assert!(texts(&h).contains("The view is empty"));
}

#[test]
fn a_crash_starts_a_report_with_its_note() {
    let mut h = app(&session());
    let source = crate::updates::idle();
    h.state().app_mut().use_updates(&h.ctx, source, Relaunch::new());
    let note = CrashNote {
        time: UNIX_EPOCH + Duration::from_secs(1_798_136_000),
        release: ReleaseId::new("0.4.1").expect("an id"),
        ended: Ended::Signal(6),
        stderr_tail: "scopewright: about to abort in /home/ada/try\n".to_owned(),
    };
    let notice = CrashNotice::new("Scopewright", PathBuf::from("/home/ada/crashes/1.toml"), note);
    h.state().app_mut().show_crash(&h.ctx, notice);
    h.run_steps(4);
    h.get_by_label(REPORT).click();
    until(&mut h, "the report window", is_open);
    let said = texts(&h);
    assert!(said.contains("about to abort in ~/try"), "{said}");
    assert!(!said.contains("/home/ada"), "{said}");
}

/// A file that is not there and a file beside a command end before any window opens.
#[test]
fn the_command_line_refuses_a_file_it_cannot_open() {
    let home = tempfile::tempdir().expect("a scratch home");
    let refused = |args: &[&str]| {
        let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_scopewright"));
        let ended = program.args(args).current_dir(home.path()).env("HOME", home.path()).output().expect("it runs");
        assert!(!ended.status.success(), "{args:?}");
        String::from_utf8_lossy(&ended.stderr).into_owned()
    };
    assert!(refused(&["gone.zip"]).contains("there is no file gone.zip"));
    assert!(refused(&["gone.zip", "check"]).contains("give it without a command"));
}
