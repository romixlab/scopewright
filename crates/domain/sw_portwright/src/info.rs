//! What a Portwright says of itself: its board, firmware, last reset and counters, and the label the person gave it.

use crate::pins::{CHANGES_MIN, Pins};
use portwright_api::BoardVariant;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_board_info::{BoardSummaryOwned, RevisionSource};
use ww_counters::CountersInfoOwned;
use ww_firmware_info::{BuildProfileOwned, DateTime, FirmwareSummaryOwned, GitInfoOwned, ResetCause, ResetRecordOwned};
use ww_si::units::Boot;
use ww_si::{Bytes, Count};
use ww_user_info::{MAX_NAME_LEN, MAX_NOTES_LEN, UserInfoCaps};

/// The hex digits of a commit that are shown.
const COMMIT_DIGITS: usize = 7;

/// What the device last said of itself, by the sections of the Device panel.
#[derive(Debug, Clone, Default)]
pub struct Info {
    /// Which board it is.
    pub board: Board,
    /// The firmware that runs.
    pub firmware: Option<FirmwareSummaryOwned>,
    /// Why and how often it started.
    pub starts: Starts,
    /// The name and the notes the person gave it.
    pub label: Label,
    /// How much room its counters take.
    pub counters: Option<CountersInfoOwned>,
}

/// Which board it is and what its contacts carry.
#[derive(Debug, Clone, Default)]
pub struct Board {
    /// Its name, revision and serial number.
    pub summary: Option<BoardSummaryOwned>,
    /// Which of the Portwright boards, and what lights a contact; the rest of the pins is not read.
    pub pins: Pins,
}

/// Why and how often the device started.
#[derive(Debug, Clone, Default)]
pub struct Starts {
    /// Why it last reset, and what is left of a crash.
    pub last_reset: Option<ResetRecordOwned>,
    /// How often it started.
    pub boots: Option<Count<Boot, u32>>,
}

/// What the person wrote on the device.
#[derive(Debug, Clone, Default)]
pub struct Label {
    /// How long a name and notes it keeps, and whether they outlast its power.
    pub limits: Option<UserInfoCaps>,
    /// The name; empty without one.
    pub name: Option<String>,
    /// The notes.
    pub notes: Option<String>,
}

impl Model for Info {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .follow("plug", &["vbus", "data"], CHANGES_MIN)
            .follow("plug.pd", &["state"], CHANGES_MIN)
            .follow("header", &["vbus_sw", "relay", "io_function"], CHANGES_MIN)
            .follow("sbu", &["function"], CHANGES_MIN)
            .read("device.variant")
            .read("device.board.BOARD")
            .read("device.firmware.FIRMWARE")
            .call("device.last_reset.last_reset")
            .call("device.last_reset.boot_count")
            .read("device.label.CAPABILITIES")
            .read("device.label.name")
            .read("device.label.notes")
            .read("device.counters.INFO"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        self.board.take(value)?;
        self.starts.take(value)?;
        self.label.take(value)?;
        match value.name.as_str() {
            "device.firmware.FIRMWARE" => self.firmware = Some(value.read()?),
            "device.counters.INFO" => self.counters = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Board {
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        if value.name == "device.board.BOARD" {
            self.summary = Some(value.read()?);
        }
        self.pins.take(value)
    }
}

impl Starts {
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "device.last_reset.last_reset" => self.last_reset = Some(value.read()?),
            "device.last_reset.boot_count" => self.boots = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Label {
    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "device.label.CAPABILITIES" => self.limits = Some(value.read()?),
            "device.label.name" => self.name = Some(value.read()?),
            "device.label.notes" => self.notes = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Info {
    /// The longest name the device keeps.
    pub fn name_max(&self) -> Bytes<u16> {
        self.label.limits.as_ref().map_or(MAX_NAME_LEN, |label| Bytes::new(u16::from(label.name_max.get())))
    }

    /// The longest notes the device keeps.
    pub fn notes_max(&self) -> Bytes<u16> {
        self.label.limits.as_ref().map_or(MAX_NOTES_LEN, |label| Bytes::new(label.notes_max.get()))
    }

    /// Whether the name and the notes outlast the device's power; `false` until it has said so.
    pub fn is_label_kept(&self) -> bool {
        self.label.limits.as_ref().is_some_and(|label| label.persistent)
    }

    /// The serial number; `None` for a device without one too.
    pub fn serial(&self) -> Option<&str> {
        self.board.summary.as_ref().map(|board| board.serial.as_str()).filter(|serial| !serial.is_empty())
    }

    /// The board and its revision: `Portwright B153 rev B`, and `assumed` where nothing on the board told it.
    pub fn board_words(&self) -> Option<String> {
        let board = self.board.summary.as_ref()?;
        let source = match board.revision_source {
            RevisionSource::Assumed => ", assumed",
            RevisionSource::Provisional => ", provisional",
            _ => "",
        };
        Some(format!("{}{source}", sw_tree::typed::board_kind(board)))
    }

    /// Which hub the board has.
    pub fn variant_words(&self) -> Option<&'static str> {
        self.board.pins.variant.map(|variant| match variant {
            BoardVariant::Main => "Main, 2-port hub",
            BoardVariant::Plus => "Plus, 4-port hub",
            _ => "hub not recognised",
        })
    }

    /// The version that runs: `0.25.0`.
    pub fn version(&self) -> Option<String> {
        self.firmware.as_ref().map(|firmware| format!("{:?}", firmware.version))
    }

    /// How the firmware was built: `release, commit a1b2c3d, 2026-12-09`.
    pub fn build(&self) -> Option<String> {
        let firmware = self.firmware.as_ref()?;
        let profile = match &firmware.profile {
            BuildProfileOwned::Release => "release",
            BuildProfileOwned::Debug => "debug",
            BuildProfileOwned::Other(name) => name.as_str(),
            _ => "unknown profile",
        };
        let commit = firmware.git.as_ref().map(commit);
        let built = firmware.built.as_ref().map(date);
        let parts = [Some(profile.to_owned()), commit, built];
        Some(parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
    }

    /// Why the device last reset, in words.
    pub fn reset_words(&self) -> Option<&'static str> {
        self.starts
            .last_reset
            .as_ref()
            .map(|record| failure(record.cause).unwrap_or_else(|| planned(record.cause)))
    }

    /// Whether the last reset was a failure: a crash, the watchdog or a supply that sagged.
    pub fn has_failed(&self) -> bool {
        self.starts.last_reset.as_ref().is_some_and(|record| failure(record.cause).is_some())
    }

    /// What is left of the last crash and how old it is; `None` without one.
    pub fn crash(&self) -> Option<String> {
        let record = self.starts.last_reset.as_ref()?;
        let what = match (record.message.as_str(), &record.fault) {
            ("", None) => return None,
            ("", Some(_)) => "A hardware fault without a message.",
            (message, _) => message,
        };
        Some(match record.boots_since_crash.get() {
            0 => what.to_owned(),
            1 => format!("One start ago: {what}"),
            starts => format!("{starts} starts ago: {what}"),
        })
    }

    /// The words of memory the counters take, and how many there are for them: `12 of 256`.
    pub fn counters_room(&self) -> Option<String> {
        let memory = self.counters.as_ref()?.ram;
        Some(format!("{} of {}", memory.used_words.get(), memory.capacity_words.get()))
    }
}

/// `commit a1b2c3d`, and whether it was changed since.
fn commit(git: &GitInfoOwned) -> String {
    let whole: String = git.commit.iter().map(|byte| format!("{byte:02x}")).collect();
    let digits: String = whole.chars().take(COMMIT_DIGITS).collect();
    let changed = if git.dirty { " with changes" } else { "" };
    format!("commit {digits}{changed}")
}

/// The day of `at`: `2026-12-09`.
fn date(at: &DateTime) -> String {
    let day = &at.date;
    format!("{:04}-{:02}-{:02}", day.year.year(), day.month.get().value(), day.day.get().value())
}

/// A cause that is a failure, in words.
fn failure(cause: ResetCause) -> Option<&'static str> {
    match cause {
        ResetCause::Brownout => Some("supply too low"),
        ResetCause::Watchdog => Some("watchdog"),
        ResetCause::Lockup => Some("processor locked up"),
        ResetCause::Fault => Some("hardware fault"),
        ResetCause::Panic => Some("firmware panic"),
        _ => None,
    }
}

/// Any other cause, in words.
fn planned(cause: ResetCause) -> &'static str {
    match cause {
        ResetCause::PowerOn => "power on",
        ResetCause::Pin => "reset pin",
        ResetCause::Software => "asked for",
        ResetCause::Updated => "firmware update",
        _ => "not known",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::SbuFunction;
    use wire_weaver::shrink_wrap::{MaxLen, UNib32};
    use ww_firmware_info::VersionOwned;
    use ww_user_info::{NameMax, NotesMax};

    fn record(cause: ResetCause, message: &str, starts: u32) -> ResetRecordOwned {
        ResetRecordOwned {
            cause,
            build_id: MaxLen::new_unchecked(Vec::new()),
            uptime: None,
            fault: None,
            stack: MaxLen::new_unchecked(Vec::new()),
            message: MaxLen::new_unchecked(message.to_owned()),
            boots_since_crash: Count::new(starts),
        }
    }

    fn after(record: ResetRecordOwned) -> Info {
        Info {
            starts: Starts { last_reset: Some(record), boots: None },
            ..Info::default()
        }
    }

    #[test]
    fn a_crash_is_a_failure_and_a_power_on_is_not() {
        let crashed = after(record(ResetCause::Panic, "index out of bounds", 0));
        assert_eq!(crashed.reset_words(), Some("firmware panic"));
        assert!(crashed.has_failed());
        assert_eq!(crashed.crash().as_deref(), Some("index out of bounds"));
        let started = after(record(ResetCause::PowerOn, "", 0));
        assert_eq!(started.reset_words(), Some("power on"));
        assert!(!started.has_failed());
        assert_eq!(started.crash(), None);
    }

    #[test]
    fn an_older_crash_says_how_old_it_is() {
        let info = after(record(ResetCause::PowerOn, "index out of bounds", 3));
        assert!(!info.has_failed());
        assert_eq!(info.crash().as_deref(), Some("3 starts ago: index out of bounds"));
    }

    #[test]
    fn a_build_names_its_commit() {
        let git = GitInfoOwned {
            commit: MaxLen::new_unchecked(vec![0xa1, 0xb2, 0xc3, 0xd4, 0xe5]),
            dirty: true,
        };
        let version = VersionOwned {
            major: UNib32(0),
            minor: UNib32(25),
            patch: UNib32(1),
            pre: None,
            build: None,
        };
        let firmware = FirmwareSummaryOwned {
            name: MaxLen::new_unchecked("portwright".to_owned()),
            version,
            git: Some(git),
            built: None,
            profile: BuildProfileOwned::Release,
        };
        let told = Value::of("device.firmware.FIRMWARE", None, &firmware).expect("a summary");
        let mut info = Info::default();
        info.take(&told).expect("a summary");
        assert_eq!(info.version().as_deref(), Some("0.25.1"));
        assert_eq!(info.build().as_deref(), Some("release, commit a1b2c3d with changes"));
    }

    #[test]
    fn a_label_is_as_long_as_any_device_keeps_until_this_one_says() {
        let mut info = Info::default();
        assert_eq!(info.name_max().get(), MAX_NAME_LEN.get());
        let told = UserInfoCaps {
            name_max: NameMax::bounded(12),
            notes_max: NotesMax::bounded(0),
            persistent: true,
        };
        info.take(&Value::of("device.label.CAPABILITIES", None, &told).expect("the limits"))
            .expect("the limits");
        assert_eq!((info.name_max().get(), info.notes_max().get()), (12, 0));
        assert!(info.is_label_kept());
    }

    #[test]
    fn a_name_is_taken_as_text() {
        let mut info = Info::default();
        info.take(&Value::of("device.label.name", None, &"bench 2".to_owned()).expect("a name"))
            .expect("a name");
        assert_eq!(info.label.name.as_deref(), Some("bench 2"));
    }

    #[test]
    fn what_a_contact_carries_is_taken_with_the_board() {
        let mut info = Info::default();
        info.take(&Value::of("sbu.function", None, &SbuFunction::Swd).expect("a function"))
            .expect("a function");
        info.take(&Value::of("device.variant", None, &BoardVariant::Plus).expect("a board"))
            .expect("a board");
        assert_eq!(info.board.pins.sbu, Some(SbuFunction::Swd));
        assert_eq!(info.variant_words(), Some("Plus, 4-port hub"));
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of("device.board.BOARD", None, &7_u8).expect("a byte");
        assert!(Info::default().take(&wrong).is_err());
    }
}
