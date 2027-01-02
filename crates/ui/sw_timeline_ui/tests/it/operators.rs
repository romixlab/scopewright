//! Operators in a series lane's menu that compute (TL-283): a track of the lane and another picked by its name, and one of
//! the lane alone whose two numbers a dialog asks for first.

use crate::session::TestSession;
use crate::settle;
use crate::sound::{opened_at, opened_channels, person_at_held};
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::split::split;
use crate::{State, harness_of};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sw_api::sw_analyses_api::Operator;
use sw_api_types::TrackRef;
use sw_timeline_ui::TimelinePanel;
use ww_si::Nanos;

/// Samples a second of the clips.
const RATE: u32 = 8_000;

/// Picks the entry `label` of an open menu where a lane is called so too.
fn choose_entry(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run_steps(30);
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(2);
}

/// A window over a sound in `dir` split into its two channels, and the tracks of those.
fn split_sound(dir: &std::path::Path) -> (Harness<'static, State>, TestSession, [TrackRef; 2]) {
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let frames: Vec<i64> = sw_sound_testkit::saw(16).take(8_000).flat_map(|v| [v / 2, -v / 2]).collect();
    let track = opened_channels(&commands, dir, (RATE, 2), &frames, Nanos::new(0));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, track);
    choose(&mut h, "Split channels");
    h.step();
    let channels = split(&commands, 2);
    settle(&mut h);
    let of = |channel: u32| {
        let takes = |operator: Operator| matches!(operator, Operator::Channel(takes) if takes.get() == channel);
        channels.iter().find(|part| takes(part.settings.operator)).expect("a channel").output
    };
    (h, commands, [of(0), of(1)])
}

#[test]
fn only_the_lane_whose_menu_is_open_lists_the_other_tracks() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _commands, [left, right]) = split_sound(dir.path());
    let listed = |h: &Harness<'_, State>| h.state().panel.partners_listed().get();
    h.run_steps(2);
    let before = listed(&h);
    h.run_steps(10);
    assert_eq!(listed(&h), before, "no menu is open");
    assert!(h.state().panel.head_rect(right.track).is_some(), "more lanes are on screen");

    open_menu(&mut h, left.track);
    for menu in ["XY with", "Sum with", "Difference to", "Product with", "Ratio to"] {
        assert!(h.query_by_label(menu).is_some(), "{menu} is there");
    }
    let open = listed(&h);
    assert!(open > before, "its menu lists them");
    h.step();
    assert_eq!(listed(&h), open + 1, "one lane of those on screen does");

    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Product with").is_none(), "the menu is closed");
    let closed = listed(&h);
    h.run_steps(10);
    assert_eq!(listed(&h), closed, "and nothing lists them any more");
}

#[test]
fn a_lane_is_multiplied_with_another_picked_by_name_and_one_that_does_not_fit_is_off() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [left, right]) = split_sound(dir.path());

    open_menu(&mut h, left.track);
    choose_far(&mut h, "Product with");
    choose_entry(&mut h, &format!("{} · channel 2", sw_sound::LABEL));
    h.step();
    let made = split(&commands, 3);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    let product = made.iter().find(|part| part.settings.operator == Operator::Product(right.track)).expect("made");
    assert_eq!((product.input, product.second), (left, Some(right)));
    assert!(h.state().panel.lane_rect(product.output.track).is_some(), "it is drawn");

    // a lane's menu opens with the list that was open in it last
    open_menu(&mut h, left.track);
    let label = format!("{} · channel 2", sw_sound::LABEL);
    let entry = h.get_by_role_and_label(Role::Button, &label);
    assert!(entry.accesskit_node().is_disabled(), "the lane has that track already");
}

#[test]
fn scale_and_offset_asks_for_its_numbers_and_makes_nothing_before() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(8_000).collect();
    let (commands, track) = opened_at(dir.path(), RATE, &samples);
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, track);
    choose_far(&mut h, "Scale and offset...");
    let make = h.get_by_label("Make the track");
    assert!(make.accesskit_node().is_disabled(), "factor 1 and offset 0 change nothing");

    let factor = h.get_by_role_and_label(Role::SpinButton, "Factor");
    factor.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("2.5".to_owned()));
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(split(&commands, 0).is_empty(), "nothing is made yet");
    choose(&mut h, "Make the track");
    h.step();
    let made = split(&commands, 1);
    settle(&mut h);
    assert_eq!(made[0].settings.operator, Operator::Scale { factor: 2.5, offset: 0.0 });
    assert!(h.query_by_label("Make the track").is_none(), "the dialog is closed");
    assert!(h.state().panel.lane_rect(made[0].output.track).is_some(), "it is drawn");
}
