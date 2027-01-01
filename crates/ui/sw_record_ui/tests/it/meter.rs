//! The level of each kind of input in the panel, its verdict, and what is followed while the panel is hidden.

use crate::{TALL, panel, power};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::future::block_on;
use std::time::Duration;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{InputState, Inputs as _, Session as _};
use sw_record_testkit::{AT_48K, BUS, Bench, SOUND, source};
use sw_record_ui::RecordPanel;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Fixed;
use ww_uart::Second;

/// Most frames a test feeds an input for: its readings come beside the frames.
const FED_FRAMES_MAX: usize = 1_000;

/// How long a fed frame waits, so the session's own threads get to their work.
const FRAME: Duration = Duration::from_millis(5);

/// Whether the panel shows a label with `text` in it.
fn shows<S>(h: &Harness<'_, S>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Feeds the bench before each frame until `done` holds.
fn fed<S>(h: &mut Harness<'_, S>, what: &str, mut feed: impl FnMut(), done: impl Fn(&Harness<'_, S>) -> bool) {
    for _ in 0..FED_FRAMES_MAX {
        if done(h) {
            return;
        }
        feed();
        std::thread::sleep(FRAME);
        h.step();
    }
    panic!("{what}: not within {FED_FRAMES_MAX} frames; the panel shows {:#?}", h.root());
}

/// Asks for the level of the card, as nothing listens to it by itself.
fn preview<S>(bench: &Bench, h: &mut Harness<'_, S>) {
    fed(
        h,
        "the button that shows the level",
        || {},
        |h| h.query_by_label(&crate::preview_of(bench)).is_some(),
    );
    h.get_by_label(&crate::preview_of(bench)).click_accesskit();
}

/// The sound card's input.
fn sound() -> SourceRefOwned {
    source(SOUND, "samples")
}

/// Where `input` stands, as the session tells it.
fn state(bench: &Bench, input: &SourceRefOwned) -> InputState {
    let session = bench.api.session();
    let inputs = block_on(session.inputs().list(&bench.api.cx())).expect("the inputs are listed");
    inputs.iter().find(|info| info.source == *input).expect("listed").state
}

#[test]
fn an_input_nobody_hears_shows_no_number() {
    let bench = Bench::new();
    let h = panel(&bench);
    assert!(shows(&h, "–"), "no level is no zero");
    assert!(!shows(&h, "0.0 dB"));
    assert!(!shows(&h, "Level is fine"), "nothing is judged");
}

#[test]
fn a_sound_shows_decibels_and_a_verdict_for_its_channels() {
    let bench = Bench::with_card(FakeEndpoint::umc202hd().exclusive_only());
    bench.set_card_format(AT_48K);
    let mut h = panel(&bench);
    preview(&bench, &mut h);
    fed(&mut h, "the level in decibels", || bench.release(2), |h| shows(h, " dB"));

    // the fake card's noise comes near full scale; at 24 bits none of these samples is at it
    assert!(shows(&h, "Nearly too loud"));
    assert!(!shows(&h, " 0.0 dB"), "0.0 is kept for a sound that is clipped");
    let ticks = h.query_all_by_role_and_label(Role::CheckBox, "Channel 2").count();
    assert_eq!(ticks, 1, "the card alone has two channels");
}

#[test]
fn a_channel_that_is_left_out_is_laid_out_so() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    h.get_by_role_and_label(Role::CheckBox, "Channel 2").click_accesskit();
    let off = |bench: &Bench| {
        let source = bench.sources().into_iter().find(|listed| listed.source == sound()).expect("listed");
        let layout = source.takes.expect("a card's take is laid out").layout;
        layout.off.iter().map(|off| off.get()).collect::<Vec<_>>()
    };
    fed(&mut h, "the layout is set", || {}, |_| off(&bench) == [1]);
}

#[test]
fn a_current_shows_in_amperes() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    fed(&mut h, "the current", || bench.power.plug().measure(Fixed::new(120)), |h| shows(h, "0.120"));
    assert!(shows(&h, " A"));
}

/// The rows as they stand: where each has its button, and how many are said to be live, silent and away.
fn rows<S>(h: &Harness<'_, S>) -> (Vec<(String, egui::Rect)>, [usize; 3]) {
    let buttons = h.query_all_by_role(Role::Button);
    let named = buttons.filter_map(|button| Some((button.accesskit_node().label()?, button.rect())));
    let words = ["live", "not listening", "not connected"].map(|word| h.query_all_by_label(word).count());
    (named.filter(|(name, _)| name.starts_with("Record ")).collect(), words)
}

/// A stream that ends while its device is there is opened again each second: no row changes its word or moves.
#[test]
fn a_stream_that_ends_and_opens_again_moves_no_row() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let opens = || bench.power.ticks().opens().get();
    fed(&mut h, "the stream opened again", || {}, |_| opens() >= 2);
    fed(&mut h, "the rows as they stand", || {}, |h| rows(h).1[0] > 0);
    let (stood, until) = (rows(&h), opens() + 2);
    assert!(stood.0.iter().any(|(name, _)| name.contains("ticks")), "the stream has a row: {:?}", stood.0);
    fed(
        &mut h,
        "two more ends",
        || {},
        |h| {
            assert_eq!(rows(h), stood, "the rows stand still");
            opens() >= until
        },
    );
}

/// An input whose stream the device refuses is tried again each second: no row changes its word or moves.
#[test]
fn a_stream_that_is_refused_each_time_moves_no_row() {
    let bench = Bench::new();
    bench.power.ticks().refuse();
    let mut h = panel(&bench);
    let refusals = || bench.power.ticks().refusals().get();
    fed(&mut h, "the stream tried again", || {}, |_| refusals() >= 2);
    fed(&mut h, "the rows as they stand", || {}, |h| rows(h).1[0] > 0 && rows(h).1[1] > 0);
    let (stood, until) = (rows(&h), refusals() + 2);
    assert!(stood.0.iter().any(|(name, _)| name.contains("ticks")), "the stream has a row: {:?}", stood.0);
    assert_eq!(stood.1[2], 0, "every device is there");
    fed(
        &mut h,
        "two more tries",
        || {},
        |h| {
            assert_eq!(rows(h), stood, "the rows stand still");
            refusals() >= until
        },
    );
}

#[test]
fn a_bus_shows_items_a_second() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let mut at = 0_u32;
    let feed = || {
        at += 100;
        bench.bus.uarts()[0].receive(Second::micro(at), b"hello");
    };
    fed(&mut h, "the traffic", feed, |h| shows(h, " /s"));
    assert_eq!(state(&bench, &source(BUS, "uart[0].rx")), InputState::Listening);
}

#[test]
fn a_hidden_panel_lets_the_inputs_go() {
    let bench = Bench::new();
    bench.set_card_format(AT_48K);
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let api = bench.api.clone().promises(runtime);
    let shown = RecordPanel::new(api, Vec::new());
    // The panel, and whether its tile is on screen: a host polls a hidden one and does not draw it.
    let app = |(panel, is_shown): &mut (RecordPanel, bool), ui: &mut egui::Ui| {
        if *is_shown { panel.ui(ui) } else { panel.poll(ui.ctx()) }
    };
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, bench.tasks.clone()), app, (shown, true));

    preview(&bench, &mut h);
    let feed = || {
        bench.release(2);
        bench.power.plug().measure(Fixed::new(120));
    };
    fed(&mut h, "both are heard", feed, |_| {
        [sound(), power()].iter().all(|input| state(&bench, input) == InputState::Listening)
    });
    h.state_mut().1 = false;
    fed(&mut h, "both are let go", feed, |_| {
        [sound(), power()].iter().all(|input| state(&bench, input) == InputState::Closed)
    });
    h.state_mut().1 = true;
    fed(&mut h, "the dongle's is heard again", feed, |_| state(&bench, &power()) == InputState::Listening);
    assert_eq!(state(&bench, &sound()), InputState::Closed, "Preview is off again");
}

/// The line under the level keeps its place while the device is away, so what stands under it does not move (DEV-37).
#[test]
fn what_is_under_the_level_stays_when_the_input_goes_away() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let words = |h: &Harness<'_, RecordPanel>, word: &str| h.query_all_by_label(word).count();
    let wanted = source(BUS, "uart[0].rx");
    let listed = bench.sources().into_iter().find(|listed| listed.source == wanted);
    let name = listed.expect("the bus device has it").name.as_str().to_owned();
    // an input that records keeps its row while its device is away
    h.get_by_label(&format!("Record {name}")).click_accesskit();
    // the length of the recording, `0:01`, is the line under the level
    let length = |h: &Harness<'_, RecordPanel>| {
        let row = h.get_by_label(&format!("Set up {name}")).rect().top();
        let tops = h.query_all_by_label_contains("0:").map(|label| label.rect().top());
        tops.filter(|top| *top > row).reduce(f32::min).map(|top| top - row)
    };
    fed(&mut h, "it records", || {}, |h| words(h, "recording") == 1 && length(h).is_some());
    let heard = length(&h).expect("it was there");

    bench.commands.unmount(BUS);
    fed(&mut h, "the device is away", || {}, |h| words(h, "waiting for it") == 1);
    let away = length(&h).expect("the recording is still told");
    assert!((away - heard).abs() < 0.5, "{away} points under the row's top, {heard} before");
}
