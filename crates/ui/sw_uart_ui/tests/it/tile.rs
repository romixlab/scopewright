//! The Terminal tile (UART-5) and what it keeps of a port (UART-6): opened from its list, by a control and from a saved
//! layout; away and back; its rate, its options and its search.

use super::{Bench, PORT, ROLE, says, screen, until};
use egui::{Event, Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_terminal_ask::{TerminalAsk, on_port};
use sw_uart::line::parse_baud;
use sw_uart_ui::{TerminalWidget, UartWidget};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use ve_widget::{Widget, WidgetInfo};
use ww_uart::Second;

/// The port in the tile's list.
const ROW: &str = "portwright uart[0]";

/// The shell in the tile's list.
const SHELL: &str = "Shell on this PC";

// The widget that stands for the tile of a shell: these tests start no program.
inventory::submit!(sw_terminal_ask::ShellTile {
    spawn: |_ctx| Ok(Box::new(UartWidget::new(String::new(), String::new())))
});

type Tile = Harness<'static, Box<dyn Widget>>;

impl Bench {
    /// `widget` in a tile, driven as the app's shell does it: started, asked for by the person where `ask` says so, its
    /// logic and its drawing in each frame, and replaced by what it names.
    fn tile(&self, widget: Box<dyn Widget>, ask: Option<TerminalAsk>) -> Tile {
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let commands = self.commands.clone();
        let mut cx = None;
        let ui = move |widget: &mut Box<dyn Widget>, ui: &mut egui::Ui| {
            let cx = cx.get_or_insert_with(|| {
                if let Some(ask) = &ask {
                    ask.send(ui.ctx());
                }
                let cx = sw_panels::context(commands.clone(), runtime.clone(), (ui.ctx().clone(), None));
                widget.init(&cx);
                cx
            });
            widget.logic(cx);
            widget.ui(ui, cx, egui::Id::unique("tile"));
            if let Some(mut other) = widget.replacement() {
                other.init(cx);
                *widget = other;
            }
        };
        let mut h = sw_ui_testkit::settled(vec2(900.0, 420.0), manual, ui, widget);
        h.run_steps(6);
        h
    }

    /// The tile of [PORT] as a control of the person opens it.
    fn asked_for(&self) -> Tile {
        let ask = TerminalAsk { role: ROLE.to_owned(), port: PORT.to_owned() };
        self.tile(port_tile(), Some(ask))
    }

    /// The text of the file that keeps the settings of each port.
    fn kept(&self) -> String {
        let file = sw_paths::Folders::under(self.root.path().to_owned()).terminals();
        std::fs::read_to_string(file).unwrap_or_default()
    }
}

/// The tile as the menu and the palette open it.
fn new_tile() -> Box<dyn Widget> {
    let info = inventory::iter::<WidgetInfo>.into_iter().find(|info| info.base_title == "Terminal");
    (info.expect("the menu lists it").spawn_fn)()
}

/// The tile of [PORT] as a saved layout has it.
fn port_tile() -> Box<dyn Widget> {
    Box::new(TerminalWidget::new(ROLE.to_owned(), PORT.to_owned()))
}

/// Clicks the one control named `label` and moves the pointer away, so no tooltip repeats its name.
fn click(h: &mut Tile, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
    h.event(Event::PointerGone);
    h.run_steps(2);
}

fn has<S>(h: &Harness<'_, S>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// Waits until the port is heard, and then for the frame that gives the screen the keyboard.
fn until_open(h: &mut Tile, bench: &Bench) {
    until(h, "the port is heard", |_| bench.device.uarts()[0].is_rx_open());
    h.run_steps(6);
}

fn type_text(h: &mut Tile, text: &str) {
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

#[test]
fn a_click_in_the_list_opens_the_port_and_typing_goes_to_it() {
    let bench = Bench::new(true);
    let mut h = bench.tile(new_tile(), None);
    until(&mut h, "both ports are listed", |h| has(h, ROW) && has(h, "portwright uart[1]"));
    click(&mut h, ROW);
    until_open(&mut h, &bench);
    assert_eq!(on_port(&**h.state()), Some((ROLE.to_owned(), PORT.to_owned())));
    type_text(&mut h, "ls");
    h.key_press(Key::Enter);
    until(&mut h, "the keys arrive without a click, Enter as CR", |_| {
        bench.device.uarts()[0].sent() == b"ls\r"
    });
}

#[test]
fn enter_opens_the_row_marked_and_a_shell_takes_the_place_of_the_tile() {
    let bench = Bench::new(true);
    let mut h = bench.tile(new_tile(), None);
    // of two ports none is meant, so the first row is marked
    until(&mut h, "the keyboard is on the shell", |h| {
        h.query_by_label(SHELL).is_some_and(|row| row.accesskit_node().is_focused())
    });
    h.key_press(Key::Enter);
    until(&mut h, "the shell's tile is there", |h| on_port(&**h.state()).is_none());
    assert!(bench.kept().contains("shell"), "the choice is kept: {}", bench.kept());
}

#[test]
fn a_device_that_is_not_connected_is_connected_from_the_list() {
    let bench = Bench::new(false);
    let mut h = bench.tile(new_tile(), None);
    until(&mut h, "the device is listed", |h| has(h, "portwright 0A1B"));
    click(&mut h, "portwright 0A1B");
    until(&mut h, "it lists its ports", |h| has(h, ROW));
    click(&mut h, ROW);
    until_open(&mut h, &bench);
    type_text(&mut h, "a");
    until(&mut h, "the key arrives", |_| bench.device.uarts()[0].sent() == b"a");
}

#[test]
fn a_saved_tile_connects_no_device_until_the_person_asks() {
    let bench = Bench::new(false);
    let mut h = bench.tile(port_tile(), None);
    until(&mut h, "it offers to connect", |h| has(h, "Connect"));
    h.run_steps(20);
    assert_eq!(bench.device.uarts()[0].rx_opens(), 0, "nothing was opened");
    click(&mut h, "Connect");
    until_open(&mut h, &bench);
}

#[test]
fn a_control_that_asks_for_the_port_connects_its_device() {
    let bench = Bench::new(false);
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    type_text(&mut h, "a");
    until(&mut h, "the keyboard is on it", |_| bench.device.uarts()[0].sent() == b"a");
}

#[test]
fn the_text_stays_while_the_device_is_away_and_the_port_goes_on_once_it_is_back() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    uart.receive(Second::milli(1u16), b"before\r\n");
    until(&mut h, "the text shows", |h| screen(h).contains("before"));
    let top = h.get_by_label("Terminal").rect().top();
    let opens = uart.rx_opens();

    bench.hub.unplug("usb:1209:0001:0A1B");
    until(&mut h, "one line says so", |h| says(h, "The device is away"));
    assert!(screen(&h).contains("before"), "the text stays");
    assert!((h.get_by_label("Terminal").rect().top() - top).abs() < 0.5, "the screen does not move");

    bench.hub.plug("portwright", "0A1B", bench.device.clone());
    until(&mut h, "the port is opened again by itself", |_| uart.rx_opens() > opens);
    uart.receive(Second::milli(2u16), b"after\r\n");
    until(&mut h, "it goes on under the text", |h| screen(h).contains("after"));
    assert!(screen(&h).contains("before"), "the text is still there");
    until(&mut h, "the line is gone", |h| !says(h, "The device is away"));
}

#[test]
fn another_rate_keeps_the_text_and_comes_back_after_a_restart() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    uart.receive(Second::milli(1u16), b"boot ok\r\n");
    until(&mut h, "the text shows", |h| screen(h).contains("boot ok"));

    let usual = parse_baud("9600").expect("a rate");
    click(&mut h, "Baud rate");
    click(&mut h, &usual.to_string());
    until(&mut h, "the port has the rate", |_| uart.config().baud_rate == usual);
    assert!(screen(&h).contains("boot ok"), "the text stays");

    let other = parse_baud("250000").expect("a rate");
    click(&mut h, "Baud rate");
    h.get_by_label("Other baud rate").focus();
    h.run_steps(2);
    h.get_by_label("Other baud rate").type_text("250000");
    h.run_steps(2);
    click(&mut h, "Set");
    until(&mut h, "the port has the typed rate", |_| uart.config().baud_rate == other);
    until(&mut h, "the rate is written", |_| bench.kept().contains("250000"));
    drop(h);

    let next = bench.restarted();
    assert_ne!(next.device.uarts()[0].config().baud_rate, other, "a dongle after its reset");
    let mut h = next.asked_for();
    until_open(&mut h, &next);
    assert_eq!(next.device.uarts()[0].config().baud_rate, other, "set before the port is heard");
}

#[test]
fn a_rate_the_port_cannot_take_is_off() {
    let bench = Bench::new(true);
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    click(&mut h, "Baud rate");
    let slow = parse_baud("300").expect("a rate").to_string();
    assert!(h.get_by_label(&slow).accesskit_node().is_disabled(), "the fake starts at 1,200 Bd");
}

#[test]
fn the_search_finds_in_the_text() {
    let bench = Bench::new(true);
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    bench.device.uarts()[0].receive(Second::milli(1u16), b"boot ok\r\nready\r\n");
    until(&mut h, "the text shows", |h| screen(h).contains("ready"));
    click(&mut h, "Options");
    click(&mut h, "Find");
    h.get_by_label("Search the terminal").type_text("ready");
    until(&mut h, "it is found", |h| says(h, "1 match") || says(h, "1 of 1"));
}

#[test]
fn the_options_change_what_enter_sends_and_show_what_is_typed() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    click(&mut h, "Options");
    click(&mut h, "Enter sends: CR LF");
    click(&mut h, "Show what is typed");
    h.key_press(Key::Escape);
    h.run_steps(4);
    // the first click may only close the menu
    click(&mut h, "Terminal");
    click(&mut h, "Terminal");
    type_text(&mut h, "at");
    h.key_press(Key::Enter);
    until(&mut h, "both bytes of the ending arrive", |_| uart.sent() == b"at\r\n");
    until(&mut h, "what was typed shows", |h| screen(h).starts_with("at"));
}

#[test]
fn a_paste_of_several_lines_is_sent_line_by_line_without_a_question() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    h.event(Event::Paste("one\ntwo\nthree\n".to_owned()));
    until(&mut h, "every line arrives, each ended by CR", |_| uart.sent() == b"one\rtwo\rthree\r");
}

fn is_recording<S>(h: &Harness<'_, S>) -> bool {
    h.get_by_label("Record").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

#[test]
fn record_records_the_port_and_the_terminal_goes_on() {
    let bench = Bench::new(true);
    let uart = &bench.device.uarts()[0];
    let mut h = bench.asked_for();
    until_open(&mut h, &bench);
    assert!(!is_recording(&h), "nothing records yet");
    click(&mut h, "Record");
    until(&mut h, "the switch is on", |h| is_recording(h));
    uart.receive(Second::milli(1u16), b"still here");
    until(&mut h, "the terminal goes on", |h| screen(h).contains("still here"));
    click(&mut h, "Record");
    until(&mut h, "it stopped", |h| !is_recording(h));
}
