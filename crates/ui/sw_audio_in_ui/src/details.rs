//! What an engineer asks of a sound card: block, clock, counters, formats tried, driver and ids.
//!
//! Each row has its name in a column of its own, its meaning in the tooltip. What only a recording tells says so until
//! one ran; after it, the rows keep what the last recording told.

mod graph;

use crate::look::{self, mono, toned};
use crate::numbers;
use crate::view::View;
use egui::{Align, Button, CollapsingHeader, Grid, Layout, Popup, Response, RichText, Ui, WidgetType, vec2};
use eventfull_audio_in::{ClockFitted, ClockOwned, ClockReadingOwned, CountersOwned, EndpointOwned, Period, TRUSTED_PPM};
use exact_units::Nanos;
use sw_audio_in::place::{Listed, Place};
use sw_audio_in::{Act, Card, words};
use sw_record_ui::Input;
use ve_dash::Readout;
use ve_theme::props::{Segmented, TextField};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// A row's name and what its tooltip says.
type Named = (&'static str, &'static str);

const BLOCK: Named = ("Block", "How much sound the device hands over at once: shorter is less delay and more work");
const BLOCK_LENGTHS: Named = ("Block lengths", "What the device suggests, and the shortest it takes");
const DATA_LOST: Named = ("Data lost", "Samples that never reached the recording, and in how many places they are missing");
const CLOCK: Named = (
    "Clock",
    "How far the device's clock runs from its rate, in parts per million, measured against this computer's",
);
const TRUE_RATE: Named = ("True rate", "Samples a second by this computer's clock");
const RESIDUAL: Named = ("Residual", "How far the blocks lie from the measured clock, rms");
const BUFFER: Named = ("Buffer", "The device's buffer: samples and time it holds, and how full it was at the last block");
const POSITION: Named = ("Position", "The device's own count of samples, and where it began to count");
const THREAD: Named = (
    "Thread",
    "Whether the system runs the recording ahead of other programs, and through which of its interfaces",
);
const COUNTERS: Named = (
    "Counters",
    "What the device and this computer counted while it recorded; all are 0 in a clean recording",
);
const TRIED: Named = ("Tried", "The device was asked each rate and bits; these it took");
const CHANNELS: Named = ("Channels", "The channels' names, from the driver");
const EFFECTS: Named = (
    "Effects",
    "Processing the system puts on this input. A recording goes past it where the device is held alone",
);
const SHARES_CLOCK: Named = ("Shares clock", "The device's other inputs and outputs: all run at one rate");
const QUIRKS: Named = ("Known quirks", "What earlier checks found about this device and driver");
const HELD_BY: Named = ("Held by", "The program that keeps the device for itself; it lets go when a recording asks");
const CLOCK_SOURCE: Named = ("Clock source", "What the device takes its clock from, and whether it follows it");
const DRIVER: Named = ("Driver", "The system's driver of the device, and its version");
const USB: Named = ("USB", "The device's vendor and product number");
const PORT: Named = ("Port", "The USB port it is plugged into");
const SERIAL: Named = ("Serial", "The serial number the device tells");
const ENDPOINT_ID: Named = ("Endpoint id", "The system's id of this input");

/// The device's eight counters in the order they show.
const COUNTED: [Named; 8] = [
    ("Gaps flagged", "Gaps the device told of itself"),
    ("Samples lost", "Samples missing in gaps, by the device's own count"),
    ("Overruns", "Times this computer had no room for what the device delivered"),
    ("Stalls", "Times the device delivered nothing for two blocks or longer"),
    ("Padding marks", "Blocks with data in bits that should be empty"),
    ("Events lost", "Messages about the recording this computer had no room for"),
    ("Silent blocks", "Blocks the device marked as silence"),
    ("Time errors", "Blocks the device gave no time for"),
];

/// What a row says that only a recording fills.
const WHILE_RECORDING: &str = "measured while recording";
/// What a row says of something the system or the driver does not tell.
const NOT_TOLD: &str = "not told";
/// The button that asks every format again.
const ASK_AGAIN: &str = "Ask the device again";
const ASK_AGAIN_TIP: &str = "Asks the device every format again. Takes about 4 s.";
/// The button that gives the input's name and setup to another device.
const USE_ANOTHER: &str = "Use another device as this input…";
const USE_ANOTHER_TIP: &str = "Gives this name and setup to another device, for example after a repair";
/// The segment that opens the field of an own block length, and the field's name.
const OTHER: &str = "Other…";
const OWN_BLOCK: &str = "Block length, ms";

/// The longest own block, in milliseconds.
const OWN_BLOCK_MAX: f64 = 500.0;
/// Width of the field of an own block, in points.
const OWN_BLOCK_WIDTH: f32 = 56.0;
/// Nanoseconds in a second.
const SECOND: u64 = 1_000_000_000;

/// Draws the technical details of the card of `view`; what the person asked of it.
pub(crate) fn details(ui: &mut Ui, view: &View, input: Input<'_>) -> Option<Act> {
    let mut asked = None;
    let counters = view.readings.as_ref().and_then(|readings| readings.counters.as_ref());
    let clock = view.readings.as_ref().and_then(|readings| readings.clock.as_ref());
    let off = off(view, input);
    row(ui, DATA_LOST, |ui| data_lost(ui, counters));
    self::clock(ui, clock);
    row(ui, BUFFER, |ui| buffer(ui, counters));
    row(ui, POSITION, |ui| position(ui, counters));
    row(ui, THREAD, |ui| thread(ui, counters));
    self::counters(ui, counters);
    match view.card().or(view.seen.as_ref()) {
        Some(card) => {
            row(ui, BLOCK, |ui| asked = block(ui, view, card, off.as_deref()));
            offers(ui, card);
            surroundings(ui, card);
            identity(ui, &card.probe.endpoint);
        }
        None => {
            ui.muted_label("The device was not read yet: its formats, driver and ids show once it is connected.");
        }
    }
    ui.horizontal_wrapped(|ui| {
        if ask_again(ui, view, off) {
            asked = Some(Act::Probe);
        }
        if let Some(key) = use_another(ui, view, input) {
            asked = Some(Act::Bind(key));
        }
    });
    asked
}

/// A row: its name, muted, in a column of its own with its meaning in the tooltip, then what `value` draws, wrapped at
/// the panel's edge.
fn row<R>(ui: &mut Ui, (name, about): Named, value: impl FnOnce(&mut Ui) -> R) {
    ui.horizontal_top(|ui| {
        let size = vec2(look::NAME_WIDTH, ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(look::NAME_WIDTH);
            Tip::new(name).text(about).show(ui.muted_label(name));
        });
        ui.horizontal_wrapped(value);
    });
}

/// Why nothing of the card can be asked now; `None` when it can.
fn off(view: &View, input: Input<'_>) -> Option<String> {
    if let Some(why) = input.off {
        Some(why.to_owned())
    } else if view.card().is_none() {
        Some("the device is not connected. Plug it in first.".to_owned())
    } else if view.probing.is_some() {
        Some("the device is being asked. Wait until it is done.".to_owned())
    } else {
        waits(view)
    }
}

/// Why a request cannot be sent: another waits for its answer.
fn waits(view: &View) -> Option<String> {
    view.waiting.map(|_name| "the device has not answered the last request yet.".to_owned())
}

/// What is missing of the recording.
fn data_lost(ui: &mut Ui, counters: Option<&CountersOwned>) {
    let Some(counters) = counters else {
        ui.muted_label(WHILE_RECORDING);
        return;
    };
    // spirit-level: allow(exact-units-in-bodies) gaps and overruns are both places where samples are missing
    let gaps = counters.gaps.get().saturating_add(counters.overruns.get());
    // spirit-level: allow(exact-units-in-bodies) samples lost on the device and on the computer, for the words
    let lost = counters.frames_lost.get().saturating_add(counters.overrun_frames.get());
    if gaps == 0 && lost == 0 {
        ui.label("none");
        return;
    }
    let places = if gaps == 1 { "gap" } else { "gaps" };
    let samples = if lost == 1 { "sample" } else { "samples" };
    let said = format!("{} {places}, {} {samples}", words::grouped(gaps), words::grouped(lost));
    toned(ui, Tone::Warn, RichText::new(said));
}

/// The device's clock against the computer's: its error and true rate; the residual and the graph open under it.
fn clock(ui: &mut Ui, clock: Option<&ClockReadingOwned>) {
    let fit = clock.and_then(|clock| clock.estimate.as_ref());
    let unknown = if clock.is_some() {
        "not measured yet: it needs a few blocks"
    } else {
        WHILE_RECORDING
    };
    row(ui, CLOCK, |ui| match fit {
        Some(fit) => clock_error(ui, fit),
        None => {
            ui.muted_label(unknown);
        }
    });
    if let (Some(clock), Some(fit)) = (clock, fit) {
        let measured = CollapsingHeader::new("How it was measured")
            .id_salt("record-clock")
            .default_open(false)
            .show(ui, |ui| {
                row(ui, RESIDUAL, |ui| ui.add(Readout::new("Residual of the clock", numbers::residual(fit.residual))));
                ui.muted_label(format!(
                    "Trusted once its error is under {TRUSTED_PPM} ppm: after {}.",
                    graph::clock_time(fit.trusted_after)
                ));
                graph::graph(ui, clock);
            });
        Tip::new("How it was measured")
            .text("The error of the card's clock against the computer's over time, and when it can be trusted.")
            .show(measured.header_response);
    }
    row(ui, TRUE_RATE, |ui| match fit {
        Some(fit) => {
            ui.add(Readout::new("Fitted rate", numbers::fitted_rate(fit.rate)));
        }
        None => {
            ui.muted_label(unknown);
        }
    });
}

/// The clock's error of `fit`, how far it can be off, and whether it is trusted.
fn clock_error(ui: &mut Ui, fit: &ClockFitted) {
    ui.add(Readout::new("Clock error", numbers::clock_error(fit.ppm)));
    ui.label("±");
    let within = ui.add(Readout::new("Estimate's error", numbers::estimate_error(fit.ppm_error)));
    Tip::new("Estimate's error")
        .text("How far the clock's error can be off either way, in parts per million")
        .show(within);
    if fit.trusted {
        ui.badge("trusted", Tone::Good, "Measured long enough: the error is small");
    } else {
        ui.badge("settling", Tone::Warn, "Not measured long enough yet: record longer for a sure value");
    }
}

/// The device's buffer: what it holds, and how full it was.
fn buffer(ui: &mut Ui, counters: Option<&CountersOwned>) {
    let Some(counters) = counters else {
        ui.muted_label(WHILE_RECORDING);
        return;
    };
    let info = &counters.info;
    let samples = u64::from(info.buffer.get());
    // spirit-level: allow(exact-units-in-bodies) the buffer's length in time at the recording's rate, for the words
    let span = Nanos::new(samples * SECOND / u64::from(info.format.rate.get()).max(1));
    ui.label(format!("{} samples, {}", words::grouped(samples), words::millis(span)));
    if let Some(queued) = counters.queued {
        ui.add(Readout::new("Buffer fill", numbers::queue(queued, info.buffer)));
        ui.label("full");
    }
}

/// Where the device's own count of samples stands.
fn position(ui: &mut Ui, counters: Option<&CountersOwned>) {
    let Some(counters) = counters else {
        ui.muted_label(WHILE_RECORDING);
        return;
    };
    match counters.position {
        Some(at) => {
            ui.label("sample");
            ui.add(Readout::new("Position of the device", numbers::position(at)));
        }
        None => {
            ui.muted_label(NOT_TOLD);
        }
    }
    if let Some(offset) = counters.start_offset {
        ui.muted_label(format!("began at {}", words::grouped(offset.get())));
    }
}

/// How the system runs the recording's thread.
fn thread(ui: &mut Ui, counters: Option<&CountersOwned>) {
    let Some(counters) = counters else {
        ui.muted_label(WHILE_RECORDING);
        return;
    };
    ui.label(if counters.info.realtime { "realtime" } else { "not realtime" });
    ui.muted_label(counters.info.backend.as_str());
}

/// The eight counters, two columns of a name and its number; one above 0 stands out.
fn counters(ui: &mut Ui, counters: Option<&CountersOwned>) {
    let Some(counters) = counters else {
        row(ui, COUNTERS, |ui| ui.muted_label(WHILE_RECORDING));
        return;
    };
    let counted = [
        counters.gaps_flagged.get(),
        counters.frames_lost.get(),
        counters.overruns.get(),
        counters.stalls.get(),
        counters.padding_marks.get(),
        counters.events_lost.get(),
        counters.silent_blocks.get(),
        counters.timestamp_errors.get(),
    ];
    row(ui, COUNTERS, |ui| {
        Grid::new("record-counters").num_columns(2).show(ui, |ui| {
            for ((name, about), count) in COUNTED.into_iter().zip(counted) {
                Tip::new(name).text(about).show(ui.muted_label(name));
                let number = mono(words::grouped(count));
                if count == 0 {
                    ui.label(number);
                } else {
                    toned(ui, Tone::Warn, number);
                }
                ui.end_row();
            }
        });
    });
}

/// Which block length is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    Suggested,
    Shortest,
    Own,
}

/// The choice of the block length; `off` says why it cannot change. The call it asks for.
fn block(ui: &mut Ui, view: &View, card: &Card, off: Option<&str>) -> Option<Act> {
    let (kept, own) = match card.period {
        Period::Asked { period } => (Block::Own, Some(period)),
        Period::Minimum => (Block::Shortest, None),
        Period::Default | Period::Unknown(_) => (Block::Suggested, None),
    };
    let periods = &card.probe.periods;
    let typing = ui.id().with(("record-own-block", view.role.as_str()));
    let types = off.is_none() && ui.data(|data| data.get_temp(typing)).unwrap_or(false);
    let mut chosen = if types { Block::Own } else { kept };
    let changed = Segmented::new(&mut chosen)
        .item_if(Block::Suggested, words::millis(periods.default), "What the device suggests", off)
        .item_if(Block::Shortest, words::millis(periods.min), "The shortest it takes: less delay, more work", off)
        .item_if(Block::Own, OTHER, "A length of your own", off)
        .id_salt(("record-block", view.role.as_str()))
        .show(ui)
        .changed();
    if changed {
        ui.data_mut(|data| data.insert_temp(typing, chosen == Block::Own));
    }
    match chosen {
        Block::Own => {
            let act = own_block(ui, view, (periods.min, own), off);
            if act.is_some() {
                ui.data_mut(|data| data.insert_temp(typing, false));
            }
            act
        }
        Block::Suggested => changed.then_some(Act::Period(Period::Default)),
        Block::Shortest => changed.then_some(Act::Period(Period::Minimum)),
    }
}

/// The field of an own block length, from the shortest the device takes; `own` is the one kept.
fn own_block(ui: &mut Ui, view: &View, (shortest, own): (Nanos<u64>, Option<Nanos<u64>>), off: Option<&str>) -> Option<Act> {
    // spirit-level: allow(exact-units-in-bodies) milliseconds as the person types them
    let text = own.map_or_else(String::new, |own| (own.get() as f64 / 1e6).to_string());
    let range = format!("{} to {OWN_BLOCK_MAX} ms", words::millis(shortest));
    let field = TextField::new(&text)
        .label(OWN_BLOCK)
        .hint("ms")
        .tooltip(format!("Your own block length in milliseconds, {range}"))
        .width(OWN_BLOCK_WIDTH)
        .id_salt(("record-own-block-field", view.role.as_str()))
        .trim()
        .disabled_because(off)
        .show(ui);
    ui.muted_label(range);
    let typed = field.committed.as_deref()?;
    let period = own_length(typed, shortest);
    if period.is_none() {
        field.refuse(ui.ctx());
    }
    period.map(|period| Act::Period(Period::Asked { period }))
}

/// The block length `typed` in milliseconds; `None` where it is no number between `shortest` and the longest.
fn own_length(typed: &str, shortest: Nanos<u64>) -> Option<Nanos<u64>> {
    let typed = typed.trim_end_matches("ms").trim().replace(',', ".");
    // spirit-level: allow(exact-units-in-bodies) milliseconds as typed, checked before they become a length
    let ms = typed.parse::<f64>().ok().filter(|ms| (0.0..=OWN_BLOCK_MAX).contains(ms))?;
    let length = Nanos::new((ms * 1e6).round() as u64);
    (length.get() >= shortest.get()).then_some(length)
}

/// What the device takes and offers: formats, block lengths, channel names.
fn offers(ui: &mut Ui, card: &Card) {
    let probe = &card.probe;
    row(ui, BLOCK_LENGTHS, |ui| {
        let (suggested, shortest) = (words::millis(probe.periods.default), words::millis(probe.periods.min));
        ui.label(format!("{suggested} suggested, {shortest} shortest"));
    });
    row(ui, TRIED, |ui| {
        let title = format!("{} of {} formats taken", probe.formats.len(), probe.asked.get());
        CollapsingHeader::new(title).id_salt("record-formats").default_open(false).show(ui, |ui| {
            for format in &probe.formats {
                ui.label(mono(words::format(format)));
            }
            if let Some(probed) = &card.probed {
                ui.muted_label(words::probed(probed));
            }
        });
    });
    row(ui, CHANNELS, |ui| {
        if probe.channel_names.is_empty() {
            ui.muted_label("no names from the driver");
        } else {
            ui.label(probe.channel_names.join(", "));
        }
    });
}

/// What else acts on the device: system effects, its other inputs and outputs, quirks, a program that holds it, its
/// clock's source.
fn surroundings(ui: &mut Ui, card: &Card) {
    let (probe, state) = (&card.probe, &card.state);
    row(ui, EFFECTS, |ui| effects(ui, card));
    row(ui, SHARES_CLOCK, |ui| {
        if state.same_device.is_empty() {
            ui.muted_label("with nothing else");
        }
        for other in &state.same_device {
            let rate = other.shared_rate.map_or_else(String::new, |rate| format!(", {}", words::rate(rate)));
            let used = if other.streaming() { ", in use" } else { "" };
            ui.label(format!("{}{rate}{used}", other.name));
        }
    });
    row(ui, QUIRKS, |ui| {
        if probe.quirks.is_empty() {
            ui.muted_label("none");
            return;
        }
        let title = format!("{} known", probe.quirks.len());
        CollapsingHeader::new(title).id_salt("record-quirks").default_open(false).show(ui, |ui| {
            for quirk in &probe.quirks {
                let on = quirk.driver_version.as_deref().map_or_else(String::new, |version| format!("Driver {version}: "));
                ui.label(format!("{on}{}", quirk.what));
            }
        });
    });
    row(ui, HELD_BY, |ui| match &state.reserved {
        Some(holder) => ui.label(holder.to_string()),
        None => ui.muted_label("no program"),
    });
    row(ui, CLOCK_SOURCE, |ui| clock_source(ui, &probe.clock));
}

/// The effects the system binds to the input, folded.
fn effects(ui: &mut Ui, card: &Card) {
    let effects = &card.probe.effects;
    if effects.properties.is_empty() {
        ui.label("none from the system");
        return;
    }
    let off = if effects.off == Some(true) { ", turned off" } else { "" };
    let title = format!("{} from the system{off}", effects.properties.len());
    CollapsingHeader::new(title).id_salt("record-effects").default_open(false).show(ui, |ui| {
        for effect in &effects.properties {
            ui.label(format!("{}: {}", effect.property, effect.value));
        }
    });
}

/// What the device takes its clock from.
fn clock_source(ui: &mut Ui, clock: &ClockOwned) {
    match clock {
        ClockOwned::Unreadable { why } => {
            ui.muted_label(format!("{NOT_TOLD}: {why}"));
        }
        ClockOwned::Source { name, locked } => {
            ui.label(name.as_str());
            ui.muted_label(match locked {
                Some(true) => "locked",
                Some(false) => "not locked",
                None => "the device does not tell whether it is locked",
            });
        }
        ClockOwned::Unknown(_) => {
            ui.muted_label("told by a newer version of Scopewright");
        }
    }
}

/// The driver, the USB device and the system's id of `endpoint`.
fn identity(ui: &mut Ui, endpoint: &EndpointOwned) {
    row(ui, DRIVER, |ui| match &endpoint.driver {
        Some(driver) => {
            ui.label(driver.service.as_str());
            ui.muted_label(format!("{} {} {}", driver.description, driver.provider, driver.version));
        }
        None => {
            ui.muted_label(NOT_TOLD);
        }
    });
    let usb = endpoint.usb.as_ref();
    told(ui, USB, usb.map(|usb| usb.id.to_string()));
    told(ui, PORT, usb.and_then(|usb| usb.path.as_ref()).map(ToString::to_string));
    told(ui, SERIAL, usb.and_then(|usb| usb.serial.as_ref()).map(ToString::to_string));
    told(ui, ENDPOINT_ID, Some(endpoint.id.clone()));
}

/// A row of an id, or that nobody told it.
fn told(ui: &mut Ui, named: Named, id: Option<String>) {
    row(ui, named, |ui| match id {
        Some(id) => ui.label(mono(id)),
        None => ui.muted_label(NOT_TOLD),
    });
}

/// The button that asks every format again, or how long that has run; whether it was clicked.
fn ask_again(ui: &mut Ui, view: &View, off: Option<String>) -> bool {
    if let Some(seconds) = view.probing {
        ui.spinner();
        let asking = ui.label(format!("asking the device, {seconds:.0} s"));
        Tip::new("Asking the device").text("Every rate and bits is asked, one by one").show(asking);
        return false;
    }
    ui.add(ActionButton::new(ASK_AGAIN, ASK_AGAIN_TIP).disabled_because(off)).clicked()
}

/// The button with the menu of this computer's other inputs; the key of the one picked.
fn use_another(ui: &mut Ui, view: &View, input: Input<'_>) -> Option<String> {
    let listed = view.place.as_ref().and_then(|place| place.as_ref().ok());
    let off = input.off.map(str::to_owned).or_else(|| waits(view)).or_else(|| none_other(view, listed));
    let closed = off.is_some();
    let button = ui.add(ActionButton::new(USE_ANOTHER, USE_ANOTHER_TIP).disabled_because(off));
    // A menu that was open when a recording started goes, with its entries.
    let listed = listed.filter(|_| !closed)?;
    let mut picked = None;
    Popup::menu(&button).show(|ui| {
        for other in listed.others() {
            if entry(ui, listed, other).clicked() {
                picked = Some(other.key.clone());
                ui.close();
            }
        }
    });
    picked
}

/// Why there is no other input to pick; `None` where there is one.
fn none_other(view: &View, listed: Option<&Place>) -> Option<String> {
    let Some(listed) = listed else {
        return Some("this computer's inputs are not read yet.".to_owned());
    };
    if listed.others().next().is_some() {
        return None;
    }
    Some(match view.unlisted() {
        Some(why) => format!("no sound card is listed: {why}"),
        None => "this computer has no other input. Connect one first.".to_owned(),
    })
}

/// The menu's entry of `other`, off with the reason where it cannot be this input.
fn entry(ui: &mut Ui, listed: &Place, other: &Listed) -> Response {
    let name = format!("{} · {}", other.name, other.device);
    let why = listed.refuses(other);
    let about = match &other.role {
        Some(role) => format!("Becomes {}; {role} is left without a device", listed.role),
        None => format!("Becomes {}", listed.role),
    };
    let button = Button::new(name.as_str()).shortcut_text(other.role.clone().unwrap_or_default());
    let response = ui.add_enabled(why.is_none(), button);
    look::name(&response, WidgetType::Button, &name);
    Tip::new(name).text(about).off_because(why).show(response)
}
