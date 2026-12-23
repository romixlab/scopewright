//! The Firmware panel: the version that runs, the latest release, and the update to it in four steps (DEV-4).
//!
//! The update runs as one request of the panel. It tells its steps in a [Run], which the panel draws. A step shows as
//! done once the next one has begun, the whole once the device told its new version.

mod offer;

use egui::Ui;
use std::sync::{Arc, Mutex, PoisonError};
use sw_dfu::{Cause, Failure, Firmware, FirmwareUpdater, Progress, Release, Run, Stage, Step, Target, version_text};
use sw_panels::{DeviceCard, DevicePanel, DeviceView, Failed};
use ve_device::{Number, PanelButton, Section, State, Steps, Value, row, sign};
use ve_theme::{Tip, UiExt as _};
use wire_weaver::call::CallError;
use ww_si::Millis;

use offer::{Look, Press, Seen, busy};

sw_panels::role_panel! {
    kind: "device-firmware",
    title: "Firmware",
    about: "The running firmware and its update, one device after another.",
    traits: [("portwright_api", "Dfu")],
    view: FirmwareView,
}

/// The requests of the panel.
const LOOK: &str = "firmware.latest";
const UPDATE: &str = "firmware.update";

/// How often the progress of an update is drawn.
const REDRAW: Millis<u32> = Millis::new(100);
/// The steps by their names.
const STEPS: [&str; 4] = ["check", "restart", "write", "back"];

/// The latest release, shared with the request that looks it up.
#[derive(Debug, Clone, Default)]
struct Latest(Arc<Mutex<Look>>);

impl Latest {
    fn get(&self) -> Look {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set(&self, look: Look) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = look;
    }
}

/// What the person asked for, or the panel itself when it opened.
enum Ask {
    /// The latest release, to be put here.
    Look(Latest),
    /// The update to this release, told here.
    Update(Arc<Release>, Run),
    /// The same for a device that waits in its bootloader since its last update broke.
    Finish(Arc<Release>, Run),
}

/// The Firmware panel.
#[derive(Default)]
struct FirmwareView {
    latest: Latest,
    run: Option<Run>,
}

impl DeviceView for FirmwareView {
    type Model = Firmware;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Firmware>) -> Vec<Ask> {
        let mut asks = Vec::new();
        let seen = self.seen(device);
        if matches!((&seen.look, &seen.device, seen.cannot), (Look::Unasked, State::Ready, None)) {
            asks.push(self.look());
        }
        let pressed = card(ui, device, &seen).show(ui, |ui| section(ui, &seen)).inner;
        match pressed {
            Some(Press::Look) => asks.push(self.look()),
            Some(Press::Update(release)) => {
                asks.push(Ask::Update(release, self.start()));
            }
            Some(Press::Finish(release)) => asks.push(Ask::Finish(release, self.start())),
            None => {}
        }
        if seen.is_updating {
            ui.ctx().request_repaint_after(REDRAW.into());
        }
        asks
    }

    fn send(device: &mut DevicePanel<Firmware>, ask: Ask) {
        // nothing is asked without an updater
        let Some(updater) = sw_dfu::linked() else { return };
        match ask {
            Ask::Look(latest) => device.send(LOOK, |_| async move {
                let (look, said) = match updater.latest().await {
                    Ok(release) => {
                        let said = format!("The latest release is {}.", version_text(&release.version));
                        (Look::Found(Arc::new(release.clipped())), said)
                    }
                    Err(why) => (Look::Unknown(why.to_string()), "The dongle itself is fine.".to_owned()),
                };
                latest.set(look);
                Ok::<_, Failed>(said)
            }),
            Ask::Update(release, run) => device.send(UPDATE, |device| updated(updater, Target::of(device), release, run)),
            Ask::Finish(release, run) => {
                let target = Target::in_bootloader(device.place().role.clone());
                device.send_apart(UPDATE, updated(updater, target, release, run));
            }
        }
    }

    fn stats(firmware: &Firmware) -> Vec<(String, String)> {
        vec![("runs".to_owned(), running(firmware.version().map(version_text)).to_string())]
    }
}

/// Takes `target` to `release` and says how it ended.
async fn updated(updater: &dyn FirmwareUpdater, target: Target, release: Arc<Release>, run: Run) -> Result<String, Failed> {
    match sw_dfu::update(updater, target, &release, &run).await {
        Ok(version) => Ok(format!("It runs {}.", version_text(&version))),
        Err(failure) => Err(Failed::new(failure.to_string())),
    }
}

impl FirmwareView {
    /// The progress of an update that starts now.
    fn start(&mut self) -> Run {
        let run = Run::default();
        self.run = Some(run.clone());
        run
    }

    /// Asks for the latest release.
    fn look(&self) -> Ask {
        self.latest.set(Look::Asked);
        Ask::Look(self.latest.clone())
    }

    /// What there is to show now.
    fn seen(&self, device: &DevicePanel<Firmware>) -> Seen {
        let look = match self.latest.get() {
            // its request has not ended yet, and until then the panel sends no other
            _ if device.is_waiting(LOOK) => Look::Asked,
            // the request ended without an answer: the device left as it was sent
            Look::Asked => Look::Unknown("The question was not sent.".to_owned()),
            look => look,
        };
        let firmware = device.model();
        let mut seen = Seen {
            cannot: firmware.why_not(sw_dfu::linked().is_some()),
            device: device.state(),
            running: firmware.version().cloned(),
            look,
            progress: self.run.as_ref().map(Run::now),
            is_updating: device.is_waiting(UPDATE),
        };
        if seen.is_failure_over() {
            seen.progress = None;
        }
        seen
    }
}

/// The card with what matters most at its foot.
fn card<'a>(ui: &Ui, device: &'a DevicePanel<Firmware>, seen: &'a Seen) -> DeviceCard<'a> {
    let card = device.card(ui);
    if seen.is_updating {
        let is_untouched = seen.progress.as_ref().is_none_or(|now| match now.stage {
            // a device that is still there did not restart: the person may not have said yes
            Stage::Waiting | Stage::At(Step::Check | Step::Restart) => matches!(seen.device, State::Ready),
            _ => false,
        });
        let note = if is_untouched {
            "Nothing is written yet."
        } else {
            "Plug VBUS is off until the dongle is back."
        };
        return card.state(State::busy("updating")).note(note);
    }
    if seen.half_written().is_some() {
        return card.trouble("The image is not whole.", "The dongle waits in its bootloader for another try.");
    }
    match (&seen.device, seen.cannot, &seen.look) {
        (State::Ready, Some(why), _) => card.note(why),
        (State::Ready, None, Look::Unknown(why)) => card.warning("Could not check.", why),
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
    if let Look::Unknown(why) = &seen.look {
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
        Look::Found(release) => Number::text(Some(version_text(&release.version)), release.published.as_str()),
        Look::Unknown(_) => Number::text(None::<String>, "offline"),
        Look::Unasked | Look::Asked => Number::text(None::<String>, ""),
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
    let about = "Check: the connection and the sum of the image. Restart: the dongle goes into its bootloader. \
                 Write: the image goes into the flash. Back: the new firmware answers.";
    let mut names = STEPS;
    let (done, state) = match &now.stage {
        Stage::Failed(failure) => {
            let done = place(failure.step);
            let word = failed_word(failure);
            if let Some(name) = names.get_mut(done) {
                *name = word;
            }
            (done, State::trouble(word, failure.to_string()))
        }
        Stage::Done(_) => (names.len(), State::Ready),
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

/// What stands in place of the name of the step that failed.
fn failed_word(failure: &Failure) -> &'static str {
    match failure.cause {
        Cause::SumDiffers => "differs",
        Cause::Restart(CallError::Api(_)) => "refused",
        Cause::Restart(_) | Cause::OtherVersion { .. } | Cause::Updater(_) => "failed",
    }
}
