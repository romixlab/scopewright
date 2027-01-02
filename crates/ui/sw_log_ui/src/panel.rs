//! The Log panel (LOG-1): the lines of the device, read with the file its firmware was built as.
//!
//! The device sends each message as numbers; the texts are in the firmware file. Until that is found or opened, a line is
//! its bytes.

use crate::file::{Ask, FIND, Files, GET, OPEN};
use crate::lines::{self, Show};
use egui::Ui;
use sw_device_panels::{DevicePanel, DeviceView};
use sw_log::lines::Lines;
use sw_log::log::{ENTRIES_MAX, FRAMES, Log};
use sw_tree::live::Link;
use ve_device::{Choice, Section, State, sign};
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};

sw_device_panels::role_panel! {
    kind: "device-log",
    title: "Log",
    about: "The lines a device logs, read with its firmware file.",
    traits: [("ww_log", "LogDefmt")],
    view: LogView,
}

/// The room of the choice of levels.
const SHOW: f32 = 190.0;

/// The Log panel: which lines are shown, the firmware file, and the lines read with it.
#[derive(Default)]
struct LogView {
    show: Show,
    files: Files,
    lines: Lines,
}

impl DeviceView for LogView {
    type Model = Log;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Log>) -> Vec<Ask> {
        let file = self.files.file(device.model());
        let usable = file.as_ref().filter(|file| file.fit.is_ok()).map(|file| &file.opened.firmware);
        self.lines.follow(device.model(), usable);
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            asks = self.files.show(ui, device, file.as_ref());
            self.section(ui, device, usable.is_some());
        });
        asks
    }

    fn send(device: &mut DevicePanel<Log>, ask: Ask) {
        match ask {
            Ask::Open(picker, job) => device.send(OPEN, |_| job.open(picker)),
            Ask::Find(job) => device.send(FIND, |device| job.find(device)),
            Ask::Get(released, progress, job) => device.send(GET, |_| job.get(released, progress)),
        }
    }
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
