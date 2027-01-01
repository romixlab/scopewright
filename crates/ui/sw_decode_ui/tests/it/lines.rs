//! A decoder of logic lines in the panel: the real SPI decoder over a capture of a fake probe, its channels and its
//! parameters (DEC-10).

use egui::accesskit::Role;
use egui::{Key, Modifiers, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{History as _, Logic as _, Session as _};
use sw_decode_ui::DecodersWidget;
use sw_fake_logic::FakeProbe;
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, texts, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, TriggerOwned};
use ww_si::{Count, Hertz, Index, Second};

sw_panels::inventory::submit!(sw_decode::Linked(&sw_decode_spi::DECODER));

/// Tall enough for every decoder of the tests with its lines and its parameters.
const SIZE: Vec2 = vec2(560.0, 1_100.0);

const ATTACH: &str = "Attach SPI";
/// The parameter of the bits of a word.
const WORD: &str = "Word";

/// The levels of CS, SCK, MOSI and MISO (bit 0 to 3) of a transfer of 8 bits in mode 0, all of them high, 20 samples each.
fn transfer() -> Vec<u32> {
    let mut all = vec![0b0001; 100];
    for _bit in 0..8 {
        all.extend([0b1100; 10]);
        all.extend([0b1110; 10]);
    }
    all.extend([0b0000; 10]);
    all.extend([0b0001; 100]);
    all
}

/// A bench with a probe as `la0`.
fn with_probe() -> Bench {
    let (bench, probe) = (Bench::start(), Arc::new(FakeProbe::new()));
    probe.analyzer().set_signal(Second::milli(0_u32), transfer());
    bench.commands.mount("la0", probe).expect("la0 is a role");
    bench
}

/// Captures the first four channels of the probe, which are called CS, SCK, MOSI and MISO.
fn capture(bench: &Bench) {
    let config = CaptureConfigOwned {
        channels: MaxLen::new((0..4).map(Index::new).collect()).expect("few channels"),
        rate: Hertz::mega(100_u32),
        samples: Count::new(u32::try_from(transfer().len()).expect("a short signal")),
        pre_trigger: Count::new(0),
        threshold: None,
        trigger: TriggerOwned::Now,
        trigger_out: false,
    };
    let analyzer = sw_panels::bus_source("la0", "logic").expect("short names");
    let served = bench.commands.clone().served();
    block_on(served.session().logic().capture(&CallContext::local(), analyzer, config)).expect("it is armed");
}

fn opened(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.show(Box::new(DecodersWidget::default()), SIZE);
    until(&mut h, "the decoder", |h| shows(h, ATTACH));
    h
}

/// The panel with the lane of a capture.
fn captured(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = opened(bench);
    capture(bench);
    until(&mut h, "the lane", |h| shows(h, &chosen("sck", "SCK, channel 1")));
    h
}

/// What the choice of `line` says once `channel` of the captured lane is chosen.
fn chosen(line: &str, channel: &str) -> String {
    format!("Channel of {line} for SPI: {channel} of la0 logic:0-3")
}

fn is_disabled(h: &Harness<'_, Opened>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// Opens the choice of `line` and takes `option`.
fn pick(h: &mut Harness<'_, Opened>, line: &str, option: &str) {
    h.get_by_label(&format!("Channel of {line} for SPI")).click();
    until(h, "the channels", |h| h.query_by_label(option).is_some());
    h.get_by_label(option).click();
    h.run_steps(2);
}

/// Writes `value` in the place of what the parameter `name` has.
fn write(h: &mut Harness<'_, Opened>, name: &str, value: &str) {
    h.get_by_role_and_label(Role::TextInput, name).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, name).type_text(value);
    h.run_steps(2);
}

#[test]
fn a_decoder_of_lines_waits_for_a_digital_lane() {
    let bench = with_probe();
    let mut h = opened(&bench);
    assert!(is_disabled(&h, ATTACH), "there is no lane");
    h.get_by_label("Channel of sck for SPI").click();
    until(&mut h, "the reason", |h| shows(h, "No digital lanes: capture with a logic analyzer first."));
}

#[test]
fn channels_of_the_names_of_the_lines_are_chosen_and_attached() {
    let bench = with_probe();
    let mut h = captured(&bench);
    for (line, channel) in [("cs", "CS, channel 0"), ("mosi", "MOSI, channel 2"), ("miso", "MISO, channel 3")] {
        assert!(shows(&h, &chosen(line, channel)), "{line}: {:?}", texts(&h));
    }
    h.snapshot_options("decoder_lines", &snapshot_options());
    h.get_by_label(ATTACH).click();
    until(&mut h, "the decoder attached", |h| shows(h, "SPI is attached as decoder-"));
    until(&mut h, "the capture decoded", |h| shows(h, "all read"));
}

#[test]
fn a_line_takes_another_channel_and_only_one_that_may_be_missing_stays_empty() {
    let bench = with_probe();
    let mut h = captured(&bench);
    pick(&mut h, "miso", "not connected");
    until(&mut h, "the empty line", |h| shows(h, "Channel of miso for SPI: not connected"));
    pick(&mut h, "mosi", "MISO, channel 3 of la0 logic:0-3");
    until(&mut h, "the other channel", |h| shows(h, &chosen("mosi", "MISO, channel 3")));
    assert!(!is_disabled(&h, ATTACH), "the decoder works without miso");

    h.get_by_label("Channel of sck for SPI").click();
    until(&mut h, "the channels", |h| h.query_by_label("not connected").is_some());
    assert!(is_disabled(&h, "not connected"), "the clock is needed");
}

#[test]
fn a_chosen_channel_whose_lane_is_taken_back_cannot_be_attached() {
    let bench = with_probe();
    let mut h = captured(&bench);
    pick(&mut h, "sck", "MOSI, channel 2 of la0 logic:0-3");
    until(&mut h, "the other channel", |h| shows(h, &chosen("sck", "MOSI, channel 2")));
    let served = bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("the capture is taken back");
    until(&mut h, "the lane gone", |h| shows(h, "Channel of sck for SPI: channel of la0 logic:0-3 (gone)"));
    assert!(is_disabled(&h, ATTACH));
}

#[test]
fn a_parameter_is_set_in_the_form_and_a_wrong_one_is_refused_there() {
    let bench = with_probe();
    let mut h = captured(&bench);
    write(&mut h, WORD, "33");
    until(&mut h, "the refusal", |h| shows(h, "This is no value") && shows(h, "1 to 32 bit"));
    assert!(is_disabled(&h, ATTACH), "no decoder takes it");

    h.get_by_label("Reset Word").click();
    until(&mut h, "the first value", |h| !shows(h, "This is no value") && !is_disabled(h, ATTACH));

    write(&mut h, WORD, "4");
    h.get_by_label(ATTACH).click();
    until(&mut h, "the decoder attached", |h| shows(h, "SPI is attached as decoder-"));
}

#[test]
fn a_decoder_without_parameters_has_no_form() {
    let bench = with_probe();
    let h = opened(&bench);
    assert!(shows(&h, "SPI parameters"), "{:?}", texts(&h));
    assert!(!shows(&h, "Refuser parameters"), "{:?}", texts(&h));
}
