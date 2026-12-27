//! The question of an agent that wants the person's voice: its three answers, and the card it opens.

use crate::{App, press, window};
use egui::{Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_video_ui::{VoiceQuestion, VoiceReply, Wish};
use ww_si::Millis;

struct Window {
    app: App,
    question: Option<VoiceQuestion>,
    replies: Vec<VoiceReply>,
}

fn draw(s: &mut Window, ui: &mut Ui) {
    let Some(question) = &mut s.question else { return };
    if let Some(reply) = question.show(ui.ctx(), &s.app.ears()) {
        s.replies.push(reply);
        s.question = None;
    }
}

fn asked() -> Harness<'static, Window> {
    let make = |app: App| {
        let wish = Wish {
            who: "claude".to_owned(),
            what: "XY".to_owned(),
            longest: Some(Millis::new(30_000)),
        };
        let question = VoiceQuestion::new(wish, Some("sound:b".to_owned()), &app.ears());
        Window { app, question: Some(question), replies: Vec::new() }
    };
    let mut h = window(vec2(800.0, 600.0), make, draw);
    h.run_steps(3);
    h
}

#[test]
fn it_says_who_and_for_how_long_and_opens_the_card_picked_last() {
    let mut h = asked();
    h.get_by_label("Record your voice with the video of XY?");
    h.get_by_label("claude films XY, for at most 0:30, and gets the sound");
    assert_eq!(h.state().app.voices.opened(), 1);
    press(&mut h, "Film with my voice");
    let [VoiceReply::Voice(chosen)] = h.state().replies.as_slice() else {
        panic!("one yes");
    };
    assert_eq!(chosen.card, "sound:b");
}

#[test]
fn without_the_voice_is_an_answer() {
    let mut h = asked();
    press(&mut h, "Without the voice");
    assert!(matches!(h.state().replies.as_slice(), [VoiceReply::WithoutVoice]));
}

#[test]
fn no_film_is_an_answer() {
    let mut h = asked();
    press(&mut h, "No film");
    assert!(matches!(h.state().replies.as_slice(), [VoiceReply::NoFilm]));
}
