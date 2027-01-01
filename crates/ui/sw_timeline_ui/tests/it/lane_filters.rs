//! The filter of a lane from its menu (TL-380): typed in the field under the lane's head, counted on the head, taken off there.

use crate::packets::with_capture;
use crate::session::TestSession;
use crate::sound::opened_with;
use crate::spectrogram::{choose, choose_far, crackling, open_menu};
use crate::{State, harness, settle};
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind};
use sw_api::sw_session_api::{History as _, LaneFilters as _, Session as _};
use sw_api_types::{TrackId, TrackRef};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Against a hang only: four packets are judged well under a second.
const WAIT: Duration = Duration::from_secs(60);
const FIELD: &str = "Lane filter";
const ENTRY: &str = "Filter...";
const OFF: &str = "Take the filter off";
/// The submenu, as the menu names it while it is folded.
const MATCHES: &str = "Matches ⏵";

/// The texts of the filters of the session.
fn texts(commands: &TestSession) -> Vec<String> {
    let served = commands.clone().served();
    let listed = futures_lite::future::block_on(served.session().lane_filters().list(&CallContext::local()));
    listed.expect("listed").iter().map(|filter| filter.text.as_str().to_owned()).collect()
}

fn set(commands: &TestSession, track: TrackId, text: &str) {
    let served = commands.clone().served();
    let text = MaxLen::new(text.to_owned()).expect("short");
    futures_lite::future::block_on(served.session().lane_filters().set(&CallContext::local(), track, text)).expect("set");
}

/// Steps the window until `is_there`.
#[track_caller]
pub(crate) fn until(h: &mut Harness<'_, State>, what: &str, is_there: impl Fn(&Harness<'_, State>) -> bool) {
    let since = Instant::now();
    while !is_there(h) {
        let labels = || {
            h.query_all_by_label_contains("filter")
                .filter_map(|node| node.accesskit_node().label())
                .collect::<Vec<_>>()
        };
        assert!(since.elapsed() < WAIT, "{what} never came: {:?}, {:?}", h.state().panel.error(), labels());
        h.step();
    }
}

/// Opens the field of the lane of `packets`, once what the packets offer is read.
fn open_field(h: &mut Harness<'_, State>, packets: TrackRef) {
    open_menu(h, packets.track);
    choose_far(h, ENTRY);
    until(h, "the field", |h| h.query_by_label(FIELD).is_some());
    h.step();
    assert!(h.get_by_label(FIELD).is_focused(), "what the person types goes there");
    until(h, "the names of the fields", |h| h.query_by_label_contains("Fields to filter by").is_some());
}

#[test]
fn a_filter_is_typed_under_its_lane_and_counted_on_its_head() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    open_field(&mut h, packets);
    let head = h.state().panel.head_rect(packets.track).expect("on screen");
    h.get_by_label(FIELD).type_text("udp.port == 53");
    // no Enter: the lane follows once the text rests
    until(&mut h, "the count", |h| h.query_by_label("Filter: 2").is_some());
    assert_eq!(texts(&commands), ["udp.port == 53"]);
    assert_eq!(h.state().panel.head_rect(packets.track), Some(head), "the filter takes no line of the head");
    h.key_press(Key::Enter);
    until(&mut h, "the end of the field", |h| h.query_by_label(FIELD).is_none());

    h.get_by_label("Filter: 2").click();
    until(&mut h, "the field again", |h| h.query_by_label(FIELD).is_some());
    h.key_press(Key::Escape);
    until(&mut h, "the end of the field", |h| h.query_by_label(FIELD).is_none());
    assert_eq!(texts(&commands), ["udp.port == 53"], "Esc leaves the filter as it is");

    until(&mut h, "the change", |_| commands.keeps_filter(packets.track));
    h.get_by_label(OFF).click();
    until(&mut h, "the end of the filter", |_| texts(&commands).is_empty());
    until(&mut h, "the bare head", |h| h.query_by_label(OFF).is_none());
}

/// Takes the last change of the session back.
fn undo(commands: &TestSession) {
    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().history().undo(&CallContext::local())).expect("one step");
}

#[test]
fn a_filter_typed_with_rests_is_one_step_to_undo() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    set(&commands, packets.track, "tcp");
    let version = || commands.captures().store().project().version();
    let before = version();
    open_field(&mut h, packets);
    h.get_by_label(FIELD).type_text(" or udp");
    until(&mut h, "the first rest", |h| h.query_by_label("Filter: 4").is_some());
    h.get_by_label(FIELD).type_text(" and udp.port == 53");
    until(&mut h, "the second rest", |h| h.query_by_label("Filter: 2").is_some());
    assert_eq!(version(), before, "typing changes nothing of the project");
    h.key_press(Key::Enter);
    until(&mut h, "the change", |_| version() != before);
    undo(&commands);
    until(&mut h, "the filter before", |_| texts(&commands) == ["tcp"]);
}

#[test]
fn a_field_that_loses_the_keyboard_keeps_its_filter() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    open_field(&mut h, packets);
    h.get_by_label(FIELD).type_text("udp.port == 53");
    until(&mut h, "the count", |h| h.query_by_label("Filter: 2").is_some());
    assert!(!commands.keeps_filter(packets.track), "nothing is kept while the person types");
    h.ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
    until(&mut h, "the change", |_| commands.keeps_filter(packets.track));
    assert!(h.query_by_label(FIELD).is_some(), "the field stays open");
    undo(&commands);
    until(&mut h, "the bare lane", |_| texts(&commands).is_empty());
}

#[test]
fn a_text_that_is_no_filter_says_where_and_keeps_the_last_one() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    set(&commands, packets.track, "udp");
    until(&mut h, "the count", |h| h.query_by_label("Filter: 4").is_some());
    open_field(&mut h, packets);
    h.get_by_label(FIELD).type_text(" and udp.prot == 1");
    until(&mut h, "why it is wrong", |h| h.query_by_label_contains("at byte 8").is_some());
    // longer than the rest after which a filter is taken
    h.run_steps(60);
    assert_eq!(texts(&commands), ["udp"]);
    assert!(h.query_by_label("Filter: 4").is_some(), "the lane keeps it");
    assert_eq!(h.state().panel.error(), None);
}

#[test]
fn a_lane_without_a_filter_offers_its_matches_disabled() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    open_menu(&mut h, packets.track);
    choose_far(&mut h, MATCHES);
    for label in ["Next match", "Previous match", "Keep only matches as a new track", OFF] {
        assert!(h.get_by_label(label).accesskit_node().is_disabled(), "{label}");
    }
    h.key_press(Key::Escape);
    settle(&mut h);
    set(&commands, packets.track, "udp.port == 53");
    until(&mut h, "the count", |h| h.query_by_label("Filter: 2").is_some());
    open_menu(&mut h, packets.track);
    choose_far(&mut h, MATCHES);
    h.run_steps(2);
    let is_off = |h: &Harness<'_, State>, label: &str| h.get_by_label(label).accesskit_node().is_disabled();
    assert!(!is_off(&h, "Next match") || !is_off(&h, "Previous match"), "two packets match");
    until(&mut h, "what a track of the matches takes", |h| {
        !h.get_by_label("Keep only matches as a new track").accesskit_node().is_disabled()
    });
    choose(&mut h, "Keep only matches as a new track");
    let served = commands.clone().served();
    until(&mut h, "the lane of the matches", |_| {
        let session = served.session();
        let analyses = session.analyses();
        let listed = futures_lite::future::block_on(analyses.list(&CallContext::local())).expect("listed");
        let lanes = AnalysesByKind::of(listed.into_inner()).packets;
        matches!(lanes.as_slice(), [lane] if lane.settings.filter.as_str() == "udp.port == 53" && lane.packets.get() == 2)
    });
}

#[test]
fn a_lane_of_samples_says_why_it_takes_no_filter() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness(commands);
    settle(&mut h);
    open_menu(&mut h, sound);
    let entry = h.get_by_label(ENTRY);
    assert!(entry.accesskit_node().is_disabled());
    entry.scroll_to_me();
    h.run_steps(8);
    h.get_by_label(ENTRY).hover();
    until(&mut h, "the reason", |h| {
        h.query_by_label_contains("a series of samples takes no filter yet").is_some()
    });
}
