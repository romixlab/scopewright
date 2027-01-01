//! Each state of the accepted States page as a picture (REC-6), of the sound card in the narrow panel. The states
//! without an input are pictures of `src/empty.rs`.
//!
//! The fake card's samples are noise up to full scale: at 0 dB nearly too loud. Turned down by [QUIETER] they are
//! at a level that is fine, turned up by [LOUDER] they clip.

use egui::accesskit::Role;
use egui::{Context, Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{Container, FakeEndpoint, FakeStep, Format, Gain, UMC202HD_ID};
use futures_lite::future::block_on;
use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::{SourceInfoOwned, TakeLayoutOwned, TakeSpread};
use sw_api::sw_view_api::View as _;
use sw_record_testkit::{AT_48K, BUS, Bench, POWER, SOUND, source};
use sw_record_ui::{Ask, Help, Input, InputParts, LevelControl, RECORD, RecordPanel, STOP, Trouble};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ve_theme::Tone;
use ww_si::Count;
use ww_si::units::{Byte, Frame};

/// The narrow panel of the States page, high enough for the inputs of the bench with one Set up open.
const NARROW: egui::Vec2 = vec2(344.0, 480.0);

/// The blocks of one second.
const SECOND_BLOCKS: u64 = 100;

/// Blocks of a tenth of a second.
const HEARD_AT_ONCE: u64 = 10;

/// What the card of the calm pictures is turned down by, so its level is fine.
const QUIETER: f32 = -12.0;

/// What the card of the picture that is too loud is turned up by, so every block of each channel clips.
const LOUDER: f32 = 20.0;

/// What is free on the disk of the pictures that tell it.
const FREE: Count<Byte, u64> = Count::new(120_000_000_000);

/// 16 bits: a sample at full scale counts as clipped.
const AT_16_BITS: Format = Format::int(48_000, 2, Container::bounded(16), 16).with_mask(0x3);

/// The length of a recording of [SECOND_BLOCKS].
const SECOND: Count<Frame, u64> = Count::new(48_000);

/// The blocks a recording gets for its level. With those of [record_second] they stay below one and a half seconds, where
/// a take next tells its length and size, so a picture shows the same ones however fast the PC is.
const HEARD_BLOCKS: u64 = 40;

/// The label that opens an input's Set up.
const SET_UP: &str = "Set up";
/// The label that opens what is read of an input's device.
const DETAILS: &str = "Technical details";

/// The sound card's input.
fn card() -> SourceRefOwned {
    source(SOUND, "samples")
}

/// The narrow panel on `bench` with what `parts` add, its first read answered, the sound card its only input: beside the
/// fake boards' thirty its row stands below the window.
fn narrow(bench: &Bench, parts: Vec<Box<dyn InputParts>>) -> Harness<'static, RecordPanel> {
    bench.commands.unmount(POWER);
    bench.commands.unmount(BUS);
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let api = bench.api.clone().promises(runtime);
    let panel = RecordPanel::new(api, parts);
    let mut h = sw_ui_testkit::settled_with(NARROW, (manual, bench.tasks.clone()), RecordPanel::ui, panel);
    // the first frames were laid out without the theme: a click would miss
    h.run_steps(2);
    until(bench, &mut h, "the inputs are read", |h| {
        h.query_by_label(RECORD).is_some() || h.query_by_label(STOP).is_some()
    });
    h
}

/// Runs frames until `done` holds, with time between them for the session's own threads.
fn until(bench: &Bench, h: &mut Harness<'_, RecordPanel>, what: &str, done: impl Fn(&Harness<'_, RecordPanel>) -> bool) {
    bench.until(what, |_| {
        h.step();
        done(h)
    });
}

/// Whether a label holds `text`.
fn shows(h: &Harness<'_, RecordPanel>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Whether the row has its meter, also with no level on it.
fn has_meter(h: &Harness<'_, RecordPanel>) -> bool {
    h.query_all_by_role(Role::ProgressIndicator).next().is_some()
}

/// Runs frames until a label holds `text`.
fn until_shown(bench: &Bench, h: &mut Harness<'_, RecordPanel>, text: &str) {
    until(bench, h, text, |h| shows(h, text));
}

/// Compares the panel with the picture `name`.
fn picture(h: &mut Harness<'_, RecordPanel>, name: &str) {
    h.run_steps(2);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

/// A session whose card is `endpoint`, its rate and bits chosen.
fn session(endpoint: FakeEndpoint) -> Bench {
    let bench = Bench::with_card(endpoint);
    bench.set_card_format(AT_48K);
    bench
}

/// The card at a level that is fine.
fn calm() -> FakeEndpoint {
    turned(QUIETER)
}

/// The card with the gain of each channel at `gain` dB.
fn turned(gain: f32) -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    let volume = endpoint.state.volume.as_mut().expect("the card has a gain");
    volume.channels.fill(Gain::try_new(gain).expect("finite"));
    endpoint
}

/// Clicks Preview and releases the card's blocks once the panel listens to it, until its level shows. A listener reads the newest window of
/// the blocks that came since it looked last, so a busy PC needs more of them for a reading.
fn hear(bench: &Bench, h: &mut Harness<'_, RecordPanel>) {
    until(bench, h, "the button that shows the level", |h| {
        h.query_by_label(&crate::preview_of(bench)).is_some()
    });
    h.get_by_label(&crate::preview_of(bench)).click_accesskit();
    until(bench, h, "the panel listens to the card", |_| bench.sound.streaming(UMC202HD_ID));
    until(bench, h, "the level of the card", |h| {
        bench.release(HEARD_AT_ONCE);
        shows(h, " dB")
    });
}

/// Records one second of the card, and waits until the session tells all of it. A panel opened then reads the length and
/// the size of that second at once; one opened earlier may show those of its half for up to a second.
fn record_second(bench: &Bench) {
    bench.record(vec![card()]);
    bench.release(SECOND_BLOCKS);
    bench.until("the second is recorded", |bench| bench.take().is_some_and(|take| take.length >= SECOND));
}

/// Releases [HEARD_BLOCKS] of the recording that runs, one a frame until its level shows: a take's levels come with its
/// blocks.
fn hear_recording(bench: &Bench, h: &mut Harness<'_, RecordPanel>) {
    let left = Cell::new(HEARD_BLOCKS);
    until(bench, h, "the level of the recording", |h| {
        if left.get() > 0 {
            bench.release(1);
            left.set(left.get() - 1);
        }
        shows(h, " dB")
    });
    bench.release(left.get());
}

/// Clicks the first control under the card's name whose label holds `label`.
fn click_of_card(bench: &Bench, h: &mut Harness<'_, RecordPanel>, label: &str) {
    let name = bench.sources().into_iter().find(|input| input.source == card()).expect("the card is listed").name;
    let named = h.query_all_by_label_contains(name.as_str()).map(|node| node.rect().top());
    let top = named.reduce(f32::min).expect("the card has a row");
    let under = h.query_all_by_label_contains(label).filter(|node| node.rect().top() >= top);
    let nearest = under.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    nearest.unwrap_or_else(|| panic!("{label:?} is under the card")).click_accesskit();
    h.run_steps(3);
}

/// What the test's kind of input is told to say, and the actions that were clicked.
#[derive(Clone)]
struct FakeParts {
    trouble: Trouble,
    acted: Arc<Mutex<Vec<&'static str>>>,
}

impl FakeParts {
    fn new(trouble: Trouble) -> Self {
        Self { trouble, acted: Arc::default() }
    }

    fn acted(&self) -> Vec<&'static str> {
        self.acted.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl InputParts for FakeParts {
    fn claims(&self, source: &SourceInfoOwned) -> bool {
        source.source == card()
    }

    fn poll(&mut self, _ctx: &Context, _inputs: &[&SourceInfoOwned]) {}

    fn set_up(&mut self, _ui: &mut Ui, _input: Input<'_>) -> Option<Ask> {
        None
    }

    fn details(&mut self, _ui: &mut Ui, _input: Input<'_>) {}

    fn trouble(&self, input: Input<'_>) -> Vec<Trouble> {
        let mut trouble = self.trouble.clone();
        if let Some(help) = &mut trouble.help {
            help.off = input.off.map(str::to_owned);
        }
        vec![trouble]
    }

    fn act(&mut self, _input: Input<'_>, action: &'static str) {
        self.acted.lock().unwrap_or_else(PoisonError::into_inner).push(action);
    }

    fn level_control(&self, _source: &SourceInfoOwned) -> LevelControl {
        LevelControl::Gain
    }
}

#[test]
fn a_ready_input_has_no_line_of_trouble() {
    let bench = Bench::on_disk_with(calm(), FREE);
    bench.set_card_format(AT_48K);
    let mut h = narrow(&bench, Vec::new());
    hear(&bench, &mut h);
    assert!(shows(&h, "live"), "the panel listens once asked");
    assert!(shows(&h, "Level is fine"));
    assert!(shows(&h, "120 GB free"));
    assert!(shows(&h, " h fit"), "how long the input can record");
    for trouble in ["Gap", "Unplugged", "uses this input", "Held by", "no gaps"] {
        assert!(!shows(&h, trouble), "{trouble:?} shows while all is well");
    }
    picture(&mut h, "state_ready");
}

#[test]
fn an_input_that_is_heard_shows_its_level() {
    let bench = session(FakeEndpoint::umc202hd().exclusive_only());
    let mut h = narrow(&bench, Vec::new());
    hear(&bench, &mut h);
    assert!(shows(&h, "Nearly too loud"));
    picture(&mut h, "state_nearly_too_loud");
}

#[test]
fn clipped_samples_are_counted_until_clear() {
    let mut endpoint = turned(LOUDER);
    endpoint.formats = vec![AT_16_BITS];
    let bench = Bench::with_card(endpoint);
    bench.set_card_format(AT_16_BITS);
    let mut h = narrow(&bench, Vec::new());
    hear(&bench, &mut h);
    until_shown(&bench, &mut h, "clipped, turn it down");
    // a mask holds for the frame it is set in
    h.run_steps(2);
    // how many came until now is up to the PC
    let count = h.get_by_label_contains("clipped, turn it down").rect();
    let clear = h.get_by_label("Clear").rect();
    h.mask(count.with_max_x(clear.left() - 1.0));
    h.snapshot_options("state_too_loud", &sw_ui_testkit::snapshot_options());

    h.get_by_label("Clear").click_accesskit();
    until(&bench, &mut h, "the count is forgotten", |h| !shows(h, "clipped"));
}

/// The level while recording comes from the take, which the panel's own listening gives way to (REC-2).
#[test]
fn the_level_moves_while_the_input_records() {
    let bench = session(calm());
    let mut h = narrow(&bench, Vec::new());
    bench.record(vec![card()]);
    until_shown(&bench, &mut h, "recording");
    hear_recording(&bench, &mut h);
    assert!(shows(&h, "Level is fine"), "judged as before the recording");
    bench.stop();
}

#[test]
fn two_channels_get_a_track_each() {
    let bench = session(FakeEndpoint::umc202hd());
    let layout = TakeLayoutOwned { spread: TakeSpread::Apart, ..TakeLayoutOwned::default() };
    let session = bench.api.session();
    futures_lite::future::block_on(session.sources().lay_out(&bench.api.cx(), card(), layout)).expect("laid out");
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "ch 1 2 · a track each");
    picture(&mut h, "state_two_tracks");
}

#[test]
fn a_recording_without_a_loss_says_no_gaps() {
    let bench = Bench::on_disk_with(calm(), FREE);
    bench.set_card_format(AT_48K);
    record_second(&bench);
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "no gaps");
    hear_recording(&bench, &mut h);
    until_shown(&bench, &mut h, "0:01");
    assert!(!shows(&h, "lost at"), "nothing was lost");
    picture(&mut h, "state_recording");
}

#[test]
fn a_gap_says_what_was_lost_and_shows_it_on_the_timeline() {
    let bench = session(calm().with_step(SECOND_BLOCKS / 2, FakeStep::Skip(480)));
    record_second(&bench);
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "Gap: 10 ms lost at 0:00.");
    assert!(!shows(&h, "no gaps"), "there is one");
    hear_recording(&bench, &mut h);
    until_shown(&bench, &mut h, "0:01");
    // the half before the gap, which the gap closed; the rest waits in memory
    until_shown(&bench, &mut h, " kB");
    picture(&mut h, "state_gap");

    let visible = || block_on(bench.api.view().get(&bench.api.cx())).expect("the view reads").visible;
    let before = visible();
    h.get_by_label("Show").click_accesskit();
    h.run_steps(6);
    assert_ne!(visible(), before, "the timeline moved to the gap");
    assert!(!shows(&h, "failed"), "the timeline is asked for a span it takes");
}

#[test]
fn an_unplugged_recording_waits_until_stop_waiting() {
    let bench = session(FakeEndpoint::umc202hd());
    record_second(&bench);
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "no gaps");
    bench.sound.unplug(UMC202HD_ID).expect("the card is there");
    until_shown(&bench, &mut h, "Recording goes on by itself when it is back.");
    assert!(!shows(&h, "no gaps"), "it says what is wrong, not that all is well");
    assert!(shows(&h, "UMC202HD 192k"), "the row keeps the card's name while it is away");
    assert!(has_meter(&h), "the scale stays, without a level");
    until_shown(&bench, &mut h, " kB");
    picture(&mut h, "state_unplugged");

    h.get_by_label("Stop waiting").click_accesskit();
    until(&bench, &mut h, "nothing waits any more", |h| !shows(h, "Stop waiting"));
    bench.sound.plug(UMC202HD_ID).expect("the card is there");
    until(&bench, &mut h, "the recording ended", |_| bench.state() == CaptureState::Idle);
}

#[test]
fn a_program_that_uses_the_input_gives_it_up_on_preview() {
    let bench = Bench::with_card(FakeEndpoint::umc202hd().exclusive_only().used_by(9_120, "Discord"));
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "Discord uses this input.");
    assert!(shows(&h, "not listening"), "it can be taken over, so it is not held");
    assert!(!bench.sound.streaming(UMC202HD_ID), "an input another program uses is left alone");
    assert!(has_meter(&h), "the scale stays, without a level");
    picture(&mut h, "state_in_use");

    h.get_by_label(&crate::preview_of(&bench)).click_accesskit();
    until(&bench, &mut h, "the card is taken over", |_| bench.sound.streaming(UMC202HD_ID));
    until(&bench, &mut h, "the line is gone", |h| {
        bench.release(HEARD_AT_ONCE);
        !shows(h, "uses this input")
    });
}

#[test]
fn a_program_that_does_not_share_the_input_is_named() {
    let mut endpoint = FakeEndpoint::umc202hd().exclusive_only().used_by(4_711, "Reaper");
    endpoint.held = true;
    let bench = Bench::with_card(endpoint);
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "Reaper uses this input.");
    h.get_by_label(&crate::preview_of(&bench)).click_accesskit();
    until_shown(&bench, &mut h, "Held by Reaper, which does not share it.");
    assert!(!shows(&h, "not listening"), "one that cannot be taken over has a word of its own");
    assert!(has_meter(&h), "the scale stays, without a level");
    picture(&mut h, "state_held");
}

/// A card turned down in the computer, as the sound card's part says it.
fn turned_down() -> FakeParts {
    FakeParts::new(Trouble {
        tone: Tone::Warn,
        text: "Turned down in the computer by 12 dB. This only costs resolution.".to_owned(),
        help: Some(Help {
            action: "zero",
            label: "Set to 0 dB".to_owned(),
            tip: "Sets the device's own gain to 0 dB".to_owned(),
            off: None,
        }),
    })
}

#[test]
fn a_trouble_only_the_kind_of_input_knows_has_its_line_and_its_button() {
    let bench = session(FakeEndpoint::umc202hd());
    let parts = turned_down();
    let mut h = narrow(&bench, vec![Box::new(parts.clone())]);
    until_shown(&bench, &mut h, "Turned down in the computer by 12 dB.");
    picture(&mut h, "state_turned_down");

    h.get_by_label("Set to 0 dB").click_accesskit();
    h.run_steps(2);
    assert_eq!(parts.acted(), ["zero"], "the part is told once, whatever the click did");
}

#[test]
fn a_button_of_the_kind_of_input_is_off_while_it_records() {
    let bench = session(FakeEndpoint::umc202hd());
    bench.record(vec![card()]);
    let parts = turned_down();
    let mut h = narrow(&bench, vec![Box::new(parts.clone())]);
    until_shown(&bench, &mut h, "Set to 0 dB");
    let button = h.get_by_label("Set to 0 dB");
    assert!(button.accesskit_node().is_disabled(), "the scale would change halfway through the recording");
    button.click_accesskit();
    h.run_steps(2);
    assert!(parts.acted().is_empty(), "the part is not told");
}

#[test]
fn the_set_up_of_a_ready_input_opens_with_its_details() {
    let bench = session(FakeEndpoint::umc202hd());
    let mut h = narrow(&bench, Vec::new());
    click_of_card(&bench, &mut h, SET_UP);
    until_shown(&bench, &mut h, DETAILS);
    picture(&mut h, "state_set_up");

    click_of_card(&bench, &mut h, DETAILS);
    picture(&mut h, "state_set_up_details");
}

#[test]
fn the_set_up_of_an_input_that_records_shows_what_is_off() {
    let bench = session(FakeEndpoint::umc202hd());
    record_second(&bench);
    let mut h = narrow(&bench, Vec::new());
    until_shown(&bench, &mut h, "no gaps");
    click_of_card(&bench, &mut h, SET_UP);
    until_shown(&bench, &mut h, DETAILS);
    hear_recording(&bench, &mut h);
    until_shown(&bench, &mut h, "0:01");
    picture(&mut h, "state_set_up_recording");
}
