//! The keep rule of a track from its lane's menu (REC-27): its four settings, the sign on the lane's head, and a stretch that went.

use crate::lane_filters::until;
use crate::record::Bench;
use crate::session::TestSession;
use crate::sound::opened_with;
use crate::spectrogram::{choose_far, crackling, open_menu};
use crate::{State, harness_of, harness_stepped, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{KeepAroundOwned, KeepDisk, KeepFull, KeepHung, KeepItemsOwned, KeepRuleOwned, KeepRules as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{RunId, SessionTime, TimeRange, TrackId};
use sw_capture_api::Capture as _;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

const CONSOLE: &str = "console[0].received";
const ENTRY: &str = "Keep rule...";
const SET: &str = "Set the rule";
const OFF: &str = "Take the rule off";
/// A window with room for the dialog.
const TALL: [f32; 2] = [1_300.0, 1_000.0];

/// The rules of the session.
fn rules(commands: &TestSession) -> Vec<(TrackId, KeepRuleOwned)> {
    let served = commands.clone().served();
    let listed = block_on(served.session().keep_rules().list(&CallContext::local())).expect("listed");
    listed.into_inner().into_iter().map(|info| (info.track, info.rule)).collect()
}

fn set(commands: &TestSession, track: TrackId, rule: KeepRuleOwned) {
    let served = commands.clone().served();
    block_on(served.session().keep_rules().set(&CallContext::local(), track, rule)).expect("set");
}

/// A console recorded at 1 s, its recording ended, and the window over it.
fn with_console() -> (Bench, TrackId, Harness<'static, State>) {
    let bench = Bench::new();
    let run = bench.record(&[CONSOLE]);
    bench.send(run, 1_000_000_000, |pw0| pw0.consoles()[0].receive("boot"));
    stop(&bench);
    let track = bench.tracks(run).0[0];
    let mut h = harness_stepped(bench.commands.clone(), TimelinePanel::default(), (TALL, 1.0 / 60.0));
    settle(&mut h);
    (bench, track, h)
}

fn stop(bench: &Bench) {
    bench
        .run(bench.commands.clone().served().capture().stop(&CallContext::local(), None))
        .expect("stopped");
}

fn open_dialog(h: &mut Harness<'_, State>, track: TrackId) {
    open_menu(h, track);
    choose_far(h, ENTRY);
    until(h, "the dialog", |h| h.query_by_label(SET).is_some());
    // the window takes its size in the frame after its first
    h.run_steps(2);
}

fn is_off(h: &Harness<'_, State>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn a_rule_is_set_changed_and_taken_off_in_the_dialog() {
    let (bench, track, mut h) = with_console();
    assert!(h.query_by_label_contains("Keep rule: ").is_none(), "no rule, no sign");
    open_dialog(&mut h, track);
    assert!(is_off(&h, OFF), "there is none to take off");
    assert!(h.query_by_label_contains("goes for good").is_some(), "it warns before it is set");
    assert!(
        h.query_by_label_contains("nothing yields errors yet").is_some(),
        "no decoder is attached, and the row of errors is there all the same"
    );
    assert!(h.query_by_label_contains("This project lies in memory").is_some(), "what the disk holds");
    assert!(h.query_by_label_contains("Give a size too to limit it").is_some(), "how much room it takes");
    for label in ["Stop the recording", "Keep the newest", "Keep a thin overview of it", "Nothing"] {
        h.get_by_label(label).click();
        h.run_steps(2);
    }
    assert!(rules(&bench.commands).is_empty(), "nothing is set before the button");
    h.get_by_label(SET).click();
    until(&mut h, "the sign", |h| h.query_by_label("Keep rule: next time").is_some());
    let errors = KeepAroundOwned {
        items: KeepItemsOwned::Errors,
        on: None,
        before: Nanos::new(10_000_000),
        after: Nanos::new(10_000_000),
    };
    let expected = KeepRuleOwned {
        age: Some(Nanos::new(60_000_000_000)),
        bytes: None,
        wait_max: Count::new(64 << 20),
        kept_max: Count::new(256 << 20),
        around: MaxLen::new(vec![errors]).expect("one"),
        hung: KeepHung::StopRecording,
        full: KeepFull::KeepNewest,
        overview: false,
        disk: KeepDisk::Nothing,
    };
    assert_eq!(rules(&bench.commands), [(track, expected.clone())]);
    assert!(h.query_by_label(SET).is_none(), "the dialog closed");

    // the sign opens it again, with what was set
    h.get_by_label("Keep rule: next time").click();
    until(&mut h, "the dialog again", |h| h.query_by_label(SET).is_some());
    h.run_steps(2);
    h.get_by_label("Drop unread data and tell me").click();
    h.run_steps(2);
    h.get_by_label(SET).click();
    let changed = KeepRuleOwned { hung: KeepHung::DropAndTell, ..expected };
    until(&mut h, "the change", |_| rules(&bench.commands) == [(track, changed.clone())]);

    until(&mut h, "the end of the dialog", |h| h.query_by_label(SET).is_none());
    open_dialog(&mut h, track);
    h.get_by_label(OFF).click();
    until(&mut h, "the bare head", |h| h.query_by_label_contains("Keep rule: ").is_none());
    assert!(rules(&bench.commands).is_empty());
    assert_eq!(h.state().panel.error(), None);
}

#[test]
fn a_rule_that_holds_nothing_cannot_be_set() {
    let (bench, track, mut h) = with_console();
    open_dialog(&mut h, track);
    h.get_by_label("For a time").click();
    h.run_steps(2);
    assert!(is_off(&h, SET), "neither a time nor a size");
    h.get_by_label("Up to a size").click();
    h.run_steps(2);
    assert!(!is_off(&h, SET));
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.query_by_label(SET).is_none() && rules(&bench.commands).is_empty(), "Cancel changes nothing");
}

/// The dialog shows whole MiB, and leaves a size alone that the person did not change.
#[test]
fn a_size_below_a_mib_stays_as_it_was_set() {
    let (bench, track, mut h) = with_console();
    let rule = KeepRuleOwned {
        age: None,
        bytes: Some(Count::new(512 << 10)),
        wait_max: Count::new(64 << 20),
        kept_max: Count::new(0),
        around: MaxLen::new(Vec::new()).expect("none"),
        hung: KeepHung::DropAndTell,
        full: KeepFull::KeepFirst,
        overview: true,
        disk: KeepDisk::KeptWhileRecording,
    };
    set(&bench.commands, track, rule.clone());
    until(&mut h, "the sign", |h| h.query_by_label("Keep rule: next time").is_some());
    open_dialog(&mut h, track);
    h.get_by_label("Keep the newest").click();
    h.run_steps(2);
    h.get_by_label(SET).click();
    until(&mut h, "the end of the dialog", |h| h.query_by_label(SET).is_none());
    assert_eq!(rules(&bench.commands), [(track, KeepRuleOwned { full: KeepFull::KeepNewest, ..rule })]);
}

/// The lane of a sound file has the entry too: a rule holds for what is recorded on the track later.
#[test]
fn the_lane_of_a_sound_has_the_entry() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    assert!(h.query_by_label(ENTRY).is_some());
}

/// Records chunks of the console until the rule let go of some of `run`.
fn record_past(bench: &Bench, (run, track): (RunId, TrackId)) {
    /// Bytes of a chunk.
    const CHUNK: usize = 256 << 10;
    /// Chunks after which a rule of 1 MiB must have let go of some.
    const CHUNKS_MAX: i64 = 200;
    /// How often the recorder runs for a chunk.
    const TURNS_MAX: usize = 1_000;
    for n in 0..CHUNKS_MAX {
        let mut state = n.unsigned_abs().wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let letters = core::iter::repeat_with(|| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from(b'0' + (state.to_le_bytes()[0] & 0x3f))
        });
        let text: String = letters.take(CHUNK).collect();
        let before = bench.tracks(run).1;
        bench.clock.now_ns.store(2_000_000_000 + n * 50_000_000, Ordering::SeqCst);
        bench.device.consoles()[0].receive(&text);
        for _ in 0..TURNS_MAX {
            // the count of items falls where some go, so that is asked first
            if !bench.commands.captures().store().dropped_by_rules(run, track).is_empty() {
                return;
            }
            if bench.tracks(run).1 > before {
                break;
            }
            bench.run(tokio::task::yield_now());
        }
    }
    panic!("the rule let go of nothing");
}

/// Shows the session times `from` up to `to` alone, and hovers the middle of the lane of `track` until a card shows.
fn hover_over(bench: &Bench, h: &mut Harness<'_, State>, track: TrackId, (from, to): (i64, i64)) {
    let at = |time: i64| SessionTime::new(Nanos::new(time));
    let range = TimeRange::new(at(from), at(to)).expect("in order");
    let served = bench.commands.clone().served();
    bench.run(served.view().show(&CallContext::local(), range, None)).expect("shown");
    settle(h);
    let lane = h.state().panel.lane_rect(track).expect("the lane is on screen");
    h.hover_at(lane.center());
    h.run_steps(60);
}

/// The head says that the rule is at work once something went, and the card of the hole that it went by the rule.
#[test]
fn the_head_says_that_a_rule_let_something_go() {
    let (bench, track, mut h) = with_console();
    let rule = KeepRuleOwned {
        age: None,
        bytes: Some(Count::new(1 << 20)),
        wait_max: Count::new(64 << 20),
        kept_max: Count::new(0),
        around: MaxLen::new(Vec::new()).expect("none"),
        hung: KeepHung::DropAndTell,
        full: KeepFull::KeepFirst,
        overview: true,
        disk: KeepDisk::KeptWhileRecording,
    };
    set(&bench.commands, track, rule);
    let run = bench.record(&[CONSOLE]);
    record_past(&bench, (run, track));
    until(&mut h, "the sign of a rule at work", |h| {
        h.query_all_by_label_contains("Keep rule: last").next().is_some()
    });
    settle(&mut h);
    let signs = h.query_all_by_label_contains("Keep rule: ").count();
    assert_eq!(signs, 2, "one sign on the head of each lane of the track, the text's and the numbers', not two");
    let captures = bench.commands.captures();
    let gone = captures.store().dropped_by_rules(run, track);
    let longest = gone.iter().map(|hole| hole.span).max_by_key(|span| span.end().0 - span.start().0);
    let longest = longest.expect("the store names what went");
    let shift = captures.place_of(run).expect("readable").expect("a recording has a place").at.zero().0;
    hover_over(&bench, &mut h, track, (longest.start().0 + shift, longest.end().0 + shift));
    assert!(h.query_all_by_label("Past the window").next().is_some(), "the card of the hole");
    for said in ["Not among the newest", "No kept stretch held it."] {
        assert!(h.query_all_by_label_contains(said).next().is_some(), "{said}");
    }
    assert_eq!(h.state().panel.error(), None);
}
