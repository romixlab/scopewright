//! Analyse span (TL-255): a right-click on a selection over a sound offers Analyse span ▸ Spectrogram. The spectrogram
//! is computed over the selected span alone, its lane's head names the span, and hovering its i dims the sound outside
//! the span; with the selection cleared, the dimmed stretch is the relation's alone.

use crate::comments::drag;
use crate::sound::{SECONDS, opened_with, press_with};
use crate::spectrogram::{choose, computed, crackling};
use crate::{State, harness_of, settle};
use egui::{PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_timeline::widget::selection_menu_labels;
use sw_timeline_ui::TimelinePanel;

/// A right click at `at`: the menu of what lies there opens.
pub(crate) fn right_click(h: &mut Harness<'_, State>, at: Pos2) {
    h.hover_at(at);
    press_with(h, at, true, PointerButton::Secondary);
    press_with(h, at, false, PointerButton::Secondary);
    h.run_steps(2);
}

#[test]
fn analyse_span_computes_a_spectrogram_of_the_selection_alone_whose_relation_dims_the_sound() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    let lane = h.state().panel.lane_rect(sound).expect("the sound's lane");
    let x = |f: f32| lane.left() + lane.width() * f;
    drag(&mut h, pos2(x(0.3), lane.center().y), pos2(x(0.5), lane.center().y));
    right_click(&mut h, pos2(x(0.4), lane.center().y));
    choose(&mut h, "Analyse span");
    choose(&mut h, "Spectrogram");
    let found = computed(&mut h, &commands);
    assert_eq!(h.state().panel.error(), None);
    let span = found.span.expect("over the selected span");
    let clip_end = i64::from(SECONDS) * 1_000_000_000;
    assert!(0 < span.start.raw() && span.end.raw() < clip_end, "inside the clip: {span:?}");

    let known = sw_jobs::Known { spectrograms: vec![found], ..Default::default() };
    let [head] = sw_jobs::heads::of(&known, None).try_into().expect("one head");
    assert_eq!(head.track, found.output.track, "on the spectrogram's lane");
    assert!(h.query_by_label(&head.text).is_some(), "the head names the span: {}", head.text);

    right_click(&mut h, pos2(x(0.4), lane.center().y));
    // the menu is longer than this low window and does not scroll
    h.get_by_label(selection_menu_labels::CLEAR).click_accesskit();
    h.run_steps(2);
    let button = h.state().panel.info_button(found.output.track).expect("the spectrogram's i button");
    h.hover_at(button.center());
    h.run_steps(2);
    let links = h.state().panel.lineage_links();
    let [link] = links else {
        panic!("one line, to the sound: {links:?}")
    };
    assert_eq!((link.other, link.span), (sound, true), "a span relation, drawn in its own colour");
    assert!(!link.dimmed.is_empty(), "the sound dimmed outside the span");
    h.snapshot_options("span_spectrogram_hover", &sw_ui_testkit::snapshot_options());
}
