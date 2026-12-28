//! What a sound card adds to Set up in the Record panel, over the real command API and the fake UMC202HD: the gain,
//! the mute, what stands on the device itself, and the lines that say a gain or a mute spoils a recording.

use super::{click, db, turned_down, until, until_shown};
use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{FakeEndpoint, InputKind, UMC202HD_ID};
use futures_lite::future::block_on;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api::sw_session_api::SourceInfoOwned;
use sw_audio_in::{Card, Reach};
use sw_audio_in_ui::{Knobs, SoundParts};
use sw_record_testkit::{Bench, SOUND, source};
use sw_record_ui::{Input, InputParts as _, LevelControl};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ve_theme::ActionButton;

/// What the Record panel says of an input that records.
const RECORDS: &str = "The input records now: stop it first.";

/// The parts of the Record panel alone, drawn as the panel draws them.
struct Host {
    parts: SoundParts,
    source: SourceInfoOwned,
    /// Why nothing of the set-up changes.
    off: Option<&'static str>,
    shows: Shows,
}

/// The part drawn, one at a time: both have a button Set to 0 dB.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    SetUp,
    Details,
    Trouble,
}

impl Host {
    fn ui(&mut self, ui: &mut egui::Ui) {
        self.parts.poll(ui.ctx(), &[&self.source]);
        let input = Input { source: &self.source, info: None, off: self.off };
        if self.shows == Shows::SetUp {
            self.parts.set_up(ui, input);
            return;
        }
        if self.shows == Shows::Details {
            self.parts.details(ui, input);
            return;
        }
        for line in self.parts.trouble(input) {
            ui.label(line.text.as_str());
            let Some(help) = line.help else { continue };
            let button = ActionButton::new(help.label.as_str(), help.tip.as_str()).disabled_because(help.off);
            if ui.add(button).clicked() {
                self.parts.act(input, help.action);
            }
        }
    }

    fn control(&self) -> LevelControl {
        self.parts.level_control(&self.source)
    }
}

/// The UMC202HD as a card nothing is known of.
fn unknown(mut card: FakeEndpoint) -> FakeEndpoint {
    card.endpoint.usb = None;
    card
}

/// The sound card of `bench` drawn, its parts changed by `with`.
fn drawn(bench: &Bench, shows: Shows, with: impl FnOnce(SoundParts) -> SoundParts) -> Harness<'static, Host> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let samples = source(SOUND, sw_audio_in::read::SAMPLES);
    let source = bench.sources().into_iter().find(|listed| listed.source == samples).expect("the card is listed");
    let parts = with(SoundParts::new(bench.api.clone().promises(runtime)));
    let host = Host { parts, source, off: None, shows };
    let mut h = sw_ui_testkit::settled_with(vec2(720.0, 900.0), (manual, bench.tasks.clone()), Host::ui, host);
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    h
}

/// The card as an agent reads it.
fn card(bench: &Bench) -> Card {
    match block_on(sw_audio_in::read::card(bench.api.clone(), SOUND.to_owned())).expect("reads") {
        Reach::Up(card) => *card,
        other => panic!("the card is connected: {other:?}"),
    }
}

/// The master gain of the card in decibels.
fn master(bench: &Bench) -> f32 {
    card(bench).state.volume.expect("a gain stage").master.get()
}

/// Whether the button `label` is off.
fn is_off(h: &Harness<'_, Host>, label: &str) -> bool {
    h.get_by_role_and_label(Role::Button, label).accesskit_node().is_disabled()
}

/// Clicks the segment `label` and lets what it asked for end.
fn pick(h: &mut Harness<'_, Host>, label: &str) {
    h.get_by_role_and_label(Role::RadioButton, label).click();
    h.run_steps(6);
}

#[test]
fn a_known_card_has_a_knob_and_its_gain_goes_back_to_0_db() {
    let bench = Bench::with_card(turned_down());
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "keep 0 dB and use the knob");
    assert_eq!(h.state().control(), LevelControl::Knob, "what is known of the card brings its knob");

    click(&mut h, "Set to 0 dB");
    until(&mut h, "0 dB", |_| master(&bench) == 0.0);
    until(&mut h, "the button is off at 0 dB", |h| is_off(h, "Set to 0 dB"));
}

#[test]
fn the_slider_sets_the_gain_once_it_is_left() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "Set to 0 dB");
    h.get_by_role_and_label(Role::Slider, "Gain").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    assert_eq!(master(&bench), 0.0, "nothing is sent while the slider is held");
    // the slider's own number field is a part of it, so the second Tab leaves it
    for _ in 0..2 {
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    until(&mut h, "one step down", |_| master(&bench) == db(-1.0).get());
}

/// The store of the app, which every window reads.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<BTreeMap<String, bool>>>);

impl Knobs for Kept {
    fn of(&self, id: &str) -> Option<bool> {
        self.0.lock().expect("no test panics with it").of(id)
    }

    fn keep(&mut self, id: &str, has: Option<bool>) {
        self.0.lock().expect("no test panics with it").keep(id, has);
    }
}

#[test]
fn the_persons_answer_on_the_knob_goes_before_what_is_known_and_can_be_taken_back() {
    let bench = Bench::new();
    let kept = Kept::default();
    let store = kept.clone();
    let mut h = drawn(&bench, Shows::SetUp, move |parts| parts.with_knobs(Box::new(store)));
    until_shown(&mut h, "keep 0 dB and use the knob");

    pick(&mut h, "No knob");
    until_shown(&mut h, "this device has no knob");
    assert_eq!(h.state().control(), LevelControl::Gain, "the gain in the computer is the only one");
    assert_eq!(kept.of(UMC202HD_ID), Some(false), "the answer is kept");
    pick(&mut h, "No knob");
    until_shown(&mut h, "keep 0 dB and use the knob");
    assert_eq!(kept.of(UMC202HD_ID), None, "and forgotten again");
}

#[test]
fn an_answer_on_the_knob_shows_in_the_panels_of_the_other_windows() {
    let bench = Bench::new();
    let kept = Kept::default();
    let (one, other) = (kept.clone(), kept);
    let mut answers = drawn(&bench, Shows::SetUp, move |parts| parts.with_knobs(Box::new(one)));
    let mut shows = drawn(&bench, Shows::SetUp, move |parts| parts.with_knobs(Box::new(other)));
    until_shown(&mut answers, "keep 0 dB and use the knob");
    until_shown(&mut shows, "keep 0 dB and use the knob");

    pick(&mut answers, "No knob");
    until_shown(&mut shows, "this device has no knob");
}

#[test]
fn a_card_nobody_knows_starts_from_the_answer_that_was_kept() {
    let bench = Bench::with_card(unknown(FakeEndpoint::umc202hd()));
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "say below whether the device has a knob");
    assert_eq!(h.state().control(), LevelControl::Unknown, "nobody told");

    let kept = BTreeMap::from([(UMC202HD_ID.to_owned(), false)]);
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts.with_knobs(Box::new(kept)));
    until_shown(&mut h, "this device has no knob");
    assert_eq!(h.state().control(), LevelControl::Gain, "the kept answer holds");
}

#[test]
fn mute_and_unmute_reach_the_card() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "Set to 0 dB");
    click(&mut h, "Mute");
    until(&mut h, "muted", |_| card(&bench).state.mute == Some(true));
    until_shown(&mut h, "Unmute");
    click(&mut h, "Unmute");
    until(&mut h, "unmuted", |_| card(&bench).state.mute == Some(false));
}

#[test]
fn the_input_the_pad_phantom_power_and_the_note_are_kept_with_the_card() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "On the device itself");
    pick(&mut h, "Channel 1: Mic");
    pick(&mut h, "Channel 1: +48 V On");
    pick(&mut h, "Channel 1: Pad In");
    h.get_by_label("Channel 1: note").click();
    h.run_steps(2);
    h.get_by_label("Channel 1: note").type_text("knob at 2 o'clock");
    h.run_steps(2);
    h.key_press(Key::Enter);
    until(&mut h, "the note is kept", |_| {
        card(&bench).setup.channels.first().is_some_and(|channel| channel.note == "knob at 2 o'clock")
    });

    let kept = card(&bench).setup.channels.first().cloned().expect("the first channel");
    assert_eq!((kept.input, kept.phantom, kept.pad), (InputKind::Mic, Some(true), Some(true)));
    pick(&mut h, "Channel 1: Pad In");
    until(&mut h, "a second click takes it back", |_| {
        card(&bench).setup.channels.first().is_some_and(|channel| channel.pad.is_none())
    });
}

#[test]
fn a_gain_beside_a_knob_and_a_mute_each_have_a_line_that_helps() {
    let mut turned = turned_down();
    turned.state.mute = Some(true);
    let bench = Bench::with_card(turned);
    let mut h = drawn(&bench, Shows::Trouble, |parts| parts);
    until_shown(&mut h, "Muted in the computer. A recording would be silent.");
    until_shown(&mut h, "Turned down in the computer by 12 dB. This only costs resolution.");

    click(&mut h, "Unmute");
    // the second line moves up once the first one goes, and a click aimed before that misses its button
    until(&mut h, "the first line went", |h| h.query_all_by_label_contains("Muted in").next().is_none());
    click(&mut h, "Set to 0 dB");
    until(&mut h, "both lines went", |h| {
        h.query_all_by_label_contains("in the computer").next().is_none() && master(&bench) == 0.0
    });
    assert_eq!(card(&bench).state.mute, Some(false), "the card is heard again");
}

#[test]
fn a_gain_without_a_knob_is_no_trouble() {
    let bench = Bench::with_card(turned_down());
    let kept = BTreeMap::from([(UMC202HD_ID.to_owned(), false)]);
    let mut h = drawn(&bench, Shows::Trouble, |parts| parts.with_knobs(Box::new(kept)));
    until(&mut h, "the card is read", |h| h.state().control() == LevelControl::Gain);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Turned down").is_none(), "the gain is how its level is set");
}

#[test]
fn nothing_but_unmute_changes_while_the_input_records() {
    let bench = Bench::with_card(turned_down());
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "Set to 0 dB");
    h.state_mut().off = Some(RECORDS);
    h.run_steps(2);
    assert!(is_off(&h, "Set to 0 dB"), "a change would alter the scale midway");
    assert!(is_off(&h, "Mute"), "a mute would cut the recording");
    for label in ["No knob", "Channel 1: Mic", "Channel 2: Pad Out"] {
        let segment = h.get_by_role_and_label(Role::RadioButton, label);
        assert!(segment.accesskit_node().is_disabled(), "{label} is fixed while the input records");
    }

    h.state_mut().shows = Shows::Trouble;
    h.run_steps(2);
    assert!(is_off(&h, "Set to 0 dB"), "its line shows the same button, off");
    h.state_mut().off = None;
    h.run_steps(2);
    assert!(!is_off(&h, "Set to 0 dB"), "it is back on after the recording");
}

#[test]
fn what_is_being_changed_when_a_recording_starts_waits_or_is_dropped() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    until_shown(&mut h, "On the device itself");
    h.get_by_role_and_label(Role::Slider, "Gain").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    h.state_mut().off = Some(RECORDS);
    h.run_steps(6);
    assert_eq!(master(&bench), 0.0, "a gain that was not let go is not sent into the recording");
    h.state_mut().off = None;
    h.run_steps(6);
    assert_eq!(master(&bench), 0.0, "nor after it");

    h.get_by_label("Channel 1: note").click();
    h.run_steps(2);
    h.get_by_label("Channel 1: note").type_text("knob at 3");
    h.run_steps(2);
    h.state_mut().off = Some(RECORDS);
    h.run_steps(6);
    let note = |bench: &Bench| card(bench).setup.channels.first().map(|channel| channel.note.clone()).unwrap_or_default();
    assert_eq!(note(&bench), "", "the set-up stays as it is while the card records");
    h.state_mut().off = None;
    until(&mut h, "the note counts after the recording", |_| note(&bench) == "knob at 3");
}

#[test]
fn how_the_card_packs_its_samples_stands_in_the_details_alone() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::Details, |parts| parts);
    until_shown(&mut h, "channel mask");
    h.state_mut().shows = Shows::SetUp;
    until_shown(&mut h, "On the device itself");
    assert!(h.query_by_label_contains("channel mask").is_none(), "the set-up holds what the person sets");
}

#[test]
fn a_device_without_a_knob_keeps_no_gain_of_one() {
    let bench = Bench::new();
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    let gain = |bench: &Bench| card(bench).setup.channels.first().and_then(|channel| channel.gain);
    until_shown(&mut h, "On the device itself");
    h.get_by_label("Channel 1: knob known in dB").click();
    until(&mut h, "the knob's gain is kept", |_| gain(&bench).is_some());
    h.run_steps(6);
    pick(&mut h, "No knob");
    until(&mut h, "a recording says no knob gain", |_| gain(&bench).is_none());
}

/// The second click comes before the card is read again after the first.
#[test]
fn a_change_taken_back_at_once_is_sent_too() {
    let bench = Bench::with_card(turned_down());
    let mut h = drawn(&bench, Shows::SetUp, |parts| parts);
    let gain = |bench: &Bench| card(bench).setup.channels.first().and_then(|channel| channel.gain);
    until_shown(&mut h, "On the device itself");
    for _ in 0..2 {
        h.get_by_label("Channel 1: knob known in dB").click();
        h.step();
    }
    // requests go one after another: once the last is done, those before it are
    h.get_by_role_and_label(Role::Button, "Set to 0 dB").click();
    until(&mut h, "0 dB", |_| master(&bench) == 0.0);
    assert_eq!(gain(&bench), None, "the box was ticked and cleared");
}

#[test]
fn a_channel_that_stands_apart_goes_to_0_db_too() {
    let mut apart = FakeEndpoint::umc202hd();
    apart.state.volume.as_mut().expect("a gain stage").channels = vec![db(0.0), db(-6.0)];
    let bench = Bench::with_card(apart);
    let mut h = drawn(&bench, Shows::Trouble, |parts| parts);
    until_shown(&mut h, "Turned down in the computer by 6 dB. This only costs resolution.");
    click(&mut h, "Set to 0 dB");
    until(&mut h, "both channels at 0 dB", |_| {
        card(&bench).state.volume.expect("a gain stage").channels == [db(0.0); 2]
    });
}
