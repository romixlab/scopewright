//! What the button of the Firmware panel does now, and why it may do nothing.

use std::sync::Arc;
use sw_dfu::{Firmware, Flash, Progress, Release, Stage, Step, VersionOwned};
use ve_device::State;

/// What the panel knows of the latest release.
#[derive(Debug, Clone, Default)]
pub(super) enum Look {
    /// Nobody asked for it yet.
    #[default]
    Unasked,
    /// It is being looked up.
    Asked,
    /// The latest release.
    Found(Arc<Release>),
    /// It could not be looked up, for this reason.
    Unknown(String),
}

/// What a click on the button does.
#[derive(Debug, Clone)]
pub(super) enum Press {
    /// Looks the latest release up once more.
    Look,
    /// Updates to this release.
    Update(Arc<Release>),
    /// Writes this release once more to a device that waits in its bootloader.
    Finish(Arc<Release>),
}

/// The button of the panel.
#[derive(Debug, Clone)]
pub(super) struct Offer {
    /// Its label.
    pub(super) label: &'static str,
    /// What a click does.
    pub(super) about: &'static str,
    /// Its state, with the reason when it takes no click.
    pub(super) state: State,
    /// What a click does; `None` where it takes none.
    pub(super) press: Option<Press>,
}

/// What the panel shows, taken once per frame.
#[derive(Debug, Clone)]
pub(super) struct Seen {
    /// Why this app cannot update the device at all.
    pub(super) cannot: Option<&'static str>,
    /// How the device stands.
    pub(super) device: State,
    /// The version that runs.
    pub(super) running: Option<VersionOwned>,
    /// The latest release.
    pub(super) look: Look,
    /// How far the last update came; `None` before the first.
    pub(super) progress: Option<Progress>,
    /// Whether that update is under way.
    pub(super) is_updating: bool,
}

/// Why this app cannot update a device with `firmware`; `has_updater` says whether the app links an updater.
pub(super) fn why_not(firmware: &Firmware, has_updater: bool) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some("The desktop app does the update.")
    } else if firmware.has_no_bootloader() {
        Some("This firmware cannot restart into its bootloader.")
    } else if has_updater {
        None
    } else {
        Some("This version of the app cannot update it yet.")
    }
}

impl Seen {
    /// The latest release, where it is newer than what runs.
    pub(super) fn newer(&self) -> Option<&Arc<Release>> {
        match (&self.look, &self.running) {
            (Look::Found(release), Some(running)) if release.is_newer_than(running) => Some(release),
            _ => None,
        }
    }

    /// Whether the device runs the latest release.
    pub(super) fn is_latest(&self) -> bool {
        matches!((&self.look, &self.running), (Look::Found(release), Some(running)) if release.version == *running)
    }

    /// Whether the last update failed in a way that no longer matters: its restart was never sent, or the device runs
    /// the latest release by now.
    pub(super) fn is_failure_over(&self) -> bool {
        let Some(Progress { stage: Stage::Failed(failure), .. }) = &self.progress else {
            return false;
        };
        failure.is_unsent() || self.is_latest()
    }

    /// The release to write once more: the last write broke, and the device is still away in its bootloader.
    pub(super) fn half_written(&self) -> Option<&Arc<Release>> {
        let Some(Progress { stage: Stage::Failed(failure), .. }) = &self.progress else {
            return None;
        };
        match (&self.look, &self.device) {
            (Look::Found(release), State::Gone(_)) if failure.flash() == Flash::Partial && !self.is_updating => Some(release),
            _ => None,
        }
    }

    /// What the button does.
    pub(super) fn offer(&self) -> Offer {
        let about = "Plug VBUS is off while the image is written.";
        let update = |state| Offer { label: "Update", about, state, press: None };
        if self.is_updating {
            let about = "Under way. Leave the dongle plugged in.";
            return Offer {
                about,
                ..update(self.progress.as_ref().map_or_else(|| State::busy("checking"), busy))
            };
        }
        if let Some(why) = self.cannot {
            return update(State::not_now(why));
        }
        if let Some(release) = self.half_written() {
            return Offer {
                label: "Try again",
                about: "Writes the image once more. The dongle waits for it in its bootloader.",
                state: State::Ready,
                press: Some(Press::Finish(release.clone())),
            };
        }
        if !matches!(self.device, State::Ready) {
            return update(self.device.clone());
        }
        match &self.look {
            Look::Unasked | Look::Asked => update(State::not_now("The latest release is being looked up.")),
            Look::Unknown(_) => Offer {
                label: "Check again",
                about: "Looks the latest release up once more.",
                state: State::Ready,
                press: Some(Press::Look),
            },
            Look::Found(_) => self.offer_release(update),
        }
    }

    /// The button once the latest release is known.
    fn offer_release(&self, update: impl Fn(State) -> Offer) -> Offer {
        if let Some(release) = self.newer() {
            let has_failed = self.progress.as_ref().is_some_and(|now| matches!(now.stage, Stage::Failed(_)));
            let label = if has_failed { "Try again" } else { "Update" };
            return Offer {
                label,
                press: Some(Press::Update(release.clone())),
                ..update(State::Ready)
            };
        }
        update(State::not_now(if self.running.is_none() {
            "The dongle did not say which version it runs."
        } else if self.is_latest() {
            "It runs the latest release."
        } else {
            "It runs a newer version than the latest release."
        }))
    }
}

/// The step under way as the button and the steps say it: a word, and the share while the image is written.
pub(super) fn busy(now: &Progress) -> State {
    match now.stage {
        Stage::Waiting | Stage::At(Step::Check) => State::busy("checking"),
        Stage::At(Step::Restart) => State::busy("restarting"),
        Stage::At(Step::Write) => {
            let share = now.share().unwrap_or(0.0);
            // rounded down: it says 100 % only once all is written
            State::busy(format!("{} %", (100.0 * share) as u32)).at(share)
        }
        Stage::At(Step::Back) | Stage::Done(_) | Stage::Failed(_) => State::busy("starting"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_dfu::{Cause, Failure, Flash};

    /// The latest release is 0.25.0 and the device runs 0.`minor`.0.
    fn seen(minor: u32) -> Seen {
        let version = VersionOwned::new(0, 25, 0);
        let release = Release {
            version,
            published: "9 Dec 2026".to_owned(),
            notes: Vec::new(),
            takes: None,
        };
        Seen {
            cannot: None,
            device: State::Ready,
            running: Some(VersionOwned::new(0, minor, 0)),
            look: Look::Found(Arc::new(release)),
            progress: None,
            is_updating: false,
        }
    }

    fn why(seen: &Seen) -> String {
        let offer = seen.offer();
        assert!(offer.press.is_none(), "a button that is off does nothing");
        match offer.state {
            State::NotNow(why) | State::Gone(why) | State::Unread(why) => why,
            State::Busy { word, .. } => word,
            other => format!("it takes a click: {other:?}"),
        }
    }

    #[test]
    fn only_a_newer_release_is_offered() {
        assert!(matches!(seen(24).offer().press, Some(Press::Update(_))));
        assert_eq!(why(&seen(25)), "It runs the latest release.");
        assert_eq!(why(&seen(26)), "It runs a newer version than the latest release.");
        assert_eq!(why(&Seen { running: None, ..seen(24) }), "The dongle did not say which version it runs.");
    }

    #[test]
    fn a_button_that_is_off_says_why() {
        let gone = Seen { device: State::gone("The device left."), ..seen(24) };
        assert_eq!(why(&gone), "The device left.");
        let cannot = Seen { cannot: Some("The desktop app does the update."), ..seen(24) };
        assert_eq!(why(&cannot), "The desktop app does the update.");
        assert_eq!(why(&Seen { look: Look::Asked, ..seen(24) }), "The latest release is being looked up.");
        assert!(why_not(&Firmware::default(), false).is_some());
        assert!(why_not(&Firmware::default(), true).is_none());
    }

    #[test]
    fn what_failed_can_be_asked_again() {
        let failure = Failure {
            role: "portwright0".to_owned(),
            step: Step::Check,
            cause: Cause::SumDiffers,
            before: Flash::Untouched,
        };
        let progress = Progress { stage: Stage::Failed(Arc::new(failure)), ..Progress::default() };
        assert_eq!(Seen { progress: Some(progress), ..seen(24) }.offer().label, "Try again");
        let offline = Seen {
            look: Look::Unknown("GitHub did not answer.".to_owned()),
            ..seen(24)
        };
        assert!(matches!(offline.offer().press, Some(Press::Look)));
    }

    #[test]
    fn a_failure_is_over_once_the_latest_release_runs() {
        let failure = Failure {
            role: "portwright0".to_owned(),
            step: Step::Back,
            cause: Cause::SumDiffers,
            before: Flash::Untouched,
        };
        let progress = Some(Progress { stage: Stage::Failed(Arc::new(failure)), ..Progress::default() });
        assert!(!Seen { progress: progress.clone(), ..seen(24) }.is_failure_over());
        assert!(Seen { progress, ..seen(25) }.is_failure_over());
        assert!(!seen(25).is_failure_over());
    }

    #[test]
    fn a_broken_write_is_finished_while_the_device_is_away() {
        let failure = |step| Failure {
            role: "portwright0".to_owned(),
            step,
            cause: Cause::SumDiffers,
            before: Flash::Untouched,
        };
        let after = |step| Seen {
            device: State::gone("The device left."),
            progress: Some(Progress {
                stage: Stage::Failed(Arc::new(failure(step))),
                ..Progress::default()
            }),
            ..seen(24)
        };
        assert!(matches!(after(Step::Write).offer().press, Some(Press::Finish(_))));
        assert_eq!(why(&after(Step::Check)), "The device left.");
        let back = Seen { device: State::Ready, ..after(Step::Write) };
        assert!(matches!(back.offer().press, Some(Press::Update(_))), "it answers, so it is asked to restart");
    }

    #[test]
    fn a_device_that_restarts_stays_under_way() {
        let progress = Some(Progress { stage: Stage::At(Step::Restart), ..Progress::default() });
        let away = Seen {
            device: State::gone("The device left."),
            progress,
            is_updating: true,
            ..seen(24)
        };
        assert_eq!(why(&away), "restarting");
    }
}
