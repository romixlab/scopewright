//! The bars over the screen: the line settings with Apply, and the text to send with Send and Break. Each option the
//! port can't take is shown disabled with the reason.

use crate::panel::{Ask, SendSettings, Waiting};
use egui::{Button, ComboBox, Response, TextEdit, Ui, WidgetInfo, WidgetType};
use sw_uart::line;
use sw_uart::send::{self, Encoding, LineEnding};
use ve_theme::UiExt as _;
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
    pub waiting: Option<Waiting>,
}

/// The line settings `config` and Apply.
pub(crate) fn line(ui: &mut Ui, config: &mut UartConfig, line: &Line<'_>, asks: &mut Vec<Ask>) {
    ui.horizontal_wrapped(|ui| {
        let reach = line.capabilities.is_some();
        ui.add_enabled_ui(reach, |ui| {
            baud(ui, config, line.capabilities);
            frame(ui, config);
            mode(ui, config, line.capabilities);
            level(ui, config, line.capabilities);
            back_feed(ui, config, line.capabilities);
        })
        .response
        .on_disabled_hover_text("The port cannot be reached");
        if apply_button(ui, config, line).clicked() {
            asks.push(Ask::Apply);
        }
    });
}

/// A combo box named `label` under the caption `caption`, showing `selected`, about `about`.
fn combo(ui: &mut Ui, (caption, label): (&str, &str), selected: String, about: &str, options: impl FnOnce(&mut Ui)) {
    ui.muted_label(caption).on_hover_text(about);
    let combo = ComboBox::from_id_salt(("uart", label))
        .width(COMBO_WIDTH)
        .selected_text(selected)
        .show_ui(ui, options)
        .response;
    name(&combo, WidgetType::ComboBox, label);
    combo.on_hover_text(about);
}

/// An option of a combo box: `value` shown as `text`, disabled with the reason `unavailable`.
fn choice<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, text: &str, unavailable: Option<&str>) {
    let response = ui.add_enabled_ui(unavailable.is_none(), |ui| ui.selectable_value(current, value, text)).inner;
    if let Some(why) = unavailable {
        response.on_disabled_hover_text(format!("Not offered: {why}"));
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
    let enabled = !levels.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        combo(ui, ("level", "IO level"), shown, "The voltage of the port's pins", |ui| {
            choice(ui, &mut config.io_level, None, "port's own", None);
            for level in levels {
                choice(ui, &mut config.io_level, Some(level), &level.to_string(), None);
            }
        });
    })
    .response
    .on_disabled_hover_text("The port has no level translators: its pins run at its own level");
}

fn back_feed(ui: &mut Ui, config: &mut UartConfig, capabilities: Option<&CapabilitiesOwned>) {
    let why = capabilities.and_then(line::back_feed_unavailable);
    let check = ui.add_enabled(why.is_none(), egui::Checkbox::new(&mut config.prevent_back_feed, "No back-feed"));
    let about = "Hold TX low while the other side is unpowered, so the port doesn't feed it through its pins";
    match why {
        Some(why) => check.on_disabled_hover_text(format!("Not offered: {why}")),
        None => check.on_hover_text(about),
    };
}

/// Apply, usable when the port is reached, nothing waits and it can take every setting.
fn apply_button(ui: &mut Ui, config: &UartConfig, line: &Line<'_>) -> Response {
    let refused = line.capabilities.map(|capabilities| line::unsupported(config, capabilities));
    let set = line.set == Some(config);
    let ok = refused.as_ref().is_some_and(Vec::is_empty) && line.waiting.is_none();
    let apply = ui.add_enabled(ok, Button::new("Apply"));
    match (&refused, line.waiting) {
        (None, _) => apply.on_disabled_hover_text("The port cannot be reached"),
        (Some(_), Some(_)) => apply.on_disabled_hover_text("A request to the port waits for its answer"),
        (Some(why), None) if !why.is_empty() => {
            apply.on_disabled_hover_text(format!("The port can't take these settings: {}", why.join("; ")))
        }
        (Some(_), None) if set => apply.on_hover_text("Set these settings on the port again"),
        (Some(_), None) => apply.on_hover_text("Set these settings on the port"),
    }
}

/// What the send bar needs besides the text.
pub(crate) struct Send {
    /// Whether the port is reached.
    pub up: bool,
    pub waiting: Option<Waiting>,
}

/// The text to send, how it is sent, Send and Break.
pub(crate) fn send(ui: &mut Ui, (draft, settings): (&mut String, &mut SendSettings), bar: &Send, asks: &mut Vec<Ask>) {
    ui.horizontal(|ui| {
        let edit = ui.add(TextEdit::singleline(draft).desired_width(DRAFT_WIDTH).hint_text(hint(settings.encoding)));
        name(&edit, WidgetType::TextEdit, "Text to send");
        let entered = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        edit.on_hover_text("What to send: Enter or Send sends it");
        encoding(ui, &mut settings.encoding);
        ending(ui, settings);
        let button = send_button(ui, (draft, settings), bar);
        if button.clicked() || (entered && button.enabled()) {
            asks.push(Ask::Send);
        }
        if break_button(ui, bar).clicked() {
            asks.push(Ask::Break);
        }
    });
}

/// Send, usable when the port is reached, nothing waits and the text gives bytes; Enter in the text clicks it.
fn send_button(ui: &mut Ui, (draft, settings): (&str, &SendSettings), bar: &Send) -> Response {
    let encoded = send::encode(draft, settings.encoding, settings.ending);
    let ready = bar.up && bar.waiting.is_none() && encoded.as_ref().is_ok_and(|bytes| !bytes.is_empty());
    let button = ui.add_enabled(ready, Button::new("Send"));
    match (&encoded, bar.up, bar.waiting) {
        (_, false, _) => button.on_disabled_hover_text("The port cannot be reached"),
        (_, true, Some(_)) => button.on_disabled_hover_text("A request to the port waits for its answer"),
        (Err(why), true, None) => button.on_disabled_hover_text(format!("Nothing to send: {why}")),
        (Ok(bytes), true, None) if bytes.is_empty() => button.on_disabled_hover_text("Nothing to send"),
        (Ok(bytes), true, None) => button.on_hover_text(format!("Send these {} on the port", length(bytes))),
    }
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

fn encoding(ui: &mut Ui, encoding: &mut Encoding) {
    let names = |encoding| match encoding {
        Encoding::Text => "text",
        Encoding::Hex => "hex",
    };
    combo(
        ui,
        ("as", "Encoding"),
        names(*encoding).to_owned(),
        "Send the text as UTF-8, or the bytes written in hex",
        |ui| {
            for each in [Encoding::Text, Encoding::Hex] {
                choice(ui, encoding, each, names(each), None);
            }
        },
    );
}

fn ending(ui: &mut Ui, settings: &mut SendSettings) {
    let text = settings.encoding == Encoding::Text;
    ui.add_enabled_ui(text, |ui| {
        let about = "What is sent after the text";
        combo(ui, ("end", "Line ending"), settings.ending.name().to_owned(), about, |ui| {
            for ending in LineEnding::ALL {
                choice(ui, &mut settings.ending, ending, ending.name(), None);
            }
        });
    })
    .response
    .on_disabled_hover_text("Hex sends exactly the bytes written, with no line ending");
}

fn break_button(ui: &mut Ui, bar: &Send) -> Response {
    let length = crate::panel::break_length();
    let button = ui.add_enabled(bar.up && bar.waiting.is_none(), Button::new("Break"));
    name(&button, WidgetType::Button, "Break");
    match (bar.up, bar.waiting) {
        (false, _) => button.on_disabled_hover_text("The port cannot be reached"),
        (true, Some(_)) => button.on_disabled_hover_text("A request to the port waits for its answer"),
        (true, None) => button.on_hover_text(format!("Hold TX low for {length}: a break, which resets many devices")),
    }
}
