//! Keeping by hand under a keep rule (REC-27): Shift+K and the two entries of the palette, as changes of the person that Ctrl+Z
//! takes back.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ww_si::{Count, Nanos};
use sw_api::sw_api_types::{RoleOwned, SelectionOwned, SessionTime, SourceRefOwned, TimeRange, TrackId};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::{
    KeepDisk, KeepFull, KeepHung, KeepRuleOwned, KeepRules as _, KeepWorks, KeptByOwned, KeptStretchInfoOwned, Session as _,
};
use sw_api::sw_view_api::View as _;
use sw_fake_device::FakePortwright;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use crate::keep::until;
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

pub(crate) type App = Harness<'static, Settled>;

/// The head of the lane of the console, to a screen reader.
const HEAD: &str = "info on console[0].received";

fn record(session: &TestSession) {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("console[0].received".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(session.served().capture().record(&CallContext::local(), spec)).expect("the console records");
}

pub(crate) fn stop(session: &TestSession) {
    block_on(session.served().capture().stop(&CallContext::local(), None)).expect("it records");
}

fn kept(session: &TestSession, track: TrackId) -> Vec<KeptStretchInfoOwned> {
    let served = session.served();
    block_on(served.session().keep_rules().kept(&CallContext::local(), track, None))
        .expect("listed")
        .into_inner()
}

/// The app over a console that has a rule of a minute, the device and its track.
pub(crate) fn ruled(session: &TestSession) -> (App, Arc<FakePortwright>, TrackId) {
    let device = Arc::new(FakePortwright::new());
    session.commands().mount("pw0", device.clone()).expect("pw0 is a role");
    record(session);
    device.consoles()[0].receive("boot");
    let mut h = app_on(session.clone());
    until(&mut h, "the lane of the console", |h| h.query_by_label(HEAD).is_some());
    stop(session);
    let track = {
        let snapshot = session.commands().captures().store().snapshot().expect("the store is readable");
        let mut tracks = snapshot.runs.values().flat_map(|run| run.tracks.keys());
        *tracks.next().expect("the console's")
    };
    let rule = KeepRuleOwned {
        age: Some(Nanos::new(60_000_000_000)),
        bytes: None,
        wait_max: Count::new(64 << 20),
        kept_max: Count::new(64 << 20),
        around: MaxLen::new(Vec::new()).expect("none"),
        hung: KeepHung::DropAndTell,
        full: KeepFull::KeepFirst,
        overview: true,
        disk: KeepDisk::KeptWhileRecording,
    };
    block_on(session.served().session().keep_rules().set(&CallContext::local(), track, rule)).expect("set");
    (h, device, track)
}

/// Records under the rule until the app knows that it is at work and something came.
pub(crate) fn record_ruled(h: &mut App, session: &TestSession, device: &FakePortwright) {
    record(session);
    device.consoles()[0].receive("it broke");
    until(h, "the rule at work on something", |_| {
        let rules = session.commands().keep_rules();
        let mut held = rules.iter().filter(|rule| rule.works == KeepWorks::Now).filter_map(|rule| rule.held.as_ref());
        held.any(|held| held.newest.get() > 0)
    });
    // the next look at the rules
    until(h, "the sign of the rule in force", |h| signs(h) > 0);
    assert_eq!(signs(h), 2, "one sign on the head of each lane of the track, the text's and the numbers', not two");
}

/// The heads that say how the rule keeps.
fn signs(h: &App) -> usize {
    h.query_all_by_label_contains("Keep rule: last").count()
}

/// Picks `entry` in the command palette.
fn pick(h: &mut App, entry: &str) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    h.event(egui::Event::Text(entry.to_owned()));
    until(h, "the entry is listed", |h| h.query_all_by_label_contains(entry).next().is_some());
    h.key_press(Key::Enter);
    h.run_steps(6);
}

#[test]
fn shift_k_keeps_what_just_happened_once_and_ctrl_z_takes_it_back() {
    let session = TestSession::new("roman", [1; 16]);
    let (mut h, device, track) = ruled(&session);
    h.key_press_modifiers(Modifiers::SHIFT, Key::K);
    h.run_steps(8);
    assert!(kept(&session, track).is_empty(), "no recording is under the rule yet");
    record_ruled(&mut h, &session, &device);

    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run_steps(4);
    h.key_press_modifiers(Modifiers::SHIFT, Key::K);
    h.run_steps(8);
    assert!(kept(&session, track).is_empty(), "the palette has the keyboard: a K is typed there");
    h.key_press(Key::Escape);
    h.run_steps(4);

    h.key_press_modifiers(Modifiers::SHIFT, Key::K);
    until(&mut h, "the stretch", |_| !kept(&session, track).is_empty());
    h.run_steps(8);
    let all = kept(&session, track);
    let [stretch] = all.as_slice() else {
        panic!("the app and the timeline both took the key: {all:?}")
    };
    assert_eq!(stretch.by, KeptByOwned::Hand);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    until(&mut h, "the undo", |_| kept(&session, track).is_empty());
    stop(&session);
}

#[test]
fn the_palette_keeps_the_selection() {
    let session = TestSession::new("roman", [1; 16]);
    let (mut h, device, track) = ruled(&session);
    record_ruled(&mut h, &session, &device);
    let now = session.commands().now().raw();
    let at = |time: i64| SessionTime::new(Nanos::new(time));
    let range = TimeRange::new(at(0), at(now)).expect("in order");
    let selection = SelectionOwned {
        items: MaxLen::new(Vec::new()).expect("none"),
        range: Some(range),
        tracks: MaxLen::new(Vec::new()).expect("none"),
    };
    block_on(session.served().view().select(&CallContext::local(), selection)).expect("selected");
    h.run_steps(8);
    pick(&mut h, "Keep the selection");
    until(&mut h, "the stretch", |_| !kept(&session, track).is_empty());
    let [stretch] = kept(&session, track).try_into().expect("one");
    assert!(stretch.range.end.raw() >= now, "up to where the selection ends: {stretch:?}");
    stop(&session);
}
