//! Set up of an input (REC-4, REC-5): each choice is a command of the session, a recording turns off what it fixes, and
//! the name is the one the Devices page shows.

use super::{panel, until};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::future::block_on;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{InputBlock, InputFormat, InputRate, SourceTakesOwned, TakeLayoutOwned, TakeOnto, TakeSpread};
use sw_record_testkit::{AT_48K, Bench, SOUND, source};
use sw_record_ui::RecordPanel;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::exact_units::Index;

/// The button of a row that opens and closes its set-up.
const SET_UP: &str = "Set up";
/// The field of the sound card's name, there only while its set-up is open.
const CARD_NAME: &str = "Name of UMC202HD 192k";
/// The segments of the tracks.
const ON_ONE_TRACK: &str = "On one track";
const TRACK_EACH: &str = "A track each";
const NEW_TRACKS: &str = "New tracks";
/// The fold of what an engineer asks, and its first row.
const TECHNICAL: &str = "Technical details";
const KNOWN_AS: &str = "Known as";

/// The sound card's input.
fn card() -> SourceRefOwned {
    source(SOUND, "samples")
}

/// The panel on `bench` with the set-up of the sound card open and no other.
fn card_set_up(bench: &Bench) -> Harness<'static, RecordPanel> {
    let mut h = panel(bench);
    let rows = h.query_all_by_label_contains(SET_UP).count();
    for row in 0..rows {
        click_set_up(&mut h, row);
        if h.query_by_label(CARD_NAME).is_some() {
            return h;
        }
        click_set_up(&mut h, row);
    }
    panic!("none of {rows} rows opens the sound card's set-up: {:#?}", h.root());
}

fn click_set_up(h: &mut Harness<'_, RecordPanel>, row: usize) {
    h.query_all_by_label_contains(SET_UP).nth(row).expect("the row keeps its button").click_accesskit();
    h.run_steps(2);
}

/// How the card's next recording is laid out.
fn takes(bench: &Bench) -> SourceTakesOwned {
    let listed = bench.sources().into_iter().find(|listed| listed.source == card());
    listed.and_then(|listed| listed.takes).expect("the card is listed with its tracks")
}

/// What the card's next recording records at.
fn format(bench: &Bench) -> Option<InputFormat> {
    let session = bench.api.session();
    let inputs = block_on(session.inputs().list(&bench.api.cx())).expect("the inputs are listed").into_inner();
    inputs.into_iter().find(|input| input.source == card()).and_then(|input| input.format)
}

/// The name of the card in the hub's list, which the Devices page shows.
fn listed_name(bench: &Bench) -> Option<String> {
    let devices = block_on(bench.api.hub().devices(&bench.api.cx())).expect("the devices are listed").into_inner();
    let card = devices.into_iter().find(|device| device.role.as_ref().is_some_and(|role| role.0.as_str() == SOUND));
    card.expect("the card is listed").label.map(|label| label.as_str().to_owned())
}

/// Clicks the segment `label`.
fn choose(h: &mut Harness<'_, RecordPanel>, label: &str) {
    h.get_by_role_and_label(Role::RadioButton, label).click_accesskit();
    h.step();
}

/// Whether the segment `label` is off.
fn is_off(h: &Harness<'_, RecordPanel>, label: &str) -> bool {
    h.get_by_role_and_label(Role::RadioButton, label).accesskit_node().is_disabled()
}

/// Types `text` into the card's name in place of what it holds, and does not set it yet.
fn type_name(h: &mut Harness<'_, RecordPanel>, text: &str) {
    h.get_by_label(CARD_NAME).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_label(CARD_NAME).type_text(text);
    }
    h.run_steps(2);
}

/// Types `text` into the card's name in place of what it holds, and sets it.
fn rename(h: &mut Harness<'_, RecordPanel>, text: &str) {
    type_name(h, text);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

#[test]
fn a_choice_of_tracks_lays_out_the_next_recording() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = card_set_up(&bench);
    let before = takes(&bench).layout;
    assert_eq!(before.spread, TakeSpread::Together, "one track until the person asks for more");

    choose(&mut h, TRACK_EACH);
    until(&mut h, "each channel gets a track", |_| takes(&bench).layout.spread == TakeSpread::Apart);
    choose(&mut h, NEW_TRACKS);
    until(&mut h, "the next recording gets new tracks", |_| takes(&bench).layout.onto == TakeOnto::New);
    let after = takes(&bench).layout;
    assert_eq!(after.spread, TakeSpread::Apart, "the second choice keeps the first");
    assert_eq!(after.off, before.off, "the ticks of the channels stay");
}

#[test]
fn two_quick_choices_of_tracks_both_count() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = card_set_up(&bench);
    choose(&mut h, TRACK_EACH);
    choose(&mut h, NEW_TRACKS);
    until(&mut h, "both choices are set", |_| {
        let layout = takes(&bench).layout;
        layout.spread == TakeSpread::Apart && layout.onto == TakeOnto::New
    });
}

#[test]
fn one_ticked_channel_needs_no_choice_of_tracks() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let off = MaxLen::new(vec![Index::new(1)]).expect("one channel");
    let layout = TakeLayoutOwned { off, ..takes(&bench).layout };
    let session = bench.api.session();
    block_on(session.sources().lay_out(&bench.api.cx(), card(), layout)).expect("the card is laid out");

    let h = card_set_up(&bench);
    assert!(is_off(&h, TRACK_EACH), "one channel takes one track");
    assert!(is_off(&h, ON_ONE_TRACK), "both segments say why");
    assert!(!is_off(&h, NEW_TRACKS), "the next recording can still get new tracks");
}

#[test]
fn a_rate_sets_the_format_and_keeps_the_bits() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = card_set_up(&bench);
    let before = format(&bench).expect("the card has a format");

    choose(&mut h, "96");
    until(&mut h, "the card records at 96 kHz", |_| {
        format(&bench).is_some_and(|format| format.rate.get() == 96_000_000)
    });
    let after = format(&bench).expect("the card has a format");
    assert_eq!(after.bits, Some(Count::new(24)), "the card takes 24 bits at 96 kHz too");
    assert_eq!(after.block, before.block, "the block stays");
}

/// The bench with a card that was used at 192 kHz last and offers 48 and 96 kHz alone now.
fn without_the_rate_asked_for() -> Bench {
    let mut card = FakeEndpoint::umc202hd();
    card.formats.retain(|format| [48_000, 96_000].contains(&format.rate.get()));
    let last = InputFormat {
        rate: InputRate::new(192_000_000),
        bits: Some(Count::new(24)),
        block: InputBlock::Default,
    };
    Bench::with_card_used_at(card, last)
}

/// What the row says while the rate asked for is not offered.
const INSTEAD: &str = "Asked for 192 kHz · 24-bit, which the device does not offer any more. It records at 48 kHz · 24-bit instead. \
                       Set up offers the choice.";
/// The button that makes the format in use the chosen one.
const KEEP: &str = "Keep 48 kHz · 24-bit";

#[test]
fn a_rate_the_card_lost_is_said_until_the_one_in_use_is_kept() {
    let bench = without_the_rate_asked_for();
    let mut h = card_set_up(&bench);
    until(&mut h, "the row says both formats", |h| h.query_by_label(INSTEAD).is_some());

    h.get_by_label(KEEP).click_accesskit();
    until(&mut h, "the choice settles it", |h| h.query_by_label(INSTEAD).is_none());
    assert!(h.query_by_label(KEEP).is_none(), "nothing is left to choose");
    assert_eq!(format(&bench).map(|format| format.rate.get()), Some(48_000_000), "the card stays at it");
}

#[test]
fn another_rate_settles_the_one_the_card_lost() {
    let bench = without_the_rate_asked_for();
    let mut h = card_set_up(&bench);
    until(&mut h, "the row says both formats", |h| h.query_by_label(INSTEAD).is_some());

    choose(&mut h, "96");
    until(&mut h, "the choice settles it", |h| h.query_by_label(INSTEAD).is_none());
    assert_eq!(format(&bench).map(|format| format.rate.get()), Some(96_000_000), "the card takes the new choice");
}

#[test]
fn a_card_used_as_asked_says_nothing_of_its_format() {
    let h = card_set_up(&Bench::new());
    assert!(h.query_by_label_contains("does not offer any more").is_none(), "nothing is missed");
    assert!(h.query_by_label_contains("Keep ").is_none(), "nothing to settle");
}

#[test]
fn a_recording_turns_off_what_it_fixes_and_leaves_the_name() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = card_set_up(&bench);
    assert!(!is_off(&h, NEW_TRACKS), "nothing records");

    bench.record(vec![card()]);
    until(&mut h, "the tracks are off", |h| is_off(h, NEW_TRACKS));
    assert!(is_off(&h, TRACK_EACH), "the spread is fixed");
    assert!(is_off(&h, "96"), "the rate is fixed");
    assert!(is_off(&h, "24"), "the bits are fixed");
    assert!(!h.get_by_label(CARD_NAME).accesskit_node().is_disabled(), "a name is no part of the recording");

    bench.stop();
    until(&mut h, "the tracks are on again", |h| !is_off(h, NEW_TRACKS));
}

#[test]
fn a_name_reaches_the_devices_list_and_an_empty_one_removes_it() {
    let bench = Bench::new();
    let mut h = card_set_up(&bench);
    assert_eq!(listed_name(&bench), None, "nobody named the card");

    rename(&mut h, "bench mic");
    until(&mut h, "the hub keeps the name", |_| listed_name(&bench).as_deref() == Some("bench mic"));
    until(&mut h, "the field shows it", |h| {
        h.get_by_label(CARD_NAME).accesskit_node().value().is_some_and(|value| value == "bench mic")
    });

    rename(&mut h, "");
    until(&mut h, "the name is gone", |_| listed_name(&bench).is_none());
}

#[test]
fn a_click_that_ends_the_typing_sets_the_name_and_its_own_choice() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let mut h = card_set_up(&bench);
    h.get_by_role_and_label(Role::RadioButton, NEW_TRACKS).scroll_to_me();
    h.run_steps(2);

    type_name(&mut h, "bench mic");
    // the pointer, as only its click takes the focus from the field
    h.get_by_role_and_label(Role::RadioButton, NEW_TRACKS).click();
    h.run_steps(2);
    until(&mut h, "the name and the tracks are both set", |_| {
        listed_name(&bench).as_deref() == Some("bench mic") && takes(&bench).layout.onto == TakeOnto::New
    });
}

#[test]
fn technical_details_open_and_tell_the_role() {
    let bench = Bench::new();
    let mut h = card_set_up(&bench);
    assert!(h.query_by_label(KNOWN_AS).is_none(), "folded at first");

    h.get_by_label(TECHNICAL).click_accesskit();
    until(&mut h, "the fold is open", |h| h.query_by_label(KNOWN_AS).is_some());
    assert!(h.query_all_by_label(SOUND).next().is_some(), "the role stands in it");

    h.get_by_label(TECHNICAL).click_accesskit();
    until(&mut h, "the fold is closed", |h| h.query_by_label(KNOWN_AS).is_none());
}
