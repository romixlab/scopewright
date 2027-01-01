//! The head of a terminal on a port, in one row: the baud rate, Record, the options, and what is to say of the port. It
//! takes the same room in every state, so the screen under it stays where it is.

use crate::panel::Status;
use egui::{Checkbox, DragValue, Label, Popup, PopupCloseBehavior, RichText, Role, TextEdit, Ui, WidgetInfo};
use sw_uart::kept::Options;
use sw_uart::line::{self, parse_baud};
use sw_uart::send::LineEnding;
use ve_theme::segments::{Segment, Segments};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Millis;
use ww_uart::{CapabilitiesOwned, UartConfig};

/// The height of the row, in points: that of the other tools' bars.
const HEAD_PX: f32 = 24.0;

/// The room of a choice in the options, in points: none of them folds into a menu of its own.
const CHOICE_PX: f32 = 480.0;

/// The width of the field for a rate, in points.
const RATE_PX: f32 = 96.0;

/// The longest rest after a line.
const DELAY_MAX: Millis<u32> = Millis::new(10_000);

/// What the head shows.
pub(crate) struct Shown<'a> {
    /// The line settings, `None` before they are known.
    pub(crate) line: Option<&'a UartConfig>,
    /// What the port can do; `None` while it is away.
    pub(crate) capabilities: Option<&'a CapabilitiesOwned>,
    /// Why nothing can be asked of the port now.
    pub(crate) off: Option<String>,
    pub(crate) options: Options,
    /// Whether the port is recorded, and why that cannot be switched now.
    pub(crate) recording: (bool, Option<String>),
    /// Whether the device is there and only not connected.
    pub(crate) can_connect: bool,
    /// Whether text is selected on the screen.
    pub(crate) has_selection: bool,
    pub(crate) status: Option<Status>,
}

/// What the person asked of the head.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    /// Sets these line settings.
    Line(UartConfig),
    /// Sends and shows as these say.
    Options(Options),
    /// Starts or stops the recording of the port.
    Record,
    Connect,
    Break,
    Copy,
    Paste,
    Find,
    /// Back to the list of ports.
    Ports,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Baud,
    Record,
    Options,
}

/// Draws the head; `typed` is the rate in the field. What the person asked for.
pub(crate) fn ui(ui: &mut Ui, shown: &Shown<'_>, typed: &mut String) -> Vec<Ask> {
    let mut asks = Vec::new();
    ui.horizontal(|ui| {
        let space = Tokens::of_ui(ui).space;
        ui.spacing_mut().item_spacing.x = space.s + space.xs;
        let (is_recorded, record_off) = &shown.recording;
        let short = shown.line.map(line::short);
        let rate = shown.line.map_or_else(|| "baud".to_owned(), |line| line.baud_rate.to_string());
        let baud = Segment::text(
            rate,
            short.map_or_else(String::new, |short| format!("The line: {short}. Choose or type another rate; the text stays")),
        )
        .named("Baud rate")
        .off_because(shown.off.clone());
        let record = if *is_recorded {
            Segment::text("Record", "Stops recording this port. The terminal goes on")
        } else {
            Segment::text("Record", "Records what the port receives to the timeline. The terminal goes on beside it")
        };
        let out = Segments::new("uart.head")
            .menus([(Part::Baud, baud)])
            .toggles([(Part::Record, record.off_because(record_off.clone()), *is_recorded)])
            .menus([(
                Part::Options,
                Segment::text("Options", "The other line settings, what Enter sends, how the text shows, copy, paste and find"),
            )])
            .in_bar(HEAD_PX)
            .show(ui);
        if out.picked == Some(Part::Record) {
            asks.push(Ask::Record);
        }
        if let Some(button) = out.segment(&Part::Baud) {
            Popup::menu(button)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| asks.extend(rates(ui, shown, typed)));
        }
        if let Some(button) = out.segment(&Part::Options) {
            Popup::menu(button)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| options(ui, shown, &mut asks));
        }
        if shown.can_connect && ui.add(ActionButton::new("Connect", "Connects the device of this port again")).clicked() {
            asks.push(Ask::Connect);
        }
        if let Some(status) = &shown.status {
            said(ui, status);
        }
    });
    asks
}

/// The line of `status`, cut to the row; the tooltip has it whole.
fn said(ui: &mut Ui, status: &Status) {
    let tokens = ui.tokens();
    let ink = if status.tone == Tone::Neutral {
        tokens.colors.text_muted
    } else {
        status.tone.ink(&tokens)
    };
    let text = status.text.as_str();
    let label = ui.add(Label::new(RichText::new(text).color(ink)).truncate().show_tooltip_when_elided(false));
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    Tip::new("The port").text(text).show(label);
}

/// The usual rates and a field for any other.
fn rates(ui: &mut Ui, shown: &Shown<'_>, typed: &mut String) -> Option<Ask> {
    let config = shown.line?;
    let mut chosen = None;
    for rate in line::BAUD_RATES {
        let why = shown.capabilities.and_then(|capabilities| line::baud_unavailable(&rate, capabilities));
        let text = rate.to_string();
        let option = ui.add_enabled(why.is_none(), egui::Button::selectable(rate == config.baud_rate, text.as_str()));
        let option = Tip::new(text).text("Sets this rate at once; the text shown stays").off_because(why).show(option);
        if option.clicked() {
            chosen = Some(rate);
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        let field = ui.add(TextEdit::singleline(typed).desired_width(RATE_PX).hint_text("other rate"));
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Other baud rate"));
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        Tip::new("Other baud rate")
            .key("Enter")
            .text("Any whole number of baud, such as 250000")
            .show(field);
        let rate = parse_baud(typed).and_then(|rate| {
            let why = shown.capabilities.and_then(|capabilities| line::baud_unavailable(&rate, capabilities));
            why.map_or(Ok(rate), Err)
        });
        let set = ActionButton::new("Set", "Sets this rate at once; the text shown stays").disabled_because(rate.as_ref().err().cloned());
        if (ui.add(set).clicked() || entered)
            && let Ok(rate) = rate
        {
            chosen = Some(rate);
        }
    });
    let chosen = chosen?;
    typed.clear();
    ui.close();
    Some(Ask::Line(UartConfig { baud_rate: chosen, ..config.clone() }))
}

/// The menu of the options.
fn options(ui: &mut Ui, shown: &Shown<'_>, asks: &mut Vec<Ask>) {
    if let Some(config) = shown.line {
        asks.extend(line_settings(ui, config, shown));
        ui.separator();
    }
    asks.extend(shows(ui, shown.options));
    ui.separator();
    acts(ui, shown, asks);
}

/// One of `all` as segments under the name `name`: each with its text and why it is off. The one chosen.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    (name, about): (&str, &str),
    now: T,
    all: &[(T, String, Option<String>)],
    off: Option<&str>,
) -> Option<T> {
    let mut picked = None;
    ui.horizontal(|ui| {
        Tip::new(name).text(about).show(ui.muted_label(name));
        let segments = all.iter().enumerate().map(|(at, (_, text, why))| {
            let why = off.map(str::to_owned).or_else(|| why.clone());
            (at, Segment::text(text.as_str(), about).named(format!("{name}: {text}")).off_because(why))
        });
        let at = all.iter().position(|(value, ..)| *value == now).unwrap_or(usize::MAX);
        let out = Segments::new(("uart.options", name)).choice(&at, segments).room(CHOICE_PX).show(ui);
        picked = out.picked.and_then(|at| all.get(at)).map(|(value, ..)| *value);
    });
    picked.filter(|picked| *picked != now)
}

/// The line settings but the rate; each click sets the line at once.
fn line_settings(ui: &mut Ui, config: &UartConfig, shown: &Shown<'_>) -> Option<Ask> {
    let (off, capabilities) = (shown.off.as_deref(), shown.capabilities);
    let mut set = config.clone();
    let data = line::DATA_BITS.map(|bits| (bits, line::data_name(bits), None));
    if let Some(bits) = choice(ui, ("Data bits", "The data bits of each character"), config.data_bits, &data, off) {
        set.data_bits = bits;
    }
    let parity = line::PARITIES.map(|parity| (parity, line::parity_name(parity).to_owned(), None));
    if let Some(parity) = choice(ui, ("Parity", "The parity bit after the data, or none"), config.parity, &parity, off) {
        set.parity = parity;
    }
    let stop = line::STOP_BITS.map(|bits| (bits, line::stop_name(bits), None));
    if let Some(bits) = choice(ui, ("Stop bits", "The stop bits after each character"), config.stop_bits, &stop, off) {
        set.stop_bits = bits;
    }
    let mode = line::MODES.map(|mode| {
        let why = capabilities.and_then(|capabilities| line::mode_unavailable(mode, capabilities)).map(str::to_owned);
        (mode, line::mode_name(mode).to_owned(), why)
    });
    if let Some(mode) = choice(ui, ("Mode", "Flow control, or the pins released or set by hand"), config.mode, &mode, off) {
        set.mode = mode;
    }
    level(ui, config, &mut set, shown);
    (set != *config).then_some(Ask::Line(set))
}

/// The level of the port's pins, and whether TX may feed an unpowered device.
fn level(ui: &mut Ui, config: &UartConfig, set: &mut UartConfig, shown: &Shown<'_>) {
    let (off, capabilities) = (shown.off.as_deref(), shown.capabilities);
    let levels = capabilities.map(line::io_levels).unwrap_or_default();
    let own = "The port has no level translators: its pins run at its own level";
    let level_off = off.or_else(|| levels.is_empty().then_some(own));
    let mut all = vec![(None, "port's own".to_owned(), None)];
    all.extend(levels.into_iter().map(|level| (Some(level), level.to_string(), None)));
    if let Some(level) = choice(ui, ("IO level", "The voltage of the port's pins"), config.io_level, &all, level_off) {
        set.io_level = level;
    }
    let why = off.or_else(|| capabilities.and_then(line::back_feed_unavailable));
    let check = ui.add_enabled(why.is_none(), Checkbox::new(&mut set.prevent_back_feed, "No back-feed"));
    let about = "Holds TX low while the other side is unpowered, so the port does not feed it through its pins";
    Tip::new("No back-feed").text(about).off_because(why).show(check);
}

/// How the terminal sends and shows.
fn shows(ui: &mut Ui, now: Options) -> Option<Ask> {
    let mut options = now;
    let endings = LineEnding::ALL.map(|ending| (ending, ending.name().to_owned(), None));
    let about = "What Enter sends, and what ends each line of a paste";
    if let Some(ending) = choice(ui, ("Enter sends", about), now.ending, &endings, None) {
        options.ending = ending;
    }
    ui.horizontal(|ui| {
        let mut rest = options.line_delay.get();
        let label = ui.muted_label("Wait after each line");
        let drag = ui.add(DragValue::new(&mut rest).range(0..=DELAY_MAX.get()).suffix(" ms"));
        drag.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, "Wait after each line"));
        let about = "For a device that loses the start of the next line of a paste. 0 ms sends at the pace of the port";
        Tip::new("Wait after each line").text(about).show(label);
        Tip::new("Wait after each line").text(about).show(drag);
        options.line_delay = Millis::new(rest);
    });
    let hex_off = options.hex.then_some("Bytes show as hex: only what the port receives is written then");
    let echo = ui.add_enabled(hex_off.is_none(), Checkbox::new(&mut options.echo, "Show what is typed"));
    let about = "Local echo, for a device that does not send back what it gets";
    Tip::new("Show what is typed").text(about).off_because(hex_off).show(echo);
    let stamps = ui.checkbox(&mut options.stamps, "Time before each line");
    Tip::new("Time before each line")
        .text("The time of the timeline at which its first byte came, from now on")
        .show(stamps);
    let hex = ui.checkbox(&mut options.hex, "Bytes as hex");
    Tip::new("Bytes as hex")
        .text("Writes each byte received as two hex digits, 16 in a row, from now on")
        .show(hex);
    (options != now).then_some(Ask::Options(options))
}

/// What the menu does once.
fn acts(ui: &mut Ui, shown: &Shown<'_>, asks: &mut Vec<Ask>) {
    let copy_off = (!shown.has_selection).then(|| "Nothing is selected: drag over the text".to_owned());
    let long = crate::panel::break_length();
    let acts = [
        (Ask::Copy, "Copy", "Ctrl+Shift+C", "Copies the text selected".to_owned(), copy_off),
        (
            Ask::Paste,
            "Paste",
            "Ctrl+Shift+V",
            "Sends the text of the clipboard, line by line".to_owned(),
            shown.off.clone(),
        ),
        (
            Ask::Find,
            "Find",
            "Ctrl+Shift+F",
            "Finds in the text shown, also what scrolled away".to_owned(),
            None,
        ),
        (
            Ask::Break,
            "Send a break",
            "",
            format!("Holds TX low for {long}, which resets many devices"),
            shown.off.clone(),
        ),
        (
            Ask::Ports,
            "Other ports…",
            "",
            "Closes this port and lists everything a terminal can open".to_owned(),
            None,
        ),
    ];
    for (ask, name, key, about, off) in acts {
        let button = ui.add_enabled(off.is_none(), egui::Button::new(name));
        if Tip::new(name).key(key).text(about).off_because(off).show(button).clicked() {
            asks.push(ask);
            ui.close();
        }
    }
}
