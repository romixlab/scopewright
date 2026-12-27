//! Scripts tied to places of the timeline (SCR-13): put there from a lane's menu, asked about before their first play, and
//! run as play crosses them, never by a jump.

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{Project as _, Session as _};
use sw_script_api::{EntryListOwned, NewScriptOwned, ScriptEntryStateOwned, ScriptId, ScriptUse, Scripts as _, TextChangeOwned};
use sw_script_track_ui::{PLAY_WITHOUT, PUT_MENU, RUN_THEM};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

use crate::agents::StillClock;
use crate::keep::{until, while_drawn};
use crate::picture::picture;
use crate::project_layout::quit;
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::tabs::{SOUND_LANE, at, clip};
use crate::ui::{Settled, app_on};

const PLAY: &str = "Play";
/// The script of these tests.
pub(crate) const NAME: &str = "greets";
/// The samples of the sound on the timeline: 8 s at 48 kHz.
const SAMPLES: usize = 384_000;

/// The app on `session` with a sound and the script [NAME], which prints a line.
fn app(session: &TestSession) -> Harness<'static, Settled> {
    app_with(session, "print(\"met\");")
}

/// The app on `session` with a sound and the script [NAME] of `text`.
pub(crate) fn app_with(session: &TestSession, text: &str) -> Harness<'static, Settled> {
    let dir = tempfile::tempdir().expect("a folder");
    let clicks = sw_sound_testkit::clicks(16, SAMPLES, &[SAMPLES / 4], 96);
    clip(session, &dir.path().join("sound.wav"), SessionTime::new(Nanos::new(0)), &clicks);
    worker_beside();
    let mut h = app_on(session.clone());
    make(session, text);
    h.run_steps(4);
    h
}

fn make(session: &TestSession, text: &str) -> ScriptId {
    let script = NewScriptOwned {
        name: MaxLen::new(NAME.to_owned()).expect("a name"),
        used_as: ScriptUse::Program,
        text: MaxLen::new(text.to_owned()).expect("a text"),
    };
    block_on(session.served().scripts().create(&CallContext::local(), script)).expect("made")
}

pub(crate) fn entries(session: &TestSession) -> EntryListOwned {
    session.commands().script_entries()
}

fn state(session: &TestSession) -> ScriptEntryStateOwned {
    entries(session).entries.first().expect("on the timeline").state.clone()
}

/// Steps frames until the card asks: its first frame only measures it.
pub(crate) fn asks(h: &mut Harness<'static, Settled>) {
    until(h, "the card asks", |h| h.query_by_label(RUN_THEM).is_some());
    h.run_steps(4);
}

/// Steps frames until the script ran to its end.
fn ran(h: &mut Harness<'static, Settled>, session: &TestSession) {
    let is_over = |state: &ScriptEntryStateOwned| {
        use ScriptEntryStateOwned::{Idle, Running, Waiting};
        !matches!(state, Idle | Waiting | Running(_))
    };
    until(h, "the script started and ended", |_| is_over(&state(session)));
    let state = state(session);
    assert!(matches!(state, ScriptEntryStateOwned::Ran(_)), "{state:?}");
}

/// How many runs of scripts the session lists.
fn runs(session: &TestSession) -> usize {
    block_on(session.served().scripts().runs(&CallContext::local())).expect("listed").len()
}

/// The point at `share` of the width of the lane of the sound.
pub(crate) fn on_lane(h: &Harness<'static, Settled>, share: f32) -> Pos2 {
    let head = h.get_by_label(SOUND_LANE).rect();
    let (left, right) = (330.0, 1_080.0);
    pos2(left + (right - left) * share, head.center().y)
}

pub(crate) fn press(h: &mut Harness<'static, Settled>, pos: Pos2, button: PointerButton) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

pub(crate) fn click(h: &mut Harness<'static, Settled>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// Puts the script at the middle of the lane, by its menu.
pub(crate) fn put(h: &mut Harness<'static, Settled>, session: &TestSession) {
    let middle = on_lane(h, 0.5);
    press(h, middle, PointerButton::Secondary);
    click(h, &format!("{PUT_MENU} \u{23f5}"));
    click(h, NAME);
    until(h, "the script is on the timeline", |_| entries(session).entries.len() == 1);
}

/// Sets the playhead at `share` of the lane and plays.
fn play_from(h: &mut Harness<'static, Settled>, share: f32) {
    let from = on_lane(h, share);
    press(h, from, PointerButton::Primary);
    h.get_by_role_and_label(Role::Button, PLAY).click();
    h.run_steps(2);
}

fn stop(h: &mut Harness<'static, Settled>) {
    if h.query_by_role_and_label(Role::Button, "Pause").is_some() {
        h.get_by_role_and_label(Role::Button, "Pause").click();
        h.run_steps(2);
    }
}

fn plays(h: &Harness<'static, Settled>) -> bool {
    h.query_by_role_and_label(Role::Button, "Pause").is_some()
}

#[test]
fn a_script_put_by_the_menu_asks_once_and_runs_as_play_crosses_it() {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    let mut h = app(&session);
    put(&mut h, &session);
    h.get_by_label("greets, not started");
    picture(&mut h, "script_track");

    play_from(&mut h, 0.3);
    asks(&mut h);
    assert!(!plays(&h), "play waits for the answer");
    assert_eq!(runs(&session), 0, "nothing ran before it");
    h.get_by_label(PLAY_WITHOUT);
    picture(&mut h, "script_track_card");
    click(&mut h, RUN_THEM);
    ran(&mut h, &session);
    assert!(h.query_by_label(RUN_THEM).is_none(), "the card is gone");
    assert_eq!(runs(&session), 1);
    until(&mut h, "its flag says so", |h| h.query_by_label("greets, ran").is_some());
    stop(&mut h);

    // past it: nothing starts
    play_from(&mut h, 0.8);
    until(&mut h, "it plays, and asks no more", plays);
    h.run_steps(4);
    stop(&mut h);
    assert_eq!(runs(&session), 1, "a jump past it starts nothing");
}

#[test]
fn a_script_with_another_text_asks_again() {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
    let mut h = app(&session);
    put(&mut h, &session);
    play_from(&mut h, 0.3);
    asks(&mut h);
    click(&mut h, RUN_THEM);
    ran(&mut h, &session);
    stop(&mut h);

    let (cx, served) = (CallContext::local(), session.served());
    let script = entries(&session).entries[0].script;
    let read = block_on(served.scripts().get(&cx, script)).expect("read");
    let other = TextChangeOwned::Whole(MaxLen::new("print(\"other\");".to_owned()).expect("a text"));
    block_on(served.scripts().edit(&cx, script, read.info.revision, other)).expect("changed");
    h.run_steps(3);
    play_from(&mut h, 0.3);
    asks(&mut h);
    click(&mut h, PLAY_WITHOUT);
    until(&mut h, "it plays without", plays);
    h.run_steps(6);
    assert_eq!(runs(&session), 1, "the new text ran nowhere");
}

/// A session on files under `root` whose clock stands, in a run of the app named `record`.
fn on_files(root: &Path, record: [u8; 16]) -> TestSession {
    let place = (root.to_owned(), sw_commands::Limits::default());
    TestSession::on_files_at("roman", record, place, Arc::new(StillClock)).expect("an untitled project")
}

/// Saves a project with the script on its timeline to `file`.
fn saved_with_one(root: &Path, file: &Path) {
    let session = on_files(root, [1; 16]);
    let mut h = app(&session);
    put(&mut h, &session);
    while_drawn(&mut h, session.served().session().project().save_as(&CallContext::local(), at(file))).expect("saved");
    quit(h, session);
}

#[test]
fn a_project_from_another_pc_plays_and_starts_nothing() {
    let (there, here) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let file = here.path().join("sent.wwt");
    saved_with_one(there.path(), &file);

    let session = on_files(here.path(), [2; 16]);
    let mut h = app_on(session.clone());
    block_on(session.served().session().open(&CallContext::local(), at(&file))).expect("opened");
    until(&mut h, "the lane says it is off", |h| h.query_by_label_contains("came with this project").is_some());
    picture(&mut h, "script_track_foreign");
    play_from(&mut h, 0.3);
    until(&mut h, "it plays at once", plays);
    h.run_steps(8);
    assert!(h.query_by_label(RUN_THEM).is_none(), "nothing asks");
    assert_eq!(runs(&session), 0);
}
