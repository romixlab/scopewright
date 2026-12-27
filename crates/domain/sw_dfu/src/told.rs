//! The updates as the command API tells them, and read back from it: a panel shows what `firmware.status` says.

use sw_api_types::RoleOwned;
use sw_firmware_api::{
    DeviceUpdateOwned, DeviceUseOwned, FirmwareReleaseOwned, FirmwareStatusOwned, FlashLeft, LatestFirmwareOwned, UPDATE_DEVICES_MAX,
    UpdateStageOwned, UpdateStep,
};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

use crate::{Desk, Flash, Latest, Listed, Progress, Release, Stage, Step, Stopped, read_version, version_text};

/// `text` cut at a character to a field of `N` bytes: a reason or a name from outside may be longer.
pub fn cut<const N: usize>(mut text: String) -> MaxLen<String, N> {
    text.truncate(text.floor_char_boundary(N));
    MaxLen::new(text).expect("it was cut to the limit")
}

/// What `firmware.status` answers of `desk`; `cannot` is why this session updates no device.
pub fn status(desk: &Desk, cannot: Option<&str>) -> FirmwareStatusOwned {
    let mut updates: Vec<_> = desk.updates().iter().map(device).collect();
    updates.truncate(UPDATE_DEVICES_MAX);
    FirmwareStatusOwned {
        cannot: cannot.map(|why| cut(why.to_owned())),
        latest: latest(desk.latest()),
        is_updating: desk.is_updating(),
        last: desk.last(),
        updates: MaxLen::new(updates).expect("it was cut to the limit"),
    }
}

/// What `used` records or drives, after the name of its device: "is recorded and drives plug VBUS, the relay". `None` for
/// one that an update cuts off from nothing.
pub fn in_use(used: &DeviceUseOwned) -> Option<String> {
    let drives: Vec<&str> = used.drives.iter().map(|drive| drive.as_str()).collect();
    let parts = [
        used.is_recorded.then(|| "is recorded".to_owned()),
        (!drives.is_empty()).then(|| format!("drives {}", drives.join(", "))),
        used.untold.as_ref().map(|why| format!("does not tell what it drives ({})", why.as_str())),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" and "))
}

fn latest(latest: Latest) -> LatestFirmwareOwned {
    match latest {
        Latest::Unasked => LatestFirmwareOwned::Unasked,
        Latest::Asked => LatestFirmwareOwned::Asked,
        Latest::Found(release) => LatestFirmwareOwned::Found(told_release(release.clipped())),
        Latest::Unknown(why) => LatestFirmwareOwned::NotFound { why: cut(why) },
    }
}

/// `release`, clipped, as the API tells it.
fn told_release(release: Release) -> FirmwareReleaseOwned {
    FirmwareReleaseOwned {
        version: cut(version_text(&release.version)),
        published: cut(release.published),
        notes: MaxLen::new(release.notes.into_iter().map(cut).collect()).expect("a clipped release has no more notes"),
        takes: release.takes,
    }
}

fn device(listed: &Listed) -> DeviceUpdateOwned {
    DeviceUpdateOwned {
        role: RoleOwned(cut(listed.target.role.clone())),
        serial: cut(listed.target.serial.clone()),
        version: cut(listed.version.clone()),
        stage: stage(listed.run.now()),
    }
}

fn stage(progress: Progress) -> UpdateStageOwned {
    let Progress { stage, written, size } = progress;
    match stage {
        Stage::Waiting => UpdateStageOwned::Waiting,
        Stage::At(step) => UpdateStageOwned::At { step: told_step(step), written, size },
        Stage::Done(version) => UpdateStageOwned::Done { version: cut(version) },
        Stage::Failed(Stopped { step, flash, why, next }) => UpdateStageOwned::Failed {
            step: told_step(step),
            flash: told_flash(flash),
            why: cut(why),
            next: cut(next),
        },
        Stage::NotStarted => UpdateStageOwned::NotStarted,
    }
}

fn told_step(step: Step) -> UpdateStep {
    match step {
        Step::Check => UpdateStep::Check,
        Step::Restart => UpdateStep::Restart,
        Step::Write => UpdateStep::Write,
        Step::Back => UpdateStep::Back,
    }
}

fn told_flash(flash: Flash) -> FlashLeft {
    match flash {
        Flash::Untouched => FlashLeft::Untouched,
        Flash::Partial => FlashLeft::Partial,
        Flash::Written => FlashLeft::Written,
    }
}

impl Release {
    /// The release as `firmware.status` told it; `None` for a version that cannot be read.
    pub fn of(told: &FirmwareReleaseOwned) -> Option<Self> {
        Some(Self {
            version: read_version(&told.version)?,
            published: told.published.to_string(),
            notes: told.notes.iter().map(|note| note.as_str().to_owned()).collect(),
            takes: told.takes,
        })
    }
}

impl Latest {
    /// What `firmware.status` told of the latest release.
    pub fn of(told: &LatestFirmwareOwned) -> Self {
        match told {
            LatestFirmwareOwned::Unasked => Self::Unasked,
            LatestFirmwareOwned::Asked => Self::Asked,
            LatestFirmwareOwned::Found(release) => {
                let unread = || Self::Unknown(format!("Its version cannot be read: {}", release.version.as_str()));
                Release::of(release).map_or_else(unread, Self::Found)
            }
            LatestFirmwareOwned::NotFound { why } => Self::Unknown(why.to_string()),
            LatestFirmwareOwned::Unknown(_) => Self::Unknown("This version of the app cannot read the answer.".to_owned()),
        }
    }
}

impl Progress {
    /// How far the device of `stage` is; `None` for a stage or a step of a later version.
    pub fn of(stage: &UpdateStageOwned) -> Option<Self> {
        let (written, size) = match stage {
            UpdateStageOwned::At { written, size, .. } => (*written, *size),
            _ => (Bytes::default(), None),
        };
        let stage = match stage {
            UpdateStageOwned::Waiting => Stage::Waiting,
            UpdateStageOwned::At { step, .. } => Stage::At(read_step(*step)?),
            UpdateStageOwned::Done { version } => Stage::Done(version.to_string()),
            UpdateStageOwned::Failed { step, flash, why, next } => Stage::Failed(Stopped {
                step: read_step(*step)?,
                flash: read_flash(*flash)?,
                why: why.to_string(),
                next: next.to_string(),
            }),
            UpdateStageOwned::NotStarted => Stage::NotStarted,
            UpdateStageOwned::Unknown(_) => return None,
        };
        Some(Self { stage, written, size })
    }
}

fn read_step(step: UpdateStep) -> Option<Step> {
    Some(match step {
        UpdateStep::Check => Step::Check,
        UpdateStep::Restart => Step::Restart,
        UpdateStep::Write => Step::Write,
        UpdateStep::Back => Step::Back,
        UpdateStep::Unknown(_) => return None,
    })
}

fn read_flash(flash: FlashLeft) -> Option<Flash> {
    Some(match flash {
        FlashLeft::Untouched => Flash::Untouched,
        FlashLeft::Partial => Flash::Partial,
        FlashLeft::Written => Flash::Written,
        FlashLeft::Unknown(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Failure, Target};
    use std::sync::Arc;
    use ww_firmware_info::VersionOwned;

    fn release() -> Release {
        Release {
            version: VersionOwned::new(0, 25, 0),
            published: "9 Dec 2026".to_owned(),
            notes: vec!["The relay holds.".to_owned()],
            takes: None,
        }
    }

    #[test]
    fn every_stage_is_read_back_as_it_was_told() {
        let failure = Failure {
            step: Step::Write,
            cause: crate::Cause::Updater("no".into()),
            before: Flash::Untouched,
        };
        let size = Some(Bytes::new(2048));
        let stages = [
            Stage::Waiting,
            Stage::Done("0.25.0".to_owned()),
            Stage::Failed(failure.stopped()),
            Stage::NotStarted,
        ];
        let told = stages.map(|stage| Progress { stage, ..Progress::default() });
        let at = Progress { stage: Stage::At(Step::Write), written: Bytes::new(1024), size };
        for progress in told.into_iter().chain([at]) {
            assert_eq!(Progress::of(&stage(progress.clone())), Some(progress));
        }
    }

    #[test]
    fn the_status_tells_the_release_and_the_devices() {
        let desk = Arc::new(Desk::default());
        desk.looked(Ok(release()));
        let target = Target { role: "pw0".to_owned(), serial: "A000".to_owned() };
        let turn = desk.begin(vec![target], release()).expect("the desk is free");
        let told = status(&desk, None);
        assert!(told.is_updating);
        assert!(
            matches!(&told.latest, LatestFirmwareOwned::Found(found) if *found.version == "0.25.0"),
            "{:?}",
            told.latest
        );
        assert_eq!(told.updates.iter().map(|update| update.role.0.as_str()).collect::<Vec<_>>(), ["pw0"]);
        assert_eq!(Latest::of(&told.latest), Latest::Found(release()));
        drop(turn);
        assert_eq!(status(&desk, None).updates[0].stage, UpdateStageOwned::NotStarted);
    }

    #[test]
    fn a_device_in_use_says_for_what() {
        let used = |is_recorded, drives: &[&str], untold: Option<&str>| DeviceUseOwned {
            role: RoleOwned(cut("pw0".to_owned())),
            is_recorded,
            drives: MaxLen::new(drives.iter().map(|drive| cut((*drive).to_owned())).collect()).expect("few"),
            untold: untold.map(|why| cut(why.to_owned())),
        };
        assert_eq!(in_use(&used(false, &[], None)), None);
        let both = in_use(&used(true, &["plug VBUS", "the relay"], None));
        assert_eq!(both.as_deref(), Some("is recorded and drives plug VBUS, the relay"));
        let untold = in_use(&used(false, &[], Some("it left")));
        assert_eq!(untold.as_deref(), Some("does not tell what it drives (it left)"));
    }

    #[test]
    fn a_long_reason_is_cut_at_a_character() {
        let desk = Desk::default();
        desk.looked(Err("é".repeat(1000).into()));
        let LatestFirmwareOwned::NotFound { why } = status(&desk, None).latest else {
            panic!("a reason")
        };
        assert_eq!(why.len(), 512);
    }
}
