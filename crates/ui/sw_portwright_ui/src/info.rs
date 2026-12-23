//! The Device panel: which dongle it is, the name and notes the person gave it, its firmware, last reset and counters
//! (DEV-2).

use egui::{Label, Ui};
use sw_panels::{DevicePanel, DeviceView, Failed};
use sw_portwright::info::Info;
use ve_device::{Number, PanelButton, Section, State, TextEntry, Value, block, row, sign};
use ww_user_info::UserInfoError;

sw_panels::role_panel! {
    kind: "portwright-info",
    title: "Device",
    about: "Firmware, board, last reset, label and counters of a Portwright.",
    traits: [("portwright_api", "Device")],
    view: InfoView,
}

/// The requests of the panel, by the properties they write.
const NAME: &str = "device.label.name";
const NOTES: &str = "device.label.notes";

/// The items a line shows.
const BOARD: &str = "device.board.BOARD";
const FIRMWARE: &str = "device.firmware.FIRMWARE";
const LAST_RESET: &str = "device.last_reset.last_reset";

/// The room of the name and of the serial number.
const NAME_ROOM: f32 = 178.0;
/// The room of the notes.
const NOTES_ROOM: f32 = 280.0;
/// The characters of a serial number that are shown at each of its ends.
const SERIAL_ENDS: usize = 8;

/// What the person asked for.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// This name for the dongle.
    Name(String),
    /// These notes on it.
    Notes(String),
}

/// The Device panel; the fields keep what is being typed, so it keeps nothing.
#[derive(Default)]
struct InfoView;

impl DeviceView for InfoView {
    type Model = Info;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Info>) -> Vec<Ask> {
        let mut asks = Vec::new();
        device.card("Device").show(ui, |ui| {
            block(ui, |ui| {
                label(ui, device, &mut asks);
                board(ui, device);
            });
            firmware(ui, device);
            last_reset(ui, device);
            counters(ui, device);
        });
        asks
    }

    fn send(device: &mut DevicePanel<Info>, ask: Ask) {
        let info = device.model();
        let (request, text, max) = match ask {
            Ask::Name(name) => (NAME, name, info.name_max()),
            Ask::Notes(notes) => (NOTES, notes, info.notes_max()),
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

/// The name and the notes, which the person can change.
fn label(ui: &mut Ui, device: &DevicePanel<Info>, asks: &mut Vec<Ask>) {
    let info = device.model();
    let entry = |ui: &mut Ui, (name, about): (&str, &str), item, current: Option<&str>, room| {
        row(ui, name, |ui| {
            let field = TextEntry::new(name, about, current.unwrap_or_default()).width(room);
            field.state(part(device, item)).show(ui).wanted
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
    asks.extend(entry(ui, ("name", about), NAME, info.name.as_deref(), NAME_ROOM).map(Ask::Name));
    asks.extend(entry(ui, ("notes", about_notes), NOTES, info.notes.as_deref(), NOTES_ROOM).map(Ask::Notes));
}

/// Which board it is.
fn board(ui: &mut Ui, device: &DevicePanel<Info>) {
    let info = device.model();
    match info.serial() {
        Some(serial) => {
            let short = short(serial);
            let about = format!("The serial number, {serial}. A click copies it.");
            // copying needs no dongle, so the button works while it is away
            let copy = PanelButton::new(&short, &about).width(NAME_ROOM);
            if row(ui, "serial", |ui| ui.add(copy)).clicked() {
                ui.ctx().copy_text(serial.to_owned());
            }
        }
        None => line(ui, ("serial", "The serial number."), None, part(device, BOARD)),
    }
    let about = "The board and its revision. \"Assumed\": nothing on the board told the firmware.";
    line(ui, ("board", about), info.board_words(), part(device, BOARD));
    let variant = info.variant_words().map(str::to_owned);
    line(ui, ("variant", "Which USB hub is on the board."), variant, part(device, "device.variant"));
}

/// The firmware that runs.
fn firmware(ui: &mut Ui, device: &DevicePanel<Info>) {
    let info = device.model();
    Section::new(sign::CHIP, "Firmware").show(ui, |ui| {
        line(ui, ("runs", "The version of the firmware that runs."), info.version(), part(device, FIRMWARE));
        let about = "How the firmware was built: the profile, the commit and the day.";
        line(ui, ("build", about), info.build(), part(device, FIRMWARE));
    });
}

/// Why it last reset, how often it started, and what is left of a crash.
fn last_reset(ui: &mut Ui, device: &DevicePanel<Info>) {
    let info = device.model();
    Section::new(sign::RESET, "Last reset").show(ui, |ui| {
        let state = match part(device, LAST_RESET) {
            State::Ready if info.has_failed() => State::warning("failure", "The dongle did not restart on purpose."),
            state => state,
        };
        let about = "Why the dongle last started again.";
        line(ui, ("cause", about), info.reset_words().map(str::to_owned), state);
        let starts = info.boots.map(|boots| i64::from(boots.get()));
        let about = "How often the dongle started since the count was last cleared.";
        let value = Value::new("boots", about, Number::count(starts, "")).digits_width(0.0);
        row(ui, "boots", |ui| ui.add(value.state(part(device, "device.last_reset.boot_count"))));
        if let Some(crash) = info.crash() {
            let about = "What the firmware saved of its last crash.";
            // greyed with the other values once the dongle is gone
            let is_live = device.state() == State::Ready;
            ui.add_enabled(is_live, Label::new(crash)).on_hover_text(about).on_disabled_hover_text(about);
        }
    });
}

/// How much room the counters of the firmware take.
fn counters(ui: &mut Ui, device: &DevicePanel<Info>) {
    let about = "Memory words the firmware's counters take. Their names are only in the firmware's file.";
    Section::new(sign::LOG, "Counters").show(ui, |ui| {
        let number = Number::text(device.model().counters_room(), "words");
        let value = Value::new("in use", about, number).digits_width(0.0);
        row(ui, "in use", |ui| ui.add(value.state(part(device, "device.counters.INFO"))));
    });
}

/// A line with a value in words; a dash while there is none.
fn line(ui: &mut Ui, (name, about): (&str, &str), words: Option<String>, state: State) {
    // the words start at the left end, unlike digits
    let value = Value::new(name, about, Number::text(words, "")).digits_width(0.0);
    row(ui, name, |ui| ui.add(value.state(state)));
}

/// The state of what shows or writes `item`; an older firmware can lack it.
fn part(device: &DevicePanel<Info>, item: &str) -> State {
    match (device.state_of(item), device.missing(item)) {
        (State::Ready, Some(why)) => State::not_now(why),
        (state, _) => state,
    }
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
