//! A person places a marker from a menu or by the key, and renames, re-kinds and removes it from its own menu (TL-377).
//! Each shows at once with the person as its author, and one undo takes each change back.

use crate::comments::drag;
use crate::marks::{on_files, sound};
use crate::session::TestSession;
use crate::span::right_click;
use crate::spectrogram::{choose, choose_far};
use crate::{PERSON, State, cycled, harness, settle};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::Path;
use sw_actors::actor_id;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api_types::{MarkerKind, TrackId};
use sw_commands::{MarkerShown, markers};
use sw_settings::TimelineSettings;
use sw_timeline_ui::{MARKER_LEAVE, MARKER_NAME, MARKER_REMOVE, MARKER_RENAME, MARKER_SET, give_marker_key};
use wire_weaver::CallContext;

/// The entry that places a marker, with its key.
const ENTRY: &str = "Marker (M)";
/// Each kind with its word, in the order the editor shows them.
const KINDS: [(MarkerKind, &str); 4] = [
    (MarkerKind::Note, "Note"),
    (MarkerKind::Flag, "Flag"),
    (MarkerKind::Bookmark, "Bookmark"),
    (MarkerKind::Issue, "Issue"),
];

/// A window with a sound's lane, the cursor set at its middle: the session, the lane's track and that point.
fn window(dir: &Path) -> (Harness<'static, State>, TestSession, TrackId, Pos2) {
    let commands = on_files(dir);
    let track = sound(&commands, dir);
    let mut h = harness(commands.clone());
    settle(&mut h);
    let at = h.state().panel.lane_rect(track).expect("the sound's lane").center();
    drag(&mut h, at, at);
    h.run_steps(2);
    assert!(h.state().panel.cursor().is_some(), "a click sets the cursor");
    (h, commands, track, at)
}

/// Opens the editor with the entry of an open menu, and lets it take its place: its first frame measures it.
fn choose_entry(h: &mut Harness<'_, State>) {
    choose_far(h, ENTRY);
    h.run_steps(2);
}

/// Opens the menu of the person's marker `label` on its chip.
fn open_menu(h: &mut Harness<'_, State>, label: &str) {
    // the lane unfolds with its first marker
    settle(h);
    let chip = h.get_by_label(&format!("{label}, {PERSON} (person)")).rect().center();
    right_click(h, chip);
}

fn key(h: &mut Harness<'_, State>, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

fn is_open(h: &Harness<'_, State>) -> bool {
    h.query_by_label(MARKER_NAME).is_some()
}

/// Types `name` in the open editor and sets it with Enter.
fn set(h: &mut Harness<'_, State>, name: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, MARKER_NAME);
    assert!(field.is_focused(), "the name has the keys");
    h.event(Event::Text(name.to_owned()));
    h.step();
    key(h, Modifiers::NONE, Key::Enter);
    h.run_steps(4);
    assert!(!is_open(h), "set");
}

/// The project's markers as every timeline draws them.
fn shown(commands: &TestSession) -> Vec<MarkerShown> {
    markers(&commands.captures())
}

/// The kinds and names of the project's markers.
fn said(commands: &TestSession) -> Vec<(MarkerKind, String)> {
    shown(commands).into_iter().map(|marker| (marker.kind, marker.name)).collect()
}

fn undo(h: &mut Harness<'_, State>, commands: &TestSession) {
    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().history().undo(&CallContext::local())).expect("one step");
    h.run_steps(3);
}

#[test]
fn a_marker_of_each_kind_is_placed_from_the_menu_and_shows_with_its_author() {
    for (kind, word) in KINDS {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let (mut h, commands, _, at) = window(dir.path());
        let cursor = h.state().panel.cursor().expect("set");
        right_click(&mut h, at + egui::vec2(60.0, 0.0));
        choose_entry(&mut h);
        choose(&mut h, word);
        set(&mut h, "bells");
        let [marker] = shown(&commands).try_into().expect("one marker");
        assert_eq!((marker.kind, marker.name.as_str()), (kind, "bells"));
        assert_eq!(marker.spots[0].range.start.raw(), cursor.0, "at the cursor, not at the menu");
        assert!(h.query_by_label(&format!("{word} bells, {PERSON} (person)")).is_some(), "{word} on the lane");
        undo(&mut h, &commands);
        assert!(shown(&commands).is_empty(), "one undo takes it back");
        assert!(h.query_by_label_contains("bells").is_none());
    }
}

#[test]
fn a_marker_of_each_kind_is_placed_by_the_key() {
    for (steps, (kind, word)) in KINDS.into_iter().enumerate() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let (mut h, commands, ..) = window(dir.path());
        key(&mut h, Modifiers::NONE, Key::M);
        for _ in 0..steps {
            key(&mut h, Modifiers::NONE, Key::ArrowDown);
        }
        set(&mut h, "bells");
        assert_eq!(said(&commands), [(kind, "bells".to_owned())]);
        assert!(h.query_by_label(&format!("{word} bells, {PERSON} (person)")).is_some(), "{word} on the lane");
    }
}

#[test]
fn the_key_marks_the_selected_stretch_and_so_does_the_selections_menu() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, track, at) = window(dir.path());
    // a drag from the cursor's own line would move the cursor
    drag(&mut h, at + egui::vec2(20.0, 0.0), at + egui::vec2(120.0, 0.0));
    h.run_steps(2);
    key(&mut h, Modifiers::NONE, Key::M);
    set(&mut h, "by key");
    right_click(&mut h, at + egui::vec2(70.0, 0.0));
    choose_entry(&mut h);
    set(&mut h, "by menu");
    let marked = shown(&commands);
    assert_eq!(marked.len(), 2);
    for marker in marked {
        let [spot] = marker.spots.as_slice() else {
            panic!("one place: {marker:?}")
        };
        assert!(spot.range.start < spot.range.end, "{} is on a stretch", marker.name);
        assert_eq!(spot.track, Some(track), "{} is on the lane", marker.name);
    }
}

#[test]
fn the_key_marks_the_item_under_the_pointer() {
    let commands = cycled();
    let lane = commands.who_lane(actor_id(PERSON)).expect("the person's act opened their lane");
    let mut h = harness(commands.clone());
    settle(&mut h);
    let rect = h.state().panel.lane_rect(lane).expect("on screen");
    // the act lies from 2 to 3.5 s; the ruler's times and the lane's run alike
    let (from, to) = sw_timeline_ui::shown_span(&h.ctx).expect("drawn");
    let along = (2_750_000_000 - from.raw()) as f32 / (to.raw() - from.raw()) as f32;
    let at = pos2(rect.left() + rect.width() * along, rect.center().y);
    h.hover_at(at);
    settle(&mut h);
    h.run_steps(4);
    key(&mut h, Modifiers::NONE, Key::M);
    assert!(h.query_by_label_contains("Note on an item of").is_some(), "the editor says what it is on");
    set(&mut h, "the cycle");
    let [marker] = shown(&commands).try_into().expect("one marker");
    assert_eq!(marker.spots[0].track, Some(lane));
}

#[test]
fn esc_and_the_button_leave_without_a_marker_and_a_blank_name_is_not_set() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, ..) = window(dir.path());
    key(&mut h, Modifiers::NONE, Key::M);
    h.event(Event::Text("bells".to_owned()));
    h.step();
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!is_open(&h));
    key(&mut h, Modifiers::NONE, Key::M);
    assert!(h.get_by_label(MARKER_SET).accesskit_node().is_disabled(), "it has no name yet");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(is_open(&h), "a blank name sets nothing");
    choose(&mut h, MARKER_LEAVE);
    assert!(!is_open(&h));
    assert!(shown(&commands).is_empty());
}

#[test]
fn a_marker_is_renamed_made_another_kind_and_removed_from_its_own_menu() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, ..) = window(dir.path());
    key(&mut h, Modifiers::NONE, Key::M);
    set(&mut h, "bells");
    open_menu(&mut h, "Note bells");
    choose(&mut h, "Issue");
    h.run_steps(4);
    assert_eq!(said(&commands), [(MarkerKind::Issue, "bells".to_owned())]);

    open_menu(&mut h, "Issue bells");
    choose(&mut h, MARKER_RENAME);
    key(&mut h, Modifiers::COMMAND, Key::A);
    set(&mut h, "clip");
    assert_eq!(said(&commands), [(MarkerKind::Issue, "clip".to_owned())]);

    open_menu(&mut h, "Issue clip");
    choose(&mut h, MARKER_REMOVE);
    h.run_steps(4);
    assert!(shown(&commands).is_empty());
    for left in [
        (MarkerKind::Issue, "clip"),
        (MarkerKind::Issue, "bells"),
        (MarkerKind::Note, "bells"),
    ] {
        undo(&mut h, &commands);
        assert_eq!(said(&commands), [(left.0, left.1.to_owned())], "each change is one step");
    }
}

#[test]
fn the_menu_shows_the_key_the_settings_name_and_that_key_places_a_marker() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _, _, at) = window(dir.path());
    let marker_key = "Shift+B".to_owned().try_into().expect("a free key");
    give_marker_key(&h.ctx, TimelineSettings { marker_key, ..TimelineSettings::default() });
    key(&mut h, Modifiers::NONE, Key::M);
    key(&mut h, Modifiers::NONE, Key::B);
    assert!(!is_open(&h), "neither the old key nor the letter alone");
    right_click(&mut h, at);
    assert!(h.query_by_label("Marker (Shift+B)").is_some());
    key(&mut h, Modifiers::NONE, Key::Escape);
    key(&mut h, Modifiers::SHIFT, Key::B);
    assert!(is_open(&h));
}
