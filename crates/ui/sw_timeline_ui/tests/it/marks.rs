//! Markers put through `view.mark` show at once in every timeline of the session, whoever put them and on whatever
//! (TL-366): a chip on the markers' lane with kind, name and author, a shape on the ruler and in the overview. A click
//! goes there.

use crate::comments::drag;
use crate::session::TestSession;
use crate::sound::{RATE, opened_in};
use crate::views::beside;
use crate::{HELD_AT_NS, PERSON, Side, State, SteppingClock, cycled, harness, harness_of, settle};
use egui::Pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::path::Path;
use std::sync::Arc;
use sw_actors::{Actors, Connection, Joining, Settings, actor_id};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{PROJECT_PATH_MAX, Project as _, ProjectPathOwned, Session as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{ActorKind, Face, ItemRef, MarkerKind, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_commands::Commands;
use sw_sound::TrackSound;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The agent's connection.
const AGENT: Connection = Connection(1);
/// Seconds of the test's sound file.
const SECONDS: u32 = 20;

fn ns(secs: f64) -> SessionTime {
    #[expect(clippy::cast_possible_truncation, reason = "a time of the test")]
    SessionTime::new(Nanos::new((secs * 1e9) as i64))
}

fn time(secs: f64) -> TargetOwned {
    TargetOwned::Time(ns(secs))
}

/// Puts a marker through the session's commands, as the person or as the agent.
fn mark(commands: &Commands, by: ActorKind, (target, name, kind): (TargetOwned, &str, MarkerKind)) {
    let cx = match by {
        ActorKind::Agent => CallContext::local().with_connection(ConnectionId(AGENT.0)),
        _ => CallContext::local(),
    };
    let name = MaxLen::new(name.to_owned()).expect("a short name");
    let served = commands.clone().served();
    futures_lite::future::block_on(served.view().mark(&cx, target, name, kind)).expect("marked");
}

/// The person and an agent on a session with files under `dir`, held at [HELD_AT_NS].
fn on_files(dir: &Path) -> TestSession {
    let clock = Arc::new(SteppingClock::new(HELD_AT_NS));
    let now = sw_session_host::Clock::now(clock.as_ref());
    let actors = Actors::new(PERSON, Settings::default(), now).expect("the person joins");
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    actors.join(AGENT, &joining, now).expect("the agent joins");
    TestSession::on_files(Arc::new(actors), clock, sw_paths::Folders::under(dir.to_path_buf()))
}

/// Opens a quiet sound file of [SECONDS] from time 0 in `commands`: its track.
fn sound(commands: &Commands, dir: &Path) -> TrackId {
    let samples: Vec<i64> = (0..i64::from(RATE * SECONDS)).map(|k| (k % 80) * 100 - 4_000).collect();
    opened_in(commands, dir, RATE, &samples)
}

/// The labels of the markers put by [five], as the lane has them.
const FIVE: [&str; 5] = [
    "Note quiet start, claude-code#1 (agent)",
    "Flag bells, ada (person)",
    "Bookmark verse, claude-code#1 (agent)",
    "Issue clip, claude-code#1 (agent)",
    "Note outro, ada (person)",
];

/// A marker of each kind on a time, by the agent and the person.
fn five(commands: &Commands) {
    mark(commands, ActorKind::Agent, (time(1.0), "quiet start", MarkerKind::Note));
    mark(commands, ActorKind::Person, (time(5.0), "bells", MarkerKind::Flag));
    mark(commands, ActorKind::Agent, (time(9.0), "verse", MarkerKind::Bookmark));
    mark(commands, ActorKind::Agent, (time(13.0), "clip", MarkerKind::Issue));
    mark(commands, ActorKind::Person, (time(17.0), "outro", MarkerKind::Note));
}

/// Asserts that every timeline of the window, `count` of them, shows the markers of [five] on the lane, on the ruler and in
/// the overview.
fn all_show(h: &Harness<'_, State>, count: usize) {
    let shown = |label: &str| h.query_all_by_label(label).count();
    for label in FIVE {
        assert_eq!(shown(&format!("{label} in the overview")), count, "{label} in the overview");
        assert_eq!(shown(label), count, "{label} on the lane");
        assert_eq!(shown(&format!("{label} on the ruler")), count, "{label} on the ruler");
    }
}

/// Presses and lets go at the middle of the one widget called `label`.
fn click(h: &mut Harness<'_, State>, label: &str) {
    let at: Pos2 = h.get_by_label(label).rect().center();
    drag(h, at, at);
    h.run_steps(2);
}

#[test]
fn markers_on_times_show_at_once_in_every_timeline_of_an_untitled_project() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let commands = on_files(dir.path());
    sound(&commands, dir.path());
    let mut h = harness(commands.clone());
    beside(&mut h, Side::Timeline(Box::default()));
    settle(&mut h);
    assert!(h.query_by_label_contains("in the overview").is_none(), "no marker yet");
    five(&commands);
    h.run_steps(3);
    assert_eq!(h.state().panel.error(), None);
    all_show(&h, 2);
}

#[test]
fn markers_show_in_a_saved_project_and_once_it_is_opened_again() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let file = dir.path().join("song.wwt").to_str().expect("a scratch path is text").to_owned();
    let path = || ProjectPathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.clone()).expect("a short path"));
    let cx = CallContext::local();
    let first = on_files(&dir.path().join("first"));
    sound(&first, dir.path());
    let served = first.clone().served();
    futures_lite::future::block_on(served.session().project().save_as(&cx, path())).expect("saved");
    five(&first);
    let mut h = harness(first.clone());
    ve_theme::setup(&h.ctx);
    settle(&mut h);
    h.snapshot_options("markers", &sw_ui_testkit::snapshot_options());
    all_show(&h, 1);
    futures_lite::future::block_on(served.session().project().save(&cx)).expect("saved again");
    drop((h, served));
    first.quit();

    let second = on_files(&dir.path().join("second"));
    futures_lite::future::block_on(second.clone().served().session().open(&cx, path())).expect("opened");
    let mut h = harness_of(second, TimelinePanel::default());
    settle(&mut h);
    all_show(&h, 1);
}

#[test]
fn a_click_on_a_marker_goes_there_from_the_lane_the_ruler_and_the_overview() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let commands = on_files(dir.path());
    sound(&commands, dir.path());
    five(&commands);
    let mut h = harness(commands);
    settle(&mut h);
    let cursor = |h: &Harness<'_, State>| h.state().panel.cursor().map(|at| at.0);
    click(&mut h, FIVE[1]);
    assert_eq!(cursor(&h), Some(5_000_000_000), "from the lane");
    click(&mut h, &format!("{} on the ruler", FIVE[3]));
    assert_eq!(cursor(&h), Some(13_000_000_000), "from the ruler");
    click(&mut h, &format!("{} in the overview", FIVE[4]));
    settle(&mut h);
    assert_eq!(cursor(&h), Some(17_000_000_000), "from the overview");
}

/// A marker on a track, a stretch of it or an item says what it is on and stands where that lies.
#[test]
fn markers_on_a_track_a_stretch_and_an_item_show_on_their_lane() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let run = commands
        .captures()
        .store()
        .project()
        .state()
        .runs
        .keys()
        .next()
        .copied()
        .expect("the run of the act");
    let track = TrackRef { run, track: lane };
    let item = ItemRef { run, track: lane, ordinal: 0 };
    mark(&commands, ActorKind::Person, (TargetOwned::Track(track), "all of it", MarkerKind::Note));
    let range = TimeRange { start: ns(3.0), end: ns(4.0) };
    mark(&commands, ActorKind::Person, (TargetOwned::Stretch { track, range }, "odd", MarkerKind::Issue));
    mark(&commands, ActorKind::Person, (TargetOwned::Item(item), "the cycle", MarkerKind::Bookmark));
    let mut h = harness(commands);
    ve_theme::setup(&h.ctx);
    settle(&mut h);
    h.snapshot_options("markers_on_a_track", &sw_ui_testkit::snapshot_options());
    for label in ["Note all of it", "Issue odd", "Bookmark the cycle"] {
        assert!(h.query_by_label(&format!("{label}, ada (person)")).is_some(), "{label}");
    }
}

/// Many markers on one spot stand as one with their count, and a click on it zooms until they part.
#[test]
fn markers_too_close_to_tell_apart_are_counted_and_part_on_a_click() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let commands = on_files(dir.path());
    let track = sound(&commands, dir.path());
    assert_eq!(
        TrackSound::at(&commands.captures(), sw_capture::Tick(1))
            .expect("a read")
            .expect("the clip")
            .track(),
        track
    );
    mark(&commands, ActorKind::Agent, (time(15.0), "far", MarkerKind::Flag));
    for (at, name) in [(5.0, "a"), (5.01, "b"), (5.02, "c")] {
        mark(&commands, ActorKind::Person, (time(at), name, MarkerKind::Note));
    }
    let mut h = harness(commands);
    settle(&mut h);
    click(&mut h, "3 markers on the ruler");
    settle(&mut h);
    for name in ["a", "b", "c"] {
        assert!(h.query_by_label(&format!("Note {name}, ada (person) on the ruler")).is_some(), "{name} on its own");
    }
    let far = "Flag far, claude-code#1 (agent)";
    assert!(h.query_by_label(far).is_none(), "out of the window now");
    click(&mut h, &format!("{far} in the overview"));
    settle(&mut h);
    assert!(h.query_by_label(far).is_some(), "the window went there");
}
