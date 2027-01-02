//! The session's keeping (PLAT-8): its size and place on the bottom bar, a save and a spill that run while the window
//! works on, a notice of when and why it spilled, and closing it with unsaved changes asks Save, Discard or Cancel,
//! from the File menu's Close session and from the window's close button.

use egui::{Key, Modifiers, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT as _, Queryable};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _};
use sw_commands::{SAVE_TASK, SPILL_TASK};
use sw_fake_device::{FakePortwright, vbus_cycle_args, vbus_cycle_path};
use sw_session_host::HeldTasks;
use sw_session_ui::{ASK_CANCEL, ASK_DISCARD, ASK_SAVE, ASK_TITLE};
use wire_weaver::CallContext;
use ww_si::Millis;

use scopewright::session::Session;

use crate::settled::TestSession;
use crate::ui::Settled;
use crate::ui::app_on;

/// How many frames an answer of the session may take.
pub(crate) const FRAMES_MAX: usize = 40;

/// Between two looks once [FRAMES_MAX] are drawn.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(10);

/// The longest [until] looks on once [FRAMES_MAX] are drawn.
const LOOK_MAX: std::time::Duration = std::time::Duration::from_secs(20);

/// Runs `call` on a thread of its own while the app draws, for a call the app answers at a frame, such as a save
/// asking for the windows' arrangement; its answer. It waits as long as the call does: each has its own limits, and a busy
/// machine takes its time for the frames that one needs.
pub(crate) fn while_drawn<T: Send>(h: &mut Harness<'static, Settled>, call: impl Future<Output = T> + Send) -> T {
    std::thread::scope(|scope| {
        let running = scope.spawn(|| block_on(call));
        let mut frames = 0;
        while !running.is_finished() {
            step_on(h, &mut frames);
            std::thread::yield_now();
        }
        running.join().expect("the call ends")
    })
}

/// One more frame of a wait that drew `frames`; after [FRAMES_MAX] each leaves the processor to the threads it waits for.
pub(crate) fn step_on(h: &mut Harness<'static, Settled>, frames: &mut usize) {
    h.step();
    *frames += 1;
    if *frames > FRAMES_MAX {
        std::thread::sleep(PAUSE);
    }
}

/// `session` with a fake Portwright under role `pw0`, cycled once by the person: a tape not saved.
pub(crate) fn with_data(session: &Session) {
    cycled(session, mounted(session));
}

/// The place of a fake Portwright mounted under role `pw0`.
pub(crate) fn mounted(session: &Session) -> u32 {
    session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role")
}

/// The person cycles the device at `index` once, in the window's session.
pub(crate) fn cycled(session: &Session, index: u32) {
    let cx = CallContext::local();
    let slot = block_on(session.served().devices(&cx, index)).expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    block_on(slot.call(&cx, &vbus_cycle_path(), args)).expect("the cycle runs");
}

/// The person closes the main window: one frame.
pub(crate) fn close_window(h: &mut Harness<'static, Settled>) {
    h.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    h.step();
}

/// What the last frame sent the main window's system window.
pub(crate) fn window_commands(h: &Harness<'static, Settled>) -> Vec<ViewportCommand> {
    let root = h.output().viewport_output.get(&ViewportId::ROOT);
    root.map(|out| out.commands.clone()).unwrap_or_default()
}

/// Whether the session of `session` has unsaved changes.
pub(crate) fn unsaved(session: &Session) -> bool {
    block_on(session.served().session().current(&CallContext::local()))
        .expect("the one session")
        .unsaved
}

/// Steps frames until `shown` holds: [FRAMES_MAX] at least, and on while a loaded machine's readers are behind, at most
/// [LOOK_MAX].
pub(crate) fn until(h: &mut Harness<'static, Settled>, what: &str, shown: impl Fn(&Harness<'static, Settled>) -> bool) {
    let deadline = std::time::Instant::now() + LOOK_MAX;
    let mut frames = 0;
    while frames < FRAMES_MAX || std::time::Instant::now() < deadline {
        if shown(h) {
            return;
        }
        step_on(h, &mut frames);
    }
    panic!("{what} within {frames} frames and {LOOK_MAX:?}; the window shows:\n{}", texts(h));
}

/// What the window says, a line per widget, for the message of a wait that failed: its label, else its text.
pub(crate) fn texts(h: &Harness<'static, Settled>) -> String {
    let all = h.query_all(By::new().predicate(|_| true));
    let labels: Vec<String> = all
        .filter_map(|node| node.accesskit_node().label().or_else(|| node.accesskit_node().value()))
        .collect();
    labels.join("\n")
}

/// The app over a session with unsaved data, the ask not open. A save asks the save dialog, which takes the free
/// name it suggests.
pub(crate) fn app_with_data(session: &TestSession) -> Harness<'static, Settled> {
    with_data(session);
    let mut h = app_on(session.clone());
    h.state_mut().app_mut().use_picker(Arc::new(crate::open::TakesSuggested));
    until(&mut h, "the bottom bar shows the session in RAM", |h| h.query_by_label_contains("RAM").is_some());
    assert!(h.query_by_label(ASK_TITLE).is_none(), "nothing asks before a close");
    h
}

/// The ask is open with its three choices.
pub(crate) fn asks(h: &mut Harness<'static, Settled>) {
    until(h, "the close ask", |h| h.query_by_label(ASK_TITLE).is_some());
    h.get_by_label(ASK_SAVE);
    h.get_by_label(ASK_DISCARD);
    h.get_by_label(ASK_CANCEL);
}

#[test]
fn closing_an_unsaved_session_asks_save_discard_or_cancel() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);

    h.get_by_label(ASK_CANCEL).click();
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(unsaved(&session), "Cancel keeps the session as it was");

    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    h.get_by_label(ASK_DISCARD).click();
    until(&mut h, "the ask closes on Discard", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(!unsaved(&session), "the session closed and a new, empty one took its place");
}

#[test]
fn closing_the_window_with_unsaved_changes_asks_first() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_with_data(&session);
    close_window(&mut h);
    asks(&mut h);
    let without_disk = h.get_by_label(ASK_SAVE);
    assert!(without_disk.accesskit_node().is_disabled(), "a session without a disk has nowhere to save");
    h.get_by_label(ASK_CANCEL).click();
    until(&mut h, "the ask closes on Cancel", |h| h.query_by_label(ASK_TITLE).is_none());
    assert!(unsaved(&session), "the window stays, the session as it was");
}

#[test]
fn save_in_the_ask_saves_to_the_suggested_path_then_closes() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    asks(&mut h);
    until(&mut h, "Save is on", |h| !h.get_by_label(ASK_SAVE).accesskit_node().is_disabled());
    assert!(!filled_red(&h, ASK_SAVE), "Save is a plain button");
    h.get_by_label(ASK_SAVE).click();
    until(&mut h, "the ask closes on Save", |h| h.query_by_label(ASK_TITLE).is_none());

    let saved: Vec<_> = std::fs::read_dir(root.path().join("projects")).expect("the projects folder").collect();
    assert_eq!(saved.len(), 1, "one project saved under its suggested name");
    let name = saved[0].as_ref().expect("an entry").file_name();
    assert!(name.to_string_lossy().starts_with("pw0-"), "named after the first role: {name:?}");
    assert!(!unsaved(&session), "the session closed after its save");
}

/// Whether the control `label` is filled as the one main button of a view is.
fn filled_red(h: &Harness<'static, Settled>, label: &str) -> bool {
    sw_ui_testkit::filled_with(h, label, ve_theme::Tokens::of(&h.ctx, h.ctx.theme()).colors.primary)
}

/// Whether some node of `h` has a label holding `text`.
pub(crate) fn shows(h: &Harness<'static, Settled>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The save held by `tasks`, run to its end on the test's thread.
pub(crate) fn run_held_save(tasks: &HeldTasks) {
    let mut work = tasks.take().expect("a save is held");
    while futures_lite::future::block_on(futures_lite::future::poll_once(work.as_mut())).is_none() {}
}

#[test]
fn frames_go_on_while_a_save_runs_and_the_bar_shows_it() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let limits = sw_commands::Limits::default();
    let (session, tasks) =
        TestSession::on_files_holding("roman", [1; 16], (root.path().to_owned(), limits), SAVE_TASK).expect("an untitled project");
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the jobs show the save", |h| shows(h, "Saving the session"));
    for _ in 0..FRAMES_MAX {
        h.step();
    }
    let jobs = block_on(session.served().session().jobs().list(&CallContext::local()))
        .expect("listed")
        .into_inner();
    let save = jobs.iter().find(|job| job.path.as_str() == "session.project.save_as").expect("the save is a job");
    assert_eq!(save.state, JobStateOwned::Running, "frames rendered while the save waits: {save:?}");
    assert!(shows(&h, "Saving the session"), "the jobs show the save as long as it runs");
    h.get_by_label_contains("Saving the session").click();
    h.run_steps(2);
    assert!(h.query_by_label("Cancel").is_none(), "a save offers no Cancel");

    run_held_save(&tasks);
    until(&mut h, "the bar shows the session saved", |h| !shows(h, "Saving the session"));
    assert!(!unsaved(&session), "saved");
    assert!(shows(&h, "Saved"), "the bar says where it lies");
}

#[test]
fn closing_the_window_while_a_save_runs_waits_for_its_end() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let limits = sw_commands::Limits::default();
    let (session, tasks) =
        TestSession::on_files_holding("roman", [1; 16], (root.path().to_owned(), limits), SAVE_TASK).expect("an untitled project");
    let mut h = app_with_data(&session);
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "the jobs show the save", |h| shows(h, "Saving the session"));
    close_window(&mut h);
    assert!(window_commands(&h).contains(&ViewportCommand::CancelClose), "the window stays while the save runs");
    assert!(h.query_by_label(ASK_TITLE).is_none(), "nothing to ask: the save is on its way");

    run_held_save(&tasks);
    for _ in 0..FRAMES_MAX {
        h.step();
        if window_commands(&h).contains(&ViewportCommand::Close) {
            assert!(!unsaved(&session), "the window closes on a saved session");
            return;
        }
    }
    panic!("the window closes once the save ends, within {FRAMES_MAX} frames");
}

#[test]
fn frames_go_on_while_a_spill_copies_the_session() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let limits = sw_commands::Limits::default();
    let (session, tasks) =
        TestSession::on_files_holding("roman", [1; 16], (root.path().to_owned(), limits), SPILL_TASK).expect("an untitled project");
    let mut h = app_with_data(&session);
    let cx = CallContext::local();
    let served = session.served();
    let area = served.session();
    let project = area.project();
    let mut spill = Box::pin(project.spill(&cx));
    let answered = block_on(futures_lite::future::poll_once(spill.as_mut()));
    assert!(answered.is_none(), "the spill copies on a task of its own");
    let mut work = tasks.take().expect("the spill's copy is held");

    with_data(&session);
    for _ in 0..FRAMES_MAX {
        h.step();
    }
    assert!(shows(&h, "RAM"), "frames rendered while the copy waits, the session still in RAM");
    while block_on(futures_lite::future::poll_once(work.as_mut())).is_none() {}
    block_on(spill).expect("spilled");
    until(&mut h, "the bar shows the session in the untitled folder", |h| shows(h, "On disk in untitled/"));
}

#[test]
fn a_spill_says_when_and_why_in_a_notice() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let mut h = app_with_data(&session);
    block_on(session.served().session().project().spill(&CallContext::local())).expect("spilled");
    until(&mut h, "a notice says when and why", |h| {
        shows(h, "The session moved to disk. At 0:") && shows(h, " on the session's clock")
    });
    assert!(shows(&h, "session.project.spill moved its"), "the notice names the reason");
    assert!(shows(&h, "On disk in untitled/"), "the bar says where");
    h.get_by_label_contains("On disk in untitled/").click();
    until(&mut h, "the item's popover offers Save as", |h| {
        h.query_by_label("Save as").is_some_and(|b| !b.accesskit_node().is_disabled())
    });
    assert!(!filled_red(&h, "Save as"), "Save as is a plain button");
}

#[test]
fn the_bar_says_what_happens_at_the_ram_limit_and_spills_from_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let limits = sw_commands::Limits {
        memory_full: sw_settings::MemoryFull::DropOldest,
        ..sw_commands::Limits::default()
    };
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), limits).expect("an untitled project");
    let mut h = app_with_data(&session);
    until(&mut h, "the bar says what happens at the limit", |h| shows(h, "Limit: drop oldest"));
    assert!(shows(&h, "RAM \u{2007}\u{2007}0%"), "how full its RAM limit is");
    h.get_by_label_contains("Limit: drop oldest").click();
    until(&mut h, "the popover offers a spill", |h| h.query_by_label("Spill to disk").is_some());
    assert!(h.query_by_label("Save as").is_some(), "and Save as");
    let enabled = |h: &Harness<'static, Settled>| h.query_by_label("Spill to disk").is_some_and(|b| !b.accesskit_node().is_disabled());
    until(&mut h, "Spill is on once the popover is laid out", enabled);
    assert!(!h.get_by_label("Save as").accesskit_node().is_disabled(), "Save as is on");
    assert!(!filled_red(&h, "Save as"), "Save as is a plain button");
    h.get_by_label("Spill to disk").click();
    until(&mut h, "the bar shows the session in the untitled folder", |h| shows(h, "On disk in untitled/"));
    assert!(!shows(&h, "Limit: "), "on disk, the RAM limit is no more the bar's");
}

#[test]
fn by_default_a_full_session_stops() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session =
        TestSession::on_files("roman", [1; 16], root.path().to_owned(), sw_commands::Limits::default()).expect("an untitled project");
    let mut h = app_with_data(&session);
    until(&mut h, "the bar says what happens at the limit", |h| shows(h, "Limit: stop"));
}
