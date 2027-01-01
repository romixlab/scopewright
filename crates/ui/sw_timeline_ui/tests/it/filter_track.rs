//! Analyse ▸ Filter in an events lane's menu (TL-265) asks for a field of the events and its range, then makes the filter track.

use crate::bursts::with_bursts;
use crate::demo::SNAPSHOTS;
use crate::lane_filters::until;
use crate::removed::{track, when};
use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::spectrogram::{choose_far, open_menu};
use crate::{State, harness, settle};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, FilterInfoOwned};
use sw_api::sw_session_api::Session as _;
use sw_api_types::TrackId;
use sw_capture_api::{Capture as _, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

const ENTRY: &str = "Filter";
const FIELD: &str = "Range of the new track";

/// The filter tracks of the session.
fn filters(commands: &TestSession) -> Vec<FilterInfoOwned> {
    let served = commands.clone().served();
    let listed = block_on(served.session().analyses().list(&CallContext::local())).expect("listed");
    AnalysesByKind::of(listed.into_inner()).filters
}

/// Opens the menu of `lane` and waits until its fields are read and the entry is on.
fn open_entry(h: &mut Harness<'_, State>, lane: TrackId) {
    open_menu(h, lane);
    until(h, "the fields", |h| !h.get_by_label(ENTRY).accesskit_node().is_disabled());
}

#[test]
fn a_field_and_its_range_typed_in_the_menu_s_field_make_a_filter_track() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    commands.set_snapshots(&SNAPSHOTS);
    // it reads a filter with more than one field
    commands.use_scripts(Arc::new(sw_script_rhai::Rhai), sw_settings::ScriptsSettings::default());
    open_entry(&mut h, bursts.output.track);
    choose_far(&mut h, ENTRY);
    until(&mut h, "the field", |h| h.query_by_label(FIELD).is_some());
    h.step();
    assert!(h.get_by_label(FIELD).is_focused(), "what the person types goes there");

    h.get_by_label(FIELD).type_text("peak > 0.01 || peak > 2");
    until(&mut h, "why no track takes it", |h| {
        h.query_by_label_contains("one field with a lower or an upper bound").is_some()
    });
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert!(h.query_by_label(FIELD).is_some(), "the field stays for the text to be changed");
    assert!(filters(&commands).is_empty(), "nothing starts");

    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.get_by_label(FIELD).type_text("peak > 0.01");
    h.run_steps(2);
    h.key_press(Key::Enter);
    until(&mut h, "the end of the field", |h| h.query_by_label(FIELD).is_none());
    until(
        &mut h,
        "the events that pass",
        |_| matches!(filters(&commands).as_slice(), [one] if one.events.get() == 4),
    );
    let made = filters(&commands).remove(0);
    let passes = &made.settings.filter;
    assert_eq!((passes.field.as_str(), passes.above, passes.below), ("peak", Some(0.01), None));
    assert_eq!(made.input, bursts.output);
    until(&mut h, "its lane", |h| h.state().panel.lane_rect(made.output.track).is_some());
    assert!(commands.lane_filters().is_empty(), "the lane itself is not filtered");
    assert_eq!(h.state().panel.error(), None);
}

/// A track of two texts that the person made.
fn texts(commands: &TestSession) -> TrackId {
    let (served, cx) = (commands.clone().served(), CallContext::local());
    let unit = MaxLen::new(String::new()).expect("short");
    let notes = NewTrackOwned { unit, ..track("notes", TrackKind::Points, None) };
    let item = |seconds: i64| MadeItemOwned {
        at: when(seconds * 1_000_000_000),
        end: None,
        value: MadeValueOwned::Text(MaxLen::new("mark".to_owned()).expect("short")),
    };
    block_on(async {
        let new = NewTracksOwned { tape: None, tracks: MaxLen::new(vec![notes]).expect("one") };
        let made = served.capture().create_tracks(&cx, new).await.expect("made")[0];
        let items = MaxLen::new([1, 2].map(item).into()).expect("a call's worth");
        served.capture().append(&cx, made, items).await.expect("written");
        made.track
    })
}

#[test]
fn a_lane_without_a_number_shows_the_entry_disabled_with_the_reason() {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let lane = texts(&commands);
    let mut h = harness(commands);
    settle(&mut h);
    open_menu(&mut h, lane);
    h.get_by_label(ENTRY).scroll_to_me();
    h.run_steps(8);
    h.get_by_label(ENTRY).hover();
    until(&mut h, "the reason", |h| {
        h.query_by_label_contains("no field of these events reads as a number").is_some()
    });
    assert!(h.get_by_label(ENTRY).accesskit_node().is_disabled());
}
