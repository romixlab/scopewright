//! The bars over the screen: the line settings with Apply, and the text to send with Send and Break. Each option the
//! port can't take is shown disabled with the reason.

use crate::panel::{Ask, SendSettings};
use egui::{Button, ComboBox, Response, TextEdit, Ui, WidgetInfo, WidgetType};
use sw_uart::line;
use sw_uart::send::{self, Encoding, LineEnding};
use ve_theme::segments::{Segment, Segments};
use ve_theme::{Tip, UiExt as _};
use ww_si::Bytes;
use ww_uart::{CapabilitiesOwned, DataBits, Mode, Parity, StopBits, UartConfig};

/// Width of a combo box, in points.
const COMBO_WIDTH: f32 = 72.0;
/// Width of the text to send, in points.
const DRAFT_WIDTH: f32 = 320.0;

/// The data widths the form lists.
const DATA: [DataBits; 5] = [DataBits::Five, DataBits::Six, DataBits::Seven, DataBits::Eight, DataBits::Nine];
/// The parities the form lists.
const PARITIES: [Parity; 3] = [Parity::None, Parity::Odd, Parity::Even];
/// The stop bits the form lists.
const STOPS: [StopBits; 2] = [StopBits::Stop1, StopBits::Stop2];
/// The modes the form lists.
const MODES: [Mode; 5] = [
    Mode::Asynchronous,
    Mode::HardwareFlowControl,
    Mode::SoftwareFlowControl,
    Mode::HighZ,
    Mode::Test,
];

/// Names the control `response` `name` for screen readers and tests.
fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// What the line bar needs besides the form.
pub(crate) struct Line<'a> {
    /// What the port can do; `None` while it can't be reached.
    pub capabilities: Option<&'a CapabilitiesOwned>,
    /// The settings it took last in this session.
    pub set: Option<&'a UartConfig>,
    /// Whether a request of the person waits for its answer.
    pub waiting: bool,
}

/// The line settings `config` and Apply.
pub(crate) fn line(ui: &mut Ui, config: &mut UartConfig, line: &Line<'_>, asks: &mut Vec<Ask>) {
    ui.horizontal_wrapped(|ui| {
        let why = line.capabilities.is_none().then_some("The port cannot be reached");
        let settings = ui.add_enabled_ui(why.is_none(), |ui| {
            baud(ui, config, line.capabilities);
            frame(ui, config);
            mode(ui, config, line.capabilities);
            level(ui, config, line.capabilities);
            back_feed(ui, config, line.capabilities);
        });
        if why.is_some() {
            Tip::default().off_because(why).show(settings.response);
        }
        if apply_button(ui, config, line).clicked() {
            asks.push(Ask::Apply);
        }
    });
}

/// A combo box named `label` under the caption `caption`, showing `selected`, about `about`.
fn combo(ui: &mut Ui, (caption, label): (&str, &str), selected: String, about: &str, options: impl FnOnce(&mut Ui)) {
    let caption = ui.muted_label(caption);
    let combo = ComboBox::from_id_salt(("uart", label))
        .width(COMBO_WIDTH)
        .selected_text(selected)
        .show_ui(ui, options)
        .response;
    name(&combo, WidgetType::ComboBox, label);
    // off, the row around it says why: one card
    if ui.is_enabled() {
        Tip::new(label).text(about).show(caption);
        Tip::new(label).text(about).show(combo);
    }
}

/// An option of a combo box: `value` shown as `text`, disabled with the reason `unavailable`.
fn choice<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, text: &str, unavailable: Option<&str>) {
    let option = ui.add_enabled_ui(unavailable.is_none(), |ui| ui.selectable_value(current, value, text));
    if unavailable.is_some() {
        Tip::new(text).off_because(unavailable).show(option.inner);
    }
}

fn baud(ui: &mut Ui, config: &mut UartConfig, capabilities: Option<&CapabilitiesOwned>) {
    let about = "Baud rate: symbols per second on the line, the same at both ends";
    combo(ui, ("rate", "Baud rate"), config.baud_rate.to_string(), about, |ui| {
        for rate in line::BAUD_RATES {
            let why = capabilities.and_then(|capabilities| line::baud_unavailable(&rate, capabilities));
            let text = rate.to_string();
            choice(ui, &mut config.baud_rate, rate, &text, why.as_deref());
        }
    });
}

/// Data bits, parity and stop bits.
fn frame(ui: &mut Ui, config: &mut UartConfig) {
    let bits = |data| line::data(data).map_or_else(|| "?".to_owned(), |bits| bits.get().to_string());
    combo(ui, ("data", "Data bits"), bits(config.data_bits), "Data bits per character", |ui| {
        for data in DATA {
            choice(ui, &mut config.data_bits, data, &bits(data), None);
        }
    });
    combo(
        ui,
        ("parity", "Parity"),
        parity_name(config.parity).to_owned(),
        "The parity bit after the data, or none",
        |ui| {
            for parity in PARITIES {
                choice(ui, &mut config.parity, parity, parity_name(parity), None);
            }
        },
    );
    let stop = |stop| line::stop(stop).get().to_string();
    combo(ui, ("stop", "Stop bits"), stop(config.stop_bits), "Stop bits after each character", |ui| {
        for each in STOPS {
            choice(ui, &mut config.stop_bits, each, &stop(each), None);
        }
    });
}

fn parity_name(parity: Parity) -> &'static str {
    match parity {
        Parity::None => "none",
        Parity::Odd => "odd",
        Parity::Even => "even",
        Parity::Unknown(_) => "unknown",
    }
}

fn mode(ui: &mut Ui, config: &mut UartConfig, capabilities: Option<&CapabilitiesOwned>) {
    let about = "Flow control, or the pins released (high-Z) or set by hand (pin test)";
    combo(ui, ("mode", "Mode"), line::mode_name(config.mode).to_owned(), about, |ui| {
        for mode in MODES {
            let why = capabilities.and_then(|capabilities| line::mode_unavailable(mode, capabilities));
            choice(ui, &mut config.mode, mode, line::mode_name(mode), why);
        }
    });
}

fn level(ui: &mut Ui, config: &mut UartConfig, capabilities: Option<&CapabilitiesOwned>) {
    let levels = capabilities.map(line::io_levels).unwrap_or_default();
    let shown = config.io_level.map_or_else(|| "port's own".to_owned(), |level| level.to_string());
    let own = "The port has no level translators: its pins run at its own level";
    let why = levels.is_empty().then_some(own);
    let region = ui.add_enabled_ui(why.is_none(), |ui| {
        combo(ui, ("level", "IO level"), shown, "The voltage of the port's pins", |ui| {
            choice(ui, &mut config.io_level, None, "port's own", None);
            for level in levels {
                choice(ui, &mut config.io_level, Some(level), &level.to_string(), None);
            }
        });
    });
    if ui.is_enabled() && why.is_some() {
        Tip::new("IO level").off_because(why).show(region.response);
    }
}

fn back_feed(ui: &mut Ui, config: &mut UartConfig, capabilities: Option<&CapabilitiesOwned>) {
    let why = capabilities.and_then(line::back_feed_unavailable);
    let check = ui.add_enabled(why.is_none(), egui::Checkbox::new(&mut config.prevent_back_feed, "No back-feed"));
    let about = "Hold TX low while the other side is unpowered, so the port doesn't feed it through its pins";
    if ui.is_enabled() {
        Tip::new("No back-feed").text(about).off_because(why).show(check);
    }
}

/// Apply, usable when the port is reached, nothing waits and it can take every setting.
fn apply_button(ui: &mut Ui, config: &UartConfig, line: &Line<'_>) -> Response {
    let refused = line.capabilities.map(|capabilities| line::unsupported(config, capabilities));
    let set = line.set == Some(config);
    let why = match (&refused, line.waiting) {
        (None, _) => Some("The port cannot be reached".to_owned()),
        (Some(_), true) => Some("A request to the port waits for its answer".to_owned()),
        (Some(why), false) if !why.is_empty() => Some(format!("The port can't take these settings: {}", why.join("; "))),
        (Some(_), false) => None,
    };
    let about = if set {
        "Set these settings on the port again"
    } else {
        "Set these settings on the port"
    };
    let apply = ui.add_enabled(why.is_none(), Button::new("Apply"));
    Tip::new("Apply").text(about).off_because(why).show(apply)
}

/// What the send bar needs besides the text.
pub(crate) struct Send {
    /// Whether the port is reached.
    pub up: bool,
    /// Whether a request of the person waits for its answer.
    pub waiting: bool,
}

/// The text to send, how it is sent, Send and Break.
pub(crate) fn send(ui: &mut Ui, (draft, settings): (&mut String, &mut SendSettings), bar: &Send, asks: &mut Vec<Ask>) {
    ui.horizontal(|ui| {
        let edit = ui.add(TextEdit::singleline(draft).desired_width(DRAFT_WIDTH).hint_text(hint(settings.encoding)));
        name(&edit, WidgetType::TextEdit, "Text to send");
        let entered = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        Tip::new("Text to send").key("Enter").text("What Send puts on the port").show(edit);
        written(ui, settings);
        let (can_send, can_break) = (send_segment((draft, settings), bar), break_segment(bar));
        let out = Segments::new("uart.send").actions([(Act::Send, can_send), (Act::Break, can_break)]).show(ui);
        let ready = out.segment(&Act::Send).is_some_and(Response::enabled);
        if out.picked == Some(Act::Send) || (entered && ready) {
            asks.push(Ask::Send);
        }
        if out.picked == Some(Act::Break) {
            asks.push(Ask::Break);
        }
    });
}

/// What the send bar does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Sends the text.
    Send,
    /// Holds the line low.
    Break,
}

/// Why nothing goes to the port now; none while it takes requests.
fn busy(bar: &Send) -> Option<String> {
    let why = match (bar.up, bar.waiting) {
        (false, _) => "The port cannot be reached",
        (true, true) => "A request to the port waits for its answer",
        (true, false) => return None,
    };
    Some(why.to_owned())
}

/// Send, usable when the port is reached, nothing waits and the text gives bytes; Enter in the text clicks it.
fn send_segment((draft, settings): (&str, &SendSettings), bar: &Send) -> Segment {
    let encoded = send::encode(draft, settings.encoding, settings.ending);
    let (tip, empty) = match &encoded {
        Err(why) => (String::new(), Some(format!("Nothing to send: {why}"))),
        Ok(bytes) if bytes.is_empty() => (String::new(), Some("Nothing to send".to_owned())),
        Ok(bytes) => (format!("Send these {} on the port", length(bytes)), None),
    };
    Segment::text("Send", tip).off_because(busy(bar).or(empty))
}

fn break_segment(bar: &Send) -> Segment {
    let length = crate::panel::break_length();
    let about = format!("Hold TX low for {length}: a break, which resets many devices");
    Segment::text("Break", about).off_because(busy(bar))
}

/// The length of `bytes`, typed.
fn length(bytes: &[u8]) -> Bytes<u32> {
    Bytes::new(u32::try_from(bytes.len()).expect("encode keeps a send within SEND_MAX"))
}

fn hint(encoding: Encoding) -> &'static str {
    match encoding {
        Encoding::Text => "text",
        Encoding::Hex => "hex bytes: 01 a0 ff",
    }
}

/// A segment of how the text is sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    /// The text as these bytes.
    As(Encoding),
    /// What ends it.
    Ending,
}

/// How the text becomes bytes, and what ends it.
fn written(ui: &mut Ui, settings: &mut SendSettings) {
    let about = "Send the text as UTF-8, or the bytes written in hex";
    Tip::new("Send as").text(about).show(ui.muted_label("as"));
    let encodings = [
        (Written::As(Encoding::Text), Segment::text("text", "Send the text as UTF-8")),
        (Written::As(Encoding::Hex), Segment::text("hex", "Send the bytes written in hex")),
    ];
    let hex = settings.encoding == Encoding::Hex;
    let ending = Segment::text(settings.ending.name(), "What is sent after the text")
        .named("Line ending")
        .off_because(hex.then_some("Hex sends exactly the bytes written, with no line ending"));
    let out = Segments::new("uart.written")
        .choice(&Written::As(settings.encoding), encodings)
        .menus([(Written::Ending, ending)])
        .show(ui);
    if let Some(Written::As(encoding)) = out.picked {
        settings.encoding = encoding;
    }
    if let Some(button) = out.segment(&Written::Ending) {
        egui::Popup::menu(button).show(|ui| {
            for ending in LineEnding::ALL {
                choice(ui, &mut settings.ending, ending, ending.name(), None);
            }
        });
    }
}
