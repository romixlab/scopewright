//! The entries of modules in the menu of a lane and of a selection (DATA-25): they start what the app's own entries start.

use crate::comments::drag;
use crate::sound::opened_with;
use crate::span::right_click;
use crate::spectrogram::{choose, choose_far, crackling, open_menu};
use crate::{State, harness_of, settle};
use egui::pos2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_api_types::TrackId;
use sw_module_menus::made::{self, DECODER, EntryOwned, PlaceOwned, TITLE, a_decoder, a_step, entry, with_decoder};
use sw_timeline_ui::TimelinePanel;

/// The submenu of the module in the menu of a lane, as the menu names it while it is folded.
fn submenu() -> String {
    format!("{TITLE} ⏵")
}

/// A timeline with a sound, the session's modules being Bench with `entries`; the sound's track and the starts of the decoder.
fn shown(dir: &std::path::Path, entries: Vec<EntryOwned>) -> (Harness<'static, State>, TrackId, Arc<AtomicUsize>) {
    let (commands, sound) = opened_with(dir, &crackling());
    let starts = Arc::new(AtomicUsize::new(0));
    commands.use_modules(with_decoder(entries, starts.clone()));
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    (h, sound, starts)
}

fn lane() -> PlaceOwned {
    PlaceOwned::Lane { fits: vec![] }
}

fn selection() -> PlaceOwned {
    PlaceOwned::Selection { fits: vec![] }
}

/// What came of `choices` in the menu of the sound's lane: the starts of the decoder and what the panel says of them.
fn after(choices: [&str; 2]) -> (usize, Option<String>) {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, sound, starts) = shown(dir.path(), vec![entry("decode", vec![lane()], a_decoder())]);
    open_menu(&mut h, sound);
    for label in choices {
        choose_far(&mut h, label);
    }
    settle(&mut h);
    (starts.load(Ordering::SeqCst), h.state().panel.error().map(str::to_owned))
}

#[test]
fn an_entry_of_a_lane_starts_the_decoder_as_the_apps_own_entry_does() {
    let by_module = after([&submenu(), "Do decode"]);
    assert_eq!(by_module, after(["Analyse", DECODER.1]));
    assert_eq!(by_module.0, 1, "started once");
}

#[test]
fn an_entry_over_a_span_starts_the_decoder_on_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, sound, starts) = shown(dir.path(), vec![entry("decode", vec![selection()], a_decoder())]);
    let lane = h.state().panel.lane_rect(sound).expect("the sound's lane");
    let at = |share: f32| pos2(lane.left() + lane.width() * share, lane.center().y);
    drag(&mut h, at(0.3), at(0.5));
    right_click(&mut h, at(0.4));
    choose(&mut h, TITLE);
    choose(&mut h, "Do decode");
    settle(&mut h);
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[test]
fn an_entry_that_does_not_fit_the_lane_is_not_there_and_one_that_is_off_starts_nothing() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let entries = vec![
        entry("smooth", vec![lane()], a_step()),
        entry("spans", vec![selection()], a_decoder()),
    ];
    let (mut h, sound, starts) = shown(dir.path(), entries);
    open_menu(&mut h, sound);
    choose_far(&mut h, &submenu());
    assert!(h.query_by_label("Do spans").is_none(), "it names the selection alone");
    assert!(h.get_by_label("Do smooth").accesskit_node().is_disabled(), "a step takes a table");
    assert_eq!(starts.load(Ordering::SeqCst), 0);
}

#[test]
fn a_module_turned_off_while_the_menu_is_open_leaves_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    commands.use_modules(with_decoder(vec![entry("decode", vec![lane()], a_decoder())], Arc::default()));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    assert!(h.query_by_label(&submenu()).is_some());
    commands.use_modules(made::without());
    h.run_steps(2);
    assert!(h.query_by_label(&submenu()).is_none() && h.query_by_label("Analyse").is_some());
}
