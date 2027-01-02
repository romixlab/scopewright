//! The Device panel: which dongle it is, the name and notes the person gave it, its firmware, last reset and counters
//! (DEV-2).

mod plugged;

use crate::board::{BOARD, HEADER, PLUG, contact_tone};
use crate::pins::sbu_said;
use egui::{Label, Ui};
use plugged::Plugged;
use portwright_api::DataPath;
use sw_device_panels::{DevicePanel, DeviceView};
use sw_panels::Failed;
use sw_portwright::info::Info;
use sw_portwright::words::held;
use ve_device::{BoardPicture, Number, PanelButton, Section, State, TextEntry, Value, block, row, row_with, sign};
use ve_theme::{Tip, UiExt as _};
use ww_user_info::UserInfoError;

sw_device_panels::role_panel! {
    kind: "portwright-info",
    title: "Device",
    about: "Firmware, board, last reset, label and counters of a Portwright.",
    traits: [("portwright_api", "Device")],
    view: InfoView,
}

/// The requests of the panel, by the properties they write.
const NAME: &str = "device.label.name";
const NOTES: &str = "device.label.notes";

/// The call that clears the record of the last reset, and what the question before it says besides the data lost.
const CLEAR: &str = "device.last_reset.clear";
const CLEAR_ALSO: &str = "The count of boots goes back to 0 with the crash record.";

/// The items a line shows.
const BOARD_INFO: &str = "device.board.BOARD";
const FIRMWARE: &str = "device.firmware.FIRMWARE";
const LAST_RESET: &str = "device.last_reset.last_reset";

/// What the line with the place says of itself.
const PLACE_ABOUT: &str = "Where it is plugged in: on USB the bus, then the port of each hub on the way. From the list of devices.";

/// How large the picture of the board is drawn, points a millimetre, in a tile of the usual width and at most.
const PICTURE_SCALES: (f32, f32) = (2.0, 6.0);
/// The usual width of a tile's content, in points: from there on the picture grows with it.
const USUAL_WIDTH: f32 = 396.0;
/// The room of the names beside the picture.
const HEAD_NAMES: f32 = 48.0;
/// The least room of the name, the notes and the serial number beside the picture; they have the rest of the tile.
const HEAD_ROOM: f32 = 178.0;
/// The room beside the serial number in its button.
const SERIAL_BESIDE: f32 = 20.0;
/// The characters of a serial number that are shown at each of its ends.
const SERIAL_ENDS: usize = 8;

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// This name for the dongle.
    Name(String),
    /// These notes on it.
    Notes(String),
    /// Forget the last crash and the count of starts.
    Clear,
}

/// The Device panel; the fields keep what is being typed, so it keeps only where the dongle is plugged in.
#[derive(Default)]
struct InfoView {
    plugged: Plugged,
}

impl DeviceView for InfoView {
    type Model = Info;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Info>) -> Vec<Ask> {
        self.plugged.poll(ui.ctx(), device.api(), &device.place().role);
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            block(ui, |ui| {
                let (usual, largest) = PICTURE_SCALES;
                let scale = (usual * ui.available_width() / USUAL_WIDTH).clamp(usual, largest);
                ui.horizontal_top(|ui| {
                    picture(ui, device, scale);
                    ui.vertical(|ui| {
                        label(ui, device, &mut asks);
                        serial(ui, device);
                    });
                });
                board(ui, device);
                let (name, place) = self.plugged.line();
                line(ui, (name, PLACE_ABOUT), place, self.plugged.state(device.state()));
            });
            firmware(ui, device);
            last_reset(ui, device, &mut asks);
            counters(ui, device);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Info>, ask: Ask) {
        let info = device.model();
        let (request, text, max) = match ask {
            Ask::Name(name) => (NAME, name, info.name_max()),
            Ask::Notes(notes) => (NOTES, notes, info.notes_max()),
            Ask::Clear => return clear(device),
        };
        let kept = if info.is_label_kept() {
            "Kept in the dongle."
        } else {
            "Kept until the dongle loses its power."
        };
        device.send(request, move |device| async move {
            // a longer text does not fit the call, so the dongle could not say why it is refused
            if text.len() > usize::from(max.get()) {
                return Err(Failed::new(UserInfoError::TooLong { max }.to_string()));
            }
            device.write::<_, UserInfoError>(request, &text).await?;
            Ok(kept.to_owned())
        });
    }

    fn stats(info: &Info) -> Vec<(String, String)> {
        info.version().map(|version| ("firmware".to_owned(), version)).into_iter().collect()
    }
}

/// The board from above at `scale` points a millimetre, each contact in the colour of what it carries.
fn picture(ui: &mut Ui, device: &DevicePanel<Info>, scale: f32) {
    match &*BOARD {
        Ok(board) => {
            let about = "The dongle from above, its plug to the left. The Pins panel shows what each pin carries.";
            let pins = &device.model().board.pins;
            let picture = BoardPicture::new("Portwright", about, board.board())
                .contacts(|part, contact| contact_tone(pins, part, contact))
                .scale(scale);
            let shown = picture.state(device.state()).show(ui);
            shown.part(ui, PLUG, "Plug", &plug_words(device));
            let header = pins.header_holder().map(|holder| format!("H1 and H2: {}.", held(&holder)));
            let none = || unread(device, "header.io_function").to_owned();
            shown.part(ui, HEADER, "Header", &header.unwrap_or_else(none));
            Tip::new("Portwright").text(about).show(shown.response);
        }
        Err(why) => {
            ve_theme::props::notice(ui, ve_theme::Tone::Crit, why);
        }
    }
}

/// What the lit contacts of the plug carry.
fn plug_words(device: &DevicePanel<Info>) -> String {
    let pins = &device.model().board.pins;
    let data = match pins.data {
        Some(DataPath::Connected) => "Connected.",
        Some(DataPath::Cut) => "Cut.",
        None => unread(device, "plug.data"),
    };
    let sbu = sbu_said(pins, device.missing("sbu.function"), "Free.");
    format!("USB data: {data} SBU pins: {sbu}")
}

/// Why there is no value of `item`.
fn unread<'a>(device: &'a DevicePanel<Info>, item: &str) -> &'a str {
    device.missing(item).unwrap_or("Not read from the device yet.")
}

/// The name and the notes, which the person can change.
fn label(ui: &mut Ui, device: &DevicePanel<Info>, asks: &mut Vec<Ask>) {
    let info = device.model();
    let entry = |ui: &mut Ui, (name, about): (&str, &str), item, current: Option<&str>| {
        row_with(ui, name, HEAD_NAMES, |ui| {
            let field = TextEntry::new(name, about, current.unwrap_or_default()).width(crate::rest(ui, HEAD_ROOM, 0.0));
            let field = if item == NOTES { field.wrapped() } else { field };
            field.state(device.known(item)).show(ui).wanted
        })
    };
    let (about, about_notes) = if info.is_label_kept() {
        (
            "Kept in the dongle, so every computer shows it.",
            "What to know about this dongle. Kept in it, like the name.",
        )
    } else {
        let about = "Every computer shows it, until the dongle loses its power.";
        (about, "What to know about this dongle. Lost with its power, like the name.")
    };
    asks.extend(entry(ui, ("name", about), NAME, info.label.name.as_deref()).map(Ask::Name));
    asks.extend(entry(ui, ("notes", about_notes), NOTES, info.label.notes.as_deref()).map(Ask::Notes));
}

/// The serial number, in full where it fits and else its two ends; a click copies all of it.
fn serial(ui: &mut Ui, device: &DevicePanel<Info>) {
    row_with(ui, "serial", HEAD_NAMES, |ui| match device.model().serial() {
        Some(serial) => {
            let room = crate::rest(ui, HEAD_ROOM, 0.0);
            let ink = ui.visuals().text_color();
            // the button writes a little smaller than the body text
            let font = ui.tokens().type_scale.body.font_id();
            let width = ui.painter().layout_no_wrap(serial.to_owned(), font, ink).size().x;
            let shown = if width + SERIAL_BESIDE <= room {
                serial.to_owned()
            } else {
                short(serial)
            };
            let about = format!("The serial number, {serial}. A click copies it.");
            // copying needs no dongle, so the button works while it is away
            if ui.add(PanelButton::new(&shown, &about).width(room)).clicked() {
                ui.ctx().copy_text(serial.to_owned());
            }
        }
        None => words(ui, ("serial", "The serial number."), None, device.known(BOARD_INFO)),
    });
}

/// Which board it is.
fn board(ui: &mut Ui, device: &DevicePanel<Info>) {
    let info = device.model();
    let about = "The board and its revision. \"Assumed\": nothing on the board told the firmware.";
    line(ui, ("board", about), info.board_words(), device.known(BOARD_INFO));
    let variant = info.variant_words().map(str::to_owned);
    line(ui, ("variant", "Which USB hub is on the board."), variant, device.known("device.variant"));
}

/// The firmware that runs.
fn firmware(ui: &mut Ui, device: &DevicePanel<Info>) {
    let info = device.model();
    Section::new(sign::CHIP, "Firmware").show(ui, |ui| {
        line(ui, ("runs", "The version of the firmware that runs."), info.version(), device.known(FIRMWARE));
        let about = "How the firmware was built: the profile, the commit and the day.";
        line(ui, ("build", about), info.build(), device.known(FIRMWARE));
    });
}

/// Has the dongle forget its last crash and how often it started. The question before it says both.
fn clear(device: &mut DevicePanel<Info>) {
    device.explain(CLEAR, CLEAR_ALSO);
    device.send(CLEAR, |device| async move {
        device.call::<_, ()>(CLEAR, &()).await?;
        Ok("The crash record is cleared, and the count of boots starts at 0.".to_owned())
    });
}

/// Why it last reset, how often it started, and what is left of a crash. The button in its head clears all of it.
fn last_reset(ui: &mut Ui, device: &DevicePanel<Info>, asks: &mut Vec<Ask>) {
    let info = device.model();
    let about = "Clears the crash record in the dongle, and sets the count of boots to 0. It asks first.";
    let button = PanelButton::new("Clear", about).state(device.state_of(CLEAR));
    let (cleared, ()) = Section::new(sign::RESET, "Last reset").show_with(
        ui,
        |ui| ui.add(button),
        |ui| {
            let state = match device.known(LAST_RESET) {
                State::Ready if info.has_failed() => State::warning("failure", "The dongle did not restart on purpose."),
                state => state,
            };
            let about = "Why the dongle last started again.";
            line(ui, ("cause", about), info.reset_words().map(str::to_owned), state);
            let starts = info.starts.boots.map(|boots| i64::from(boots.get()));
            let about = "How often the dongle started since the count was last cleared.";
            let value = Value::new("boots", about, Number::count(starts, "")).digits_width(0.0);
            row(ui, "boots", |ui| ui.add(value.state(device.known("device.last_reset.boot_count"))));
            if let Some(crash) = info.crash() {
                let about = "What the firmware saved of its last crash.";
                // greyed with the other values once the dongle is gone
                let state = device.state();
                let shown = ui.add_enabled(state == State::Ready, Label::new(crash));
                Tip::new("Last crash").text(about).off_because(state.why()).show(shown);
            }
        },
    );
    if cleared.clicked() {
        asks.push(Ask::Clear);
    }
}

/// How much room the counters of the firmware take.
fn counters(ui: &mut Ui, device: &DevicePanel<Info>) {
    let about = "Memory words the firmware's counters take. Their names are only in the firmware's file.";
    Section::new(sign::LOG, "Counters").show(ui, |ui| {
        let number = Number::text(device.model().counters_room(), "words");
        let value = Value::new("in use", about, number).digits_width(0.0);
        row(ui, "in use", |ui| ui.add(value.state(device.known("device.counters.INFO"))));
    });
}

/// A line with a value in words; a dash while there is none.
fn line(ui: &mut Ui, (name, about): (&str, &str), text: Option<String>, state: State) {
    row(ui, name, |ui| words(ui, (name, about), text, state));
}

/// A value in words, without the name beside it.
fn words(ui: &mut Ui, (name, about): (&str, &str), text: Option<String>, state: State) {
    // the words start at the left end, unlike digits
    let value = Value::new(name, about, Number::text(text, "")).digits_width(0.0);
    ui.add(value.state(state));
}

/// Both ends of a long serial number: `0035002B…37363436`.
fn short(serial: &str) -> String {
    let length = serial.chars().count();
    if length <= 2 * SERIAL_ENDS + 1 {
        return serial.to_owned();
    }
    let start = serial.chars().take(SERIAL_ENDS);
    let end = serial.chars().skip(length - SERIAL_ENDS);
    start.chain(['…']).chain(end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_serial_number_keeps_both_ends() {
        assert_eq!(short("0035002B3133510B37363436"), "0035002B…37363436");
        assert_eq!(short("B135-0042"), "B135-0042");
    }
}
