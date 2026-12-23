//! The UART terminal, headless through `egui_kittest`, over the real command API behind its gate and the fake
//! Portwright in a hub in memory: the person sets the line, sends text and hex and sends a break by clicking and
//! typing, on the screen too, and the fake port keeps what came; what it receives shows on the screen.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::RoleOwned;
use sw_commands::{Clock as _, Commands, SystemClock, Threads};
use sw_devices::FakeHub;
use sw_fake_device::FakePortwright;
use sw_uart_ui::{SendSettings, TerminalPanel};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_uart::{Mode, Second};

/// The role the fake hub names the first device by.
const ROLE: &str = "portwright0";

/// The port the terminal drives.
const PORT: &str = "uart[0]";

/// A session of the person with one fake Portwright under [ROLE] when `connected`, its library in a scratch folder.
struct Bench {
    api: sw_api::Caller,
    device: Arc<FakePortwright>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new(connected: bool) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let hub = FakeHub::new();
        let device = Arc::new(FakePortwright::new());
        hub.plug("portwright", "0A1B", device.clone());
        commands.use_hub(Arc::new(hub));
        let api = commands.caller();
        if connected {
            let role = RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short"));
            block_on(api.hub().connect(&CallContext::local(), role)).expect("found");
        }
        Self { api, device, _root: root }
    }

    /// The terminal of [PORT], settled; its calls run on a manual runtime, settled at the start of each frame.
    fn terminal(&self) -> Harness<'static, TerminalPanel> {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api = self.api.clone().promises(runtime);
        let panel = TerminalPanel::new(api, ROLE.to_owned(), PORT.to_owned(), SendSettings::default());
        let mut h = sw_ui_testkit::settled(vec2(900.0, 220.0), manual, TerminalPanel::ui, panel);
        ve_theme::setup(&h.ctx);
        h.run_steps(6);
        h
    }
}

/// Most frames a test waits for a condition: far more than a request through the session's threads takes.
const STEPS_MAX: usize = 10_000;

/// Runs frames until `done` holds, `what` naming it when it never does.
fn until(h: &mut Harness<'_, TerminalPanel>, what: &str, done: impl Fn(&Harness<'_, TerminalPanel>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what}: not within {STEPS_MAX} frames");
}

/// Clicks the one control named `label` and lets what it asked for end.
fn click(h: &mut Harness<'_, TerminalPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

/// Opens the combo box `combo` and picks its option `option`.
fn pick(h: &mut Harness<'_, TerminalPanel>, combo: &str, option: &str) {
    click(h, combo);
    click(h, option);
}

/// Types `text` in the field to send.
fn type_draft(h: &mut Harness<'_, TerminalPanel>, text: &str) {
    h.get_by_label("Text to send").focus();
    h.run_steps(2);
    h.get_by_label("Text to send").type_text(text);
    h.run_steps(2);
}

/// The text on the terminal's screen.
fn screen(h: &Harness<'_, TerminalPanel>) -> String {
    h.get_by_label("Terminal").accesskit_node().value().unwrap_or_default()
}

/// Clicks the screen, so that it has the keyboard.
fn focus_screen(h: &mut Harness<'_, TerminalPanel>) {
    click(h, "Terminal");
}

/// Whether a line on screen holds `text`.
fn says(h: &Harness<'_, TerminalPanel>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Whether the control named `label` is off.
fn disabled(h: &Harness<'_, TerminalPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn typed_text_goes_out_with_its_line_ending_and_hex_exactly() {
    let bench = Bench::new(true);
    let mut h = bench.terminal();
    type_draft(&mut h, "AT+GMR");
    h.snapshot_options("uart_terminal", &sw_ui_testkit::snapshot_options());
    click(&mut h, "Send");
    assert_eq!(bench.device.uarts()[0].sent(), b"AT+GMR\n");
    assert!(h.query_by_label("Sent 7 B").is_some(), "the outcome shows");

    click(&mut h, "hex");
    assert!(disabled(&h, "Line ending"), "hex sends no line ending");
    assert!(disabled(&h, "Send"), "no hex bytes typed yet");
    type_draft(&mut h, "01 a0 ff");
    click(&mut h, "Send");
    assert_eq!(bench.device.uarts()[0].sent(), b"AT+GMR\n\x01\xa0\xff");
    assert_eq!(h.state().send_settings().encoding, sw_uart::send::Encoding::Hex, "kept for the tab");
}

#[test]
fn the_line_takes_what_the_port_offers_and_a_break_is_sent() {
    let bench = Bench::new(true);
    let mut h = bench.terminal();
    click(&mut h, "Mode");
    assert!(h.get_by_label("XON/XOFF").accesskit_node().is_disabled(), "the fake has no XON/XOFF");
    click(&mut h, "RTS/CTS");
    click(&mut h, "Apply");
    let set = bench.device.uarts()[0].config();
    assert_eq!(set.mode, Mode::HardwareFlowControl);
    assert_eq!(h.state().line_set(), Some(&set), "the panel keeps what the port took");
    assert!(disabled(&h, "No back-feed"), "the fake has no back-feed detector");

    click(&mut h, "Break");
    assert_eq!(bench.device.uarts()[0].breaks(), [Second::milli(250u16)]);
}

#[test]
fn a_break_the_port_refuses_shows_why() {
    let bench = Bench::new(true);
    let mut h = bench.terminal();
    pick(&mut h, "Mode", "high-Z");
    click(&mut h, "Apply");
    click(&mut h, "Break");
    assert!(bench.device.uarts()[0].breaks().is_empty());
    assert!(h.query_by_label_contains("No break").is_some(), "the refusal shows");
}

#[test]
fn without_a_device_nothing_can_be_sent() {
    let bench = Bench::new(false);
    let mut h = bench.terminal();
    type_draft(&mut h, "AT");
    assert!(h.query_by_label("No device connected.").is_some());
    assert!(disabled(&h, "Send"), "no port to send to");
    assert!(disabled(&h, "Break"), "no port to break");
    assert!(disabled(&h, "Apply"), "no port to set");
}

#[test]
fn received_text_shows_in_colour_and_a_query_of_the_cursor_is_answered() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    uart.receive(Second::milli(1u16), b"boot \x1b[32mok\x1b[0m\r\n");
    let mut h = bench.terminal();
    until(&mut h, "the first chunk shows", |h| screen(h).starts_with("boot ok"));
    h.snapshot_options("uart_receiving", &sw_ui_testkit::snapshot_options());

    uart.receive(Second::milli(2u16), b"\x1b[6n");
    until(&mut h, "the terminal answers where its cursor is", |_| uart.sent() == b"\x1b[2;1R");
    assert!(h.query_by_label("Receiving: 22 B").is_some(), "both chunks counted");
}

#[test]
fn a_setting_of_a_port_out_of_reach_shows_one_card_with_the_reason() {
    let bench = Bench::new(false);
    let mut h = bench.terminal();
    assert!(disabled(&h, "Mode"), "no port to set");
    h.get_by_label("Mode").hover();
    let why = "Off: The port cannot be reached";
    until(&mut h, "the reason", |h| h.query_all_by_label(why).next().is_some());
    h.run_steps(2);
    assert_eq!(h.query_all_by_label(why).count(), 1, "the row's card, not one of the box too");
}

#[test]
fn keys_typed_on_the_screen_reach_the_port_as_they_are_typed() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.terminal();
    h.event(Event::Text("x".to_owned()));
    h.run_steps(6);
    assert!(uart.sent().is_empty(), "the screen has no keyboard before a click");

    focus_screen(&mut h);
    for letter in ["l", "s"] {
        h.event(Event::Text(letter.to_owned()));
        h.step();
    }
    h.key_press(Key::Enter);
    until(&mut h, "the keys arrive in order, Enter as CR", |_| uart.sent() == b"ls\r");
    h.key_press(Key::ArrowUp);
    until(&mut h, "the arrow arrives as its escape code", |_| uart.sent() == b"ls\r\x1b[A");
    h.key_press_modifiers(Modifiers::CTRL, Key::C);
    until(&mut h, "Ctrl+C arrives", |_| uart.sent() == b"ls\r\x1b[A\x03");
    assert!(!says(&h, "from the screen"), "nothing was lost");
    assert_eq!(screen(&h), "", "the port echoes, not the app");
}

#[test]
fn the_line_field_still_sends_whole_lines_beside_the_keys() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.terminal();
    focus_screen(&mut h);
    h.event(Event::Text("a".to_owned()));
    until(&mut h, "the key arrives", |_| uart.sent() == b"a");
    type_draft(&mut h, "AT");
    assert_eq!(uart.sent(), b"a", "the field keeps its text until Send");
    click(&mut h, "Send");
    until(&mut h, "the line follows with its ending", |_| uart.sent() == b"aAT\n");
}

#[test]
fn keys_for_a_port_out_of_reach_say_why_they_were_not_sent() {
    let bench = Bench::new(false);
    let mut h = bench.terminal();
    focus_screen(&mut h);
    h.event(Event::Text("ls".to_owned()));
    let why = "2 B from the screen not sent: no device is connected as portwright0";
    until(&mut h, "the reason shows", |h| says(h, why));
    assert!(bench.device.uarts()[0].sent().is_empty());
}

#[test]
fn keys_a_full_port_refuses_say_so() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.terminal();
    focus_screen(&mut h);
    h.event(Event::Paste("a".repeat(sw_fake_device::SENT_MAX)));
    until(&mut h, "the paste fills the port", |_| uart.sent().len() == sw_fake_device::SENT_MAX);
    h.event(Event::Text("b".to_owned()));
    until(&mut h, "the refusal shows", |h| says(h, "Up to 1 B from the screen did not reach the port"));
}
