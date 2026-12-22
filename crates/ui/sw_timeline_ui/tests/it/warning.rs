//! The tile's status light warns about the analyses while they cannot be read or a command on them failed, and stops
//! once that is over (TL-280).

use crate::session::TestSession;
use crate::sound::{RATE, opened_in, person_at_held};
use crate::spectrogram::{choose, crackling, open_menu};
use crate::{State, harness_stepped, settle};
use egui_kittest::Harness;
use eventfull_view::status::LaneState;
use sw_actors::Connection;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_api_types::{PolicyOwned, TrackId};
use sw_commands::Tick;
use sw_sound::TrackSound;
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use ve_widget::ve_frame::Status;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// A session whose policy refuses every command, a clip of a sound in it, with the policy that was in force and the
/// sound's track.
fn refusing(dir: &std::path::Path) -> (TestSession, PolicyOwned, TrackId) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    opened_in(&commands, dir, RATE, &crackling());
    let sound = TrackSound::at(&commands.captures(), Tick(1)).expect("read").expect("a sound").track();
    let policy = commands.actors().policy();
    rule_by(&commands, PolicyOwned { rules: MaxLen::new(Vec::new()).expect("empty") });
    (commands, policy, sound)
}

/// Rules the session's commands by `policy`.
fn rule_by(commands: &TestSession, policy: PolicyOwned) {
    commands.actors().set_policy(Connection::LOCAL, policy).expect("the person sets it");
}

/// The timeline of `commands`, each step a quarter second.
fn timeline(commands: &TestSession) -> Harness<'static, State> {
    harness_stepped(commands.clone(), TimelinePanel::default(), ([1100.0, 700.0], 0.25))
}

/// What the tile's light warns about.
fn warning(h: &Harness<'_, State>) -> Option<String> {
    let (status, why) = h.state().panel.frame_spec().led?;
    assert_eq!(status, Status::Warn, "{why}");
    Some(why)
}

#[test]
fn the_light_stops_warning_once_the_analyses_read_again() {
    let dir = tempfile::tempdir().expect("a folder");
    let (commands, policy, _) = refusing(dir.path());
    let mut h = timeline(&commands);
    h.run_steps(12);
    let warned = warning(&h).expect("the read is refused");
    assert!(warned.starts_with("The analyses could not be read: "), "{warned}");
    rule_by(&commands, policy);
    // A read that failed runs again a second later.
    h.run_steps(12);
    assert_eq!(warning(&h), None, "the analyses are read");
}

#[test]
fn the_light_stops_warning_about_the_project_left() {
    let dir = tempfile::tempdir().expect("a folder");
    let (commands, policy, sound) = refusing(dir.path());
    let nothing = commands.actors().policy();
    rule_by(&commands, policy.clone());
    let mut h = timeline(&commands);
    settle(&mut h);
    assert_eq!(warning(&h), None, "nothing to warn about");
    open_menu(&mut h, sound);
    choose(&mut h, "Analyse ⏵");
    rule_by(&commands, nothing);
    choose(&mut h, "Spectrogram");
    let warned = warning(&h).expect("the command is refused");
    assert!(warned.starts_with("Spectrogram failed: "), "{warned}");
    h.step();
    let state = h.state().panel.lane_state(sound);
    assert_eq!(state, Some(&LaneState::Failed { reason: warned.clone() }), "the lane it was chosen on says so too");
    rule_by(&commands, policy);
    h.run_steps(12);
    assert_eq!(warning(&h), Some(warned), "the command did not run since");

    let served = commands.served();
    let name = MaxLen::new("next".to_owned()).expect("fits");
    futures_lite::future::block_on(served.session().new(&CallContext::local(), name)).expect("a new session");
    settle(&mut h);
    assert_eq!(warning(&h), None, "the new project's analyses did not fail");
    let state = h.state().panel.lane_state(sound);
    assert!(!matches!(state, Some(LaneState::Failed { .. })), "{state:?}");
}
