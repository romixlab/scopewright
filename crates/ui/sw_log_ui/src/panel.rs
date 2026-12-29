//! The Log panel (LOG-1): the lines of the device, read with the file its firmware was built as.
//!
//! The device sends each message as numbers; the texts are in the firmware file. Until the person opens it, a line is
//! its bytes.

use crate::lines::{self, Show};
use crate::pick::{self, Picker};
use egui::Ui;
use std::sync::{Arc, Mutex, PoisonError};
use sw_device_panels::{DevicePanel, DeviceView};
use sw_log::firmware::{Firmware, FirmwareError, Fit};
use sw_log::lines::Lines;
use sw_log::log::{ENTRIES_MAX, FRAMES, INFO, Log};
use sw_tree::live::Link;
use ve_device::{Choice, PanelButton, Section, State, sign};
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};

#[cfg(not(target_arch = "wasm32"))]
use sw_panels::Failed;
#[cfg(not(target_arch = "wasm32"))]
use ww_log::DefmtInfoOwned;

sw_device_panels::role_panel! {
    kind: "device-log",
    title: "Log",
    about: "The lines a device logs, read with its firmware file.",
    traits: [("ww_log", "LogDefmt")],
    view: LogView,
}

/// The request that opens a firmware file.
const OPEN: &str = "device.log.open-firmware";
/// The room of the choice of levels.
const SHOW: f32 = 190.0;

/// The opened file: the dialog answers from another thread.
type Opened = Arc<Mutex<Option<Arc<Firmware>>>>;

/// What the person asked for.
enum Ask {
    /// A firmware file to be picked with this and put here.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "a page opens no firmware files: its button is off")
    )]
    Open(Arc<dyn Picker>, Opened),
}

/// The Log panel: which lines are shown, the opened file, and the lines read with it.
#[derive(Default)]
struct LogView {
    show: Show,
    opened: Opened,
    lines: Lines,
}

/// The opened file and whether it is the device's.
struct File {
    firmware: Arc<Firmware>,
    fit: Result<Fit, FirmwareError>,
}

impl File {
    /// The file of `opened`, held against what `log` says of its firmware.
    fn of(opened: &Opened, log: &Log) -> Option<Self> {
        let firmware = opened.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        let fit = firmware.fits(log.defmt.as_ref()?);
        Some(Self { firmware, fit })
    }
}

impl DeviceView for LogView {
    type Model = Log;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Log>) -> Vec<Ask> {
        let file = File::of(&self.opened, device.model());
        let usable = file.as_ref().filter(|file| file.fit.is_ok()).map(|file| &file.firmware);
        self.lines.follow(device.model(), usable);
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            if let Some(picker) = firmware(ui, device, file.as_ref()) {
                asks.push(Ask::Open(picker, Arc::clone(&self.opened)));
            }
            self.section(ui, device, usable.is_some());
        });
        asks
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn send(device: &mut DevicePanel<Log>, Ask::Open(picker, opened): Ask) {
        let Some(info) = device.model().defmt.clone() else { return };
        device.send(OPEN, |_| open(picker, opened, info));
    }

    // the button is off on the web
    #[cfg(target_arch = "wasm32")]
    fn send(_device: &mut DevicePanel<Log>, Ask::Open(..): Ask) {}
}

impl LogView {
    /// The lines and which of them are shown.
    fn section(&mut self, ui: &mut Ui, device: &DevicePanel<Log>, has_file: bool) {
        let log = device.model();
        let picked = Show::ALL.iter().position(|(show, ..)| *show == self.show);
        let mut choice = Choice::new("Show", "Which lines are shown. The others are kept.", picked);
        for (_, label, about) in Show::ALL {
            choice = choice.item(label, about);
        }
        let choice = choice.width(SHOW).state(show_state(device, has_file));
        let (asked, ()) = Section::new(sign::LOG, "Lines").show_with(
            ui,
            |ui| choice.show(ui),
            |ui| {
                if let Some(why) = device.missing(FRAMES) {
                    notice(ui, Tone::Warn, format!("The device sends no lines: {why}"));
                }
                if !log.entries().is_empty() {
                    lines::draw(ui, self.lines.all(), self.show, *device.link() == Link::Live);
                } else if device.missing(FRAMES).is_none() {
                    ui.muted_label("Waits for the first lines.");
                }
                counts(ui, log);
            },
        );
        if let Some((show, ..)) = asked.wanted.and_then(|wanted| Show::ALL.get(wanted)) {
            self.show = *show;
        }
    }
}

/// Whether the levels can be picked: a line has one only when the file reads it.
fn show_state(device: &DevicePanel<Log>, has_file: bool) -> State {
    if has_file {
        State::Ready
    } else if let Some(why) = device.missing(FRAMES) {
        State::not_now(why)
    } else {
        State::not_now("The level of a line is in the firmware file. Open it first.")
    }
}

/// What is not in the lines: lost on the way, or let go to make room.
fn counts(ui: &mut Ui, log: &Log) {
    let (lost, let_go) = (log.lost().get(), log.let_go().get());
    if lost > 0 {
        notice(ui, Tone::Warn, format!("Lost on the way: {lost}. The log has a gap in their place."));
    }
    if let_go > 0 {
        ui.muted_label(format!("Older ones let go: {let_go}. The panel keeps the last {ENTRIES_MAX}."));
    }
}

/// The firmware file: which is open and whether it is the device's. Gives back what asks for another once that is wanted.
fn firmware(ui: &mut Ui, device: &DevicePanel<Log>, file: Option<&File>) -> Option<Arc<dyn Picker>> {
    let picker = pick::picker(ui.ctx());
    let about = "Opens the ELF file the firmware was built as. The texts of the lines are in it.";
    let button = PanelButton::new("Open file", about).state(open_state(device, picker.is_some()));
    let (button, ()) = Section::new(sign::CHIP, "Firmware file").show_with(
        ui,
        |ui| ui.add(button),
        |ui| match file {
            None => {
                ui.muted_label("Not open. A line is shown as its bytes until it is.");
            }
            Some(File { firmware, fit }) => {
                ui.label(firmware.name());
                match fit {
                    Ok(Fit::Same) => {
                        ui.muted_label("The same build as the device runs.");
                    }
                    Ok(Fit::Unproven) => {
                        let text = "Nothing says which build the device runs. The lines are right only if this is its file.";
                        notice(ui, Tone::Warn, text);
                    }
                    Err(error) => {
                        notice(ui, Tone::Warn, format!("{error} The lines are bytes until its file is open."));
                    }
                }
            }
        },
    );
    picker.filter(|_| button.clicked())
}

/// Whether a file can be opened now; `has_picker`: something can ask for it.
fn open_state(device: &DevicePanel<Log>, has_picker: bool) -> State {
    if !has_picker {
        State::not_now("A web page cannot open the file. Use the app.")
    } else if let Some(why) = device.missing(INFO) {
        State::not_now(why)
    } else {
        device.state_of(OPEN)
    }
}

/// Asks for a file with `picker` and puts it in `opened` when it can read the log of the firmware that said `info`.
#[cfg(not(target_arch = "wasm32"))]
async fn open(picker: Arc<dyn Picker>, opened: Opened, info: DefmtInfoOwned) -> Result<String, Failed> {
    let Some(path) = picker.pick().await.map_err(Failed::new)? else {
        return Ok("No file was opened.".to_owned());
    };
    put(&opened, &info, Firmware::open(&path))
}

/// Puts `firmware` in `opened` when it fits `info`; the file opened before stays when it does not.
#[cfg(not(target_arch = "wasm32"))]
fn put(opened: &Opened, info: &DefmtInfoOwned, firmware: Result<Firmware, FirmwareError>) -> Result<String, Failed> {
    let firmware = firmware.map_err(|error| Failed::new(error.to_string()))?;
    firmware.fits(info).map_err(|error| Failed::new(error.to_string()))?;
    let done = format!("The lines are read with {}.", firmware.name());
    *opened.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(firmware));
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::{Opened, PoisonError, put};
    use sw_log::firmware::Firmware;
    use sw_log::fixture::elf;
    use wire_weaver::prelude::MaxLen;
    use ww_log::{DefmtEncoding, DefmtInfoOwned};

    fn firmware(name: &str, build: u8) -> Firmware {
        let elf = elf(&[build; 20], "raw", &[("defmt_info", "up")]).expect("the file is written");
        Firmware::parse(name, &elf).expect("the file is read")
    }

    fn name(opened: &Opened) -> Option<String> {
        let opened = opened.lock().unwrap_or_else(PoisonError::into_inner);
        opened.as_ref().map(|firmware| firmware.name().to_owned())
    }

    #[test]
    fn a_file_of_another_build_is_refused_and_the_open_one_stays() {
        let build_id = MaxLen::new(vec![7; 20]).expect("a short build id");
        let info = DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id };
        let opened = Opened::default();
        assert!(put(&opened, &info, Ok(firmware("right.elf", 7))).is_ok());
        assert!(put(&opened, &info, Ok(firmware("wrong.elf", 8))).is_err());
        assert_eq!(name(&opened).as_deref(), Some("right.elf"));
    }
}
