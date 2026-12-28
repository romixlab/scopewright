//! The Firmware panel: the version that runs, the latest release, and the update to it in four steps (DEV-4).
//!
//! The update belongs to the session: it goes on when the panel closes, and the panel shows what the session tells of
//! it. A step shows as done once the next one has begun, the whole once the device told its new version.

mod offer;

use egui::Ui;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::Caller;
use sw_api::sw_firmware_api::UpdateId;
use sw_device_panels::firmware::{self, Firmwares};
use sw_device_panels::{DeviceCard, DevicePanel, DeviceView};
use sw_dfu::told::in_use;
use sw_dfu::{Firmware, Latest, Progress, Stage, Step, version_text};
use sw_panels::Failed;
use ve_device::{Number, PanelButton, Section, State, Steps, Value, row, sign};
use ve_theme::{Tip, UiExt as _};

use offer::{Press, Seen, busy};

sw_device_panels::role_panel! {
    kind: "device-firmware",
    title: "Firmware",
    about: "The running firmware and its update, one device after another.",
    traits: [("portwright_api", "Dfu")],
    view: FirmwareView,
}

/// The requests of the panel.
const LOOK: &str = "firmware.check";
const UPDATE: &str = "firmware.update";

/// What stands in place of the name of the step that failed.
const FAILED: &str = "failed";
/// The steps by their names.
const STEPS: [&str; 4] = ["check", "restart", "write", "back"];

/// What a request of the panel learned before its update began.
#[derive(Debug, Clone, Default)]
struct Asked(Arc<Mutex<Told>>);

#[derive(Debug, Clone, Default)]
struct Told {
    /// What the device is used for: "is recorded and drives plug VBUS".
    in_use: Option<String>,
    /// The update it became.
    began: Option<UpdateId>,
}

impl Asked {
    fn now(&self) -> Told {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn note(&self, change: impl FnOnce(&mut Told)) {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// What the person asked for, or the panel itself when it opened.
enum Ask {
    /// The latest release.
    Look,
    /// The update to this version, told here.
    Update(String, Asked),
    /// The same for a device that waits in its bootloader since its last update broke.
    Finish(String, Asked),
}

/// The Firmware panel.
#[derive(Default)]
struct FirmwareView {
    /// What the session tells of its updates, from the first frame on.
    updates: Option<Firmwares>,
    /// Whether the panel asked for the latest release by itself.
    has_looked: bool,
    asked: Asked,
}

impl DeviceView for FirmwareView {
    type Model = Firmware;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Firmware>) -> Vec<Ask> {
        let updates = self.updates.get_or_insert_with(|| Firmwares::new(device.api().clone()));
        updates.poll(ui.ctx());
        let mut asks = Vec::new();
        let seen = seen(device, updates, &self.asked.now());
        if !self.has_looked && matches!((&seen.look, &seen.device, &seen.cannot), (Latest::Unasked, State::Ready, None)) {
            self.has_looked = true;
            asks.push(Ask::Look);
        }
        let pressed = card(ui, device, &seen).show(ui, |ui| section(ui, &seen)).inner;
        asks.extend(pressed.map(|press| match press {
            Press::Look => Ask::Look,
            Press::Update(version) => Ask::Update(version, self.start()),
            Press::Finish(version) => Ask::Finish(version, self.start()),
        }));
        asks
    }

    fn send(device: &mut DevicePanel<Firmware>, ask: Ask) {
        let caller = sw_panels::caller(device.api());
        let role = device.place().role.clone();
        match ask {
            // what it found is in the versions
            Ask::Look => device.send_apart(LOOK, async move { firmware::check(&caller).await.map(|()| String::new()) }),
            Ask::Update(version, asked) => device.send(UPDATE, |_| updated(caller, role, version, asked)),
            Ask::Finish(version, asked) => device.send_apart(UPDATE, updated(caller, role, version, asked)),
        }
    }

    fn stats(firmware: &Firmware) -> Vec<(String, String)> {
        vec![("runs".to_owned(), running(firmware.version().map(version_text)).to_string())]
    }
}

/// Has the session update the device of `role` to `version`, once the person said yes. What the device is used for is
/// noted in `asked` first, so the panel shows it beside the question; the yes is for that use too.
async fn updated(caller: Caller, role: String, version: String, asked: Asked) -> Result<String, Failed> {
    let uses = firmware::uses(&caller, vec![role.clone()]).await?;
    let used = uses.first().and_then(in_use);
    let anyway = used.is_some();
    asked.note(|told| told.in_use = used);
    let began = firmware::update(&caller, vec![role], version, anyway).await?;
    asked.note(|told| told.began = Some(began));
    // the steps say the rest
    Ok(String::new())
}

impl FirmwareView {
    /// What the request of an update that starts now learns.
    fn start(&mut self) -> Asked {
        self.asked = Asked::default();
        self.asked.clone()
    }
}

/// What there is to show now: the device, the session's `updates` and what the panel's own request `told`.
fn seen(device: &DevicePanel<Firmware>, updates: &Firmwares, told: &Told) -> Seen {
    let firmware = device.model();
    let update = updates.update_of(&device.place().role);
    let progress = update.and_then(|update| Progress::of(&update.stage));
    let is_under_way = updates.is_updating() && progress.as_ref().is_some_and(|now| matches!(now.stage, Stage::Waiting | Stage::At(_)));
    // The panel's own update began, and the session's word of it is on its way.
    let is_beginning = told.began.is_some_and(|began| updates.last().is_none_or(|last| last.0 < began.0));
    let is_asking = device.is_waiting(UPDATE) || is_beginning;
    let mut seen = Seen {
        cannot: firmware.why_not(updates.cannot()).map(str::to_owned),
        device: device.state(),
        running: firmware.version().cloned(),
        look: if device.is_waiting(LOOK) { Latest::Asked } else { updates.latest() },
        // the last update is over once the next one is asked for
        progress: if is_asking { Some(Progress::default()) } else { progress },
        is_updating: is_asking || is_under_way,
        is_other_updating: updates.is_updating() && !is_under_way,
        in_use: told.in_use.clone().filter(|_| device.is_waiting(UPDATE)),
    };
    if seen.is_failure_over() {
        seen.progress = None;
    }
    seen
}

/// The card with what matters most at its foot.
fn card<'a>(ui: &Ui, device: &'a DevicePanel<Firmware>, seen: &'a Seen) -> DeviceCard<'a> {
    let card = device.card(ui);
    if seen.is_updating {
        let card = card.state(State::busy("updating"));
        let is_untouched = seen
            .progress
            .as_ref()
            .is_none_or(|now| matches!(now.stage, Stage::Waiting | Stage::At(Step::Check)));
        return match &seen.in_use {
            Some(used) => card.warning(used, "The update ends that. Nothing is written yet."),
            None if is_untouched => card.note("Nothing is written yet."),
            None => card.note("Plug VBUS is off until the dongle is back."),
        };
    }
    if let Some(stopped) = seen.failure() {
        return card.trouble(&stopped.why, &stopped.next);
    }
    match (&seen.device, &seen.cannot, &seen.look) {
        (State::Ready, Some(why), _) => card.note(why),
        (State::Ready, None, Latest::Unknown(why)) => card.warning("Could not check.", why),
        _ => card,
    }
}

/// The versions, the button and the steps; gives back what was pressed.
fn section(ui: &mut Ui, seen: &Seen) -> Option<Press> {
    let offer = seen.offer();
    let (fact, state) = fact(seen);
    let button = PanelButton::new(offer.label, offer.about).state(offer.state);
    let head = Section::new(sign::UPDATE, "Version").fact(&fact).state(state);
    let (button, ()) = head.show_with(
        ui,
        |ui| ui.add(button),
        |ui| {
            versions(ui, seen);
            if let Some(now) = &seen.progress {
                steps(ui, now, seen);
            } else if seen.newer().is_some() {
                steps(ui, &Progress::default(), seen);
            }
        },
    );
    offer.press.filter(|_| button.clicked())
}

/// The word after the section's name, and its state.
fn fact(seen: &Seen) -> (String, State) {
    let quiet = |fact: &str| (fact.to_owned(), State::Ready);
    if seen.is_updating || seen.cannot.is_some() {
        return quiet("");
    }
    if let Latest::Unknown(why) = &seen.look {
        return ("could not check".to_owned(), State::warning("could not check", why.as_str()));
    }
    if seen.is_latest() {
        return quiet("up to date");
    }
    match seen.newer().and_then(|release| release.takes) {
        Some(takes) => quiet(&format!("about {} s", takes.get())),
        None => quiet(""),
    }
}

/// The version `version` in a value's place.
fn running(version: Option<String>) -> Number {
    Number::text(version, "")
}

/// The version that runs and the latest one.
fn versions(ui: &mut Ui, seen: &Seen) {
    row(ui, "runs", |ui| {
        let about = "The version the dongle runs, as it tells it.";
        ui.add(Value::new("runs", about, running(seen.running.as_ref().map(version_text))).state(seen.device.clone()));
    });
    if seen.cannot.is_some() {
        return;
    }
    let latest = match &seen.look {
        Latest::Found(release) => Number::text(Some(version_text(&release.version)), release.published.as_str()),
        Latest::Unknown(_) => Number::text(None::<String>, "offline"),
        Latest::Unasked | Latest::Asked => Number::text(None::<String>, ""),
    };
    row(ui, "latest", |ui| {
        ui.add(Value::new("latest", "The project's latest release and its day.", latest).state(seen.device.clone()));
        if seen.is_latest() {
            Tip::new("Nothing to do")
                .text("The dongle runs the latest release.")
                .show(ui.muted_label("nothing to do"));
        } else if let Some(release) = seen.newer().filter(|release| !release.notes.is_empty()) {
            Tip::new("What is new").text(release.notes.join("\n")).show(ui.muted_label("what is new"));
        }
    });
}

/// The four steps and how much of the image is written.
fn steps(ui: &mut Ui, now: &Progress, seen: &Seen) {
    let about = "Check: the release, its signature and the board. Restart: the dongle goes into its bootloader. \
                 Write: the image goes into the flash. Back: the new firmware answers.";
    let mut names = STEPS;
    let (done, state) = match &now.stage {
        Stage::Failed(failure) => {
            let done = place(failure.step);
            if let Some(name) = names.get_mut(done) {
                *name = FAILED;
            }
            (done, State::trouble(FAILED, failure.to_string()))
        }
        Stage::Done(_) => (names.len(), State::Ready),
        // it keeps its old firmware, as one before it failed
        Stage::NotStarted => (0, State::Ready),
        _ if !seen.is_updating => (0, seen.device.clone()),
        Stage::At(step) => (place(*step), busy(now)),
        Stage::Waiting => (0, busy(now)),
    };
    ui.horizontal(|ui| {
        ui.add(Steps::new("Update steps", about, &names, done).with_names().state(state));
        if let Some(written) = now.written_text() {
            Tip::new("Written").text("How much of the image is in the flash.").show(ui.muted_label(written));
        }
    });
}

/// The place of `step` in [STEPS].
fn place(step: Step) -> usize {
    match step {
        Step::Check => 0,
        Step::Restart => 1,
        Step::Write => 2,
        Step::Back => 3,
    }
}
