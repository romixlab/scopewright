//! No sound card is opened that nobody asked for (REC-13): three cards on eventfull's fake, one of them connected.

use crate::{TALL, power};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{FakeEndpoint, UMC202HD_ID};
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::InputState;
use sw_record_testkit::{Bench, SOUND, source};
use sw_record_ui::{RECORD, RecordPanel};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// The frames of some seconds: the harness moves egui's time by a quarter of a second in each.
const SECONDS: usize = 40;

/// The button that shows a level.
const SHOW_LEVEL: &str = "Show level";

/// The ids of the three cards; each is under the role `audio` and its place here.
const CARDS: [&str; 3] = [UMC202HD_ID, "fake:second", "fake:third"];

/// A session with three cards, the first connected.
fn three_cards() -> Bench {
    let cards = CARDS.iter().enumerate().map(|(at, id)| {
        let mut card = FakeEndpoint::umc202hd();
        card.endpoint.id = (*id).to_owned();
        card.endpoint.device = format!("Card {at}");
        card
    });
    Bench::with_cards(cards.collect())
}

/// The panel and whether its tile is on screen: a host polls a hidden one and does not draw it.
type Tile = (RecordPanel, bool);

/// The panel on `bench`, its first read answered.
fn panel(bench: &Bench) -> Harness<'static, Tile> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let shown = RecordPanel::new(bench.api.clone().promises(runtime), Vec::new());
    let app = |(panel, is_shown): &mut Tile, ui: &mut egui::Ui| {
        if *is_shown { panel.ui(ui) } else { panel.poll(ui.ctx()) }
    };
    let mut h = sw_ui_testkit::settled_with(TALL, (manual, bench.tasks.clone()), app, (shown, true));
    ve_theme::setup(&h.ctx);
    h.run_steps(2);
    seen(bench, &mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
    h
}

/// Runs frames until `done` holds, letting blocks of every card out, with time for the session's own threads.
fn seen(bench: &Bench, h: &mut Harness<'_, Tile>, what: &str, done: impl Fn(&Harness<'_, Tile>) -> bool) {
    bench.until(what, |bench| {
        for id in CARDS {
            bench.sound.release(id, 2);
        }
        h.step();
        done(h)
    });
}

/// Runs the frames of some seconds, the system telling its cards anew in some of them.
fn some_seconds(bench: &Bench, h: &mut Harness<'_, Tile>) {
    for frame in 0..SECONDS {
        if frame % 10 == 0 {
            bench.port.relist();
        }
        for id in CARDS {
            bench.sound.release(id, 2);
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// Clicks Show level of the card at `at`: the first one below the card's own row, wherever the list has it.
fn show_level(bench: &Bench, h: &mut Harness<'_, Tile>, at: usize) {
    seen(bench, h, "each card has the button", |h| h.query_all_by_label(SHOW_LEVEL).count() == CARDS.len());
    let card = source(&format!("audio{at}"), "samples");
    let listed = bench.sources().into_iter().find(|listed| listed.source == card).expect("listed");
    let row = h.get_by_label(&format!("Record {}", listed.name.as_str())).rect().top();
    let below = h.query_all_by_label(SHOW_LEVEL).filter(|button| button.rect().top() > row);
    let button = below.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    button.expect("its button").click_accesskit();
}

/// The cards whose stream is open.
fn streaming(bench: &Bench) -> Vec<usize> {
    (0..CARDS.len()).filter(|at| bench.sound.streaming(CARDS[*at])).collect()
}

#[test]
fn a_panel_that_is_drawn_opens_no_card() {
    let bench = three_cards();
    let mut h = panel(&bench);
    some_seconds(&bench, &mut h);
    assert_eq!(bench.sound.opens(), 0, "nobody asked for a level");
    for role in ["audio1", "audio2"] {
        assert!(!bench.is_open(role), "{role} was not connected");
    }
    let why = "takes the card from other programs while it is shown";
    assert_eq!(h.query_all_by_label_contains(why).count(), CARDS.len(), "each row says why it has no level");
    assert!(bench.sources().iter().any(|listed| listed.source == power()), "the dongles are listed beside them");
    let heard = |state: InputState| state == InputState::Listening;
    seen(&bench, &mut h, "a dongle's level needs no click", |_| heard(state(&bench, &power())));
}

/// Where `input` stands, as the session tells it.
fn state(bench: &Bench, input: &sw_api::sw_api_types::SourceRefOwned) -> InputState {
    use sw_api::sw_session_api::{Inputs as _, Session as _};
    let session = bench.api.session();
    let inputs = futures_lite::future::block_on(session.inputs().list(&bench.api.cx())).expect("listed");
    inputs.iter().find(|info| info.source == *input).expect("an input").state
}

#[test]
fn show_level_opens_that_card_alone() {
    let bench = three_cards();
    let mut h = panel(&bench);
    show_level(&bench, &mut h, 1);
    seen(&bench, &mut h, "the level of the second card", |h| {
        h.query_all_by_label_contains(" dB").next().is_some()
    });
    some_seconds(&bench, &mut h);
    assert_eq!(streaming(&bench), [1]);
    assert_eq!(bench.sound.opens(), 1, "opened once, and no other");
}

#[test]
fn a_disconnected_card_stays_closed() {
    let bench = three_cards();
    let mut h = panel(&bench);
    show_level(&bench, &mut h, 0);
    seen(&bench, &mut h, "the card listens", |_| streaming(&bench) == [0]);
    let opens = bench.sound.opens();

    bench.disconnect(SOUND);
    seen(&bench, &mut h, "its stream closes", |_| streaming(&bench).is_empty());
    some_seconds(&bench, &mut h);
    // another device arrives, so the panel follows other inputs than before
    let device = std::sync::Arc::new(sw_fake_device::FakePortwright::new());
    bench.commands.mount("zz0", device).expect("a role of its own");
    some_seconds(&bench, &mut h);
    // the panel comes back from behind another tile, so its streams start again
    let is_let_go = |_: &Harness<'_, Tile>| state(&bench, &power()) == InputState::Closed;
    h.state_mut().1 = false;
    seen(&bench, &mut h, "a hidden panel listens to nothing", is_let_go);
    h.state_mut().1 = true;
    some_seconds(&bench, &mut h);
    assert!(!bench.is_open(SOUND), "nobody connected it");
    assert_eq!(bench.sound.opens(), opens, "nobody opened it");

    show_level(&bench, &mut h, 0);
    seen(&bench, &mut h, "the person asks for it again", |_| streaming(&bench) == [0]);
}

/// Disconnected behind another tile, the card is not taken by the streams that start as the panel is drawn again.
#[test]
fn a_card_disconnected_while_the_panel_is_hidden_stays_closed() {
    let bench = three_cards();
    let mut h = panel(&bench);
    show_level(&bench, &mut h, 1);
    seen(&bench, &mut h, "the card listens", |_| streaming(&bench) == [1]);
    h.state_mut().1 = false;
    seen(&bench, &mut h, "a hidden panel lets it go", |_| streaming(&bench).is_empty());
    h.state_mut().1 = true;
    seen(&bench, &mut h, "the choice lasts", |_| streaming(&bench) == [1]);

    h.state_mut().1 = false;
    seen(&bench, &mut h, "it is let go again", |_| streaming(&bench).is_empty());
    let opens = bench.sound.opens();
    bench.disconnect("audio1");
    h.state_mut().1 = true;
    some_seconds(&bench, &mut h);
    assert!(!bench.is_open("audio1"), "nobody connected it");
    assert_eq!(bench.sound.opens(), opens, "nobody opened it");
}

#[test]
fn a_card_records_without_show_level() {
    let bench = three_cards();
    let mut h = panel(&bench);
    let card = bench
        .sources()
        .into_iter()
        .find(|listed| listed.source == source(SOUND, "samples"))
        .expect("listed");
    h.get_by_label(&format!("Record {}", card.name.as_str())).click_accesskit();
    seen(&bench, &mut h, "it records", |_| matches!(bench.state(), CaptureState::Recording { .. }));
    seen(&bench, &mut h, "the level of the recording", |h| {
        h.query_all_by_label_contains(" dB").next().is_some()
    });
    assert_eq!(streaming(&bench), [0]);

    bench.stop();
    seen(&bench, &mut h, "the card is let go", |_| streaming(&bench).is_empty());
    let opens = bench.sound.opens();
    some_seconds(&bench, &mut h);
    assert_eq!(bench.sound.opens(), opens, "its level was not asked for");
}
