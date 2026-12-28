//! The file of the kept grants: read whole or not at all, and changed by one process at a time.
//!
//! What the file says is checked as untrusted: a line that is not understood makes the whole list unreadable, and a list
//! that does not read grants nothing.

use super::{ChangeError, Entry, Scope, names_one_device};
use crate::policy::is_by_hand;
use core::time::Duration;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use sw_api_types::{Effects, KEPT_GRANTS_MAX, PC_MAX, PROGRAM_NAME_MAX, SessionTime, WallTime, is_hidden, role_is_valid};
use ww_si::Nanos;

/// The list, in the folder given.
const LIST: &str = "grants.json";
/// What a list that did not read is renamed to as a new one begins.
const ASIDE: &str = "grants.json.broken";
/// The file that is locked while the list changes.
const LOCK: &str = "grants.lock";
/// What the file says it is.
const FORMAT: &str = "scopewright grants";
/// The version of the file this build writes and reads.
const VERSION: u32 = 1;
/// The most bytes of the file that are read.
const BYTES_MAX: u64 = 256 << 10;

/// The text of the file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Text {
    format: String,
    version: u32,
    grants: Vec<Line>,
}

/// One grant in the file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    program: String,
    /// The other PC the program runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pc: Option<String>,
    /// The device; without it the grant is for the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<DeviceLine>,
    /// The grant is for the reading of files, and has no effects.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    files: bool,
    /// The names of the effects.
    effects: Vec<String>,
    // spirit-level: allow(exact-units-quantity) the bare number of the file, typed as soon as it is read
    /// Nanoseconds since 1970, UTC.
    given_ns: i64,
    // spirit-level: allow(exact-units-quantity) the bare number of the file, typed as soon as it is read
    #[serde(default, skip_serializing_if = "Option::is_none")]
    used_ns: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceLine {
    key: String,
    role: String,
}

impl Line {
    fn of(entry: &Entry) -> Self {
        let device = entry.scope.device.clone().map(|(key, role)| DeviceLine { key, role });
        Self {
            program: entry.scope.program.clone(),
            pc: entry.scope.pc.clone(),
            device,
            files: entry.scope.files,
            effects: entry.effects.names().map(str::to_owned).collect(),
            given_ns: entry.given.coord.get(),
            used_ns: entry.used.map(|used| used.coord.get()),
        }
    }

    /// Refuses a line that does not say for whom and for which device it is.
    fn names_whom(&self) -> Result<(), String> {
        if !is_plain(&self.program, PROGRAM_NAME_MAX) {
            return Err("a grant names no program".to_owned());
        }
        if self.pc.as_ref().is_some_and(|pc| !is_plain(pc, PC_MAX)) {
            return Err("a grant names no PC".to_owned());
        }
        if self
            .device
            .as_ref()
            .is_some_and(|device| !names_one_device(&device.key) || !role_is_valid(&device.role))
        {
            return Err("a grant names no device by its serial number".to_owned());
        }
        Ok(())
    }

    /// The effects it covers: none for one to read files, and only for that.
    fn covered(&self) -> Result<Effects, String> {
        let mut effects = Effects::NONE;
        for name in &self.effects {
            effects = effects.union(Effects::from_name(name).ok_or("a grant has an effect this version does not know")?);
        }
        if self.files && (self.pc.is_none() || self.device.is_some() || !effects.is_empty()) {
            return Err("a grant to read files is for more than that, or for no other PC".to_owned());
        }
        if effects.is_empty() != self.files || is_by_hand(effects) {
            return Err("a grant is for no effect, or for one a person alone causes".to_owned());
        }
        Ok(effects)
    }

    /// The grant, or why it is none.
    fn entry(self) -> Result<Entry, String> {
        self.names_whom()?;
        let effects = self.covered()?;
        let wall = |nanos| WallTime::new(Nanos::new(nanos));
        Ok(Entry {
            scope: Scope {
                program: self.program,
                pc: self.pc,
                device: self.device.map(|device| (device.key, device.role)),
                files: self.files,
            },
            effects,
            given: wall(self.given_ns),
            used: self.used_ns.map(wall),
        })
    }
}

/// Whether `text` is a name of at most `len_max` bytes without a character that shows as nothing or as something else.
fn is_plain(text: &str, len_max: usize) -> bool {
    !text.is_empty() && text.len() <= len_max && !text.chars().any(|c| c.is_control() || is_hidden(c))
}

/// The list of a folder.
pub(crate) struct Store {
    folder: PathBuf,
    wall_zero: WallTime,
}

impl Store {
    pub(crate) fn new(folder: &Path, wall_zero: WallTime) -> Self {
        Self { folder: folder.to_owned(), wall_zero }
    }

    /// The calendar's time at `now`.
    pub(crate) fn wall(&self, now: SessionTime) -> WallTime {
        WallTime::new(self.wall_zero.coord.saturating_add(now.coord))
    }

    /// The grants; none where there is no file yet.
    ///
    /// # Errors
    ///
    /// Why the file does not read, in words for the person: no grant of it counts.
    pub(crate) fn read(&self) -> Result<Vec<Entry>, String> {
        self.parse().map_err(|why| {
            let file = self.folder.join(LIST);
            format!(
                "The list of what is always allowed does not read, so nothing of it counts: {why}. The file is {}.",
                file.display()
            )
        })
    }

    fn parse(&self) -> Result<Vec<Entry>, String> {
        let Some(text) = bytes(&self.folder.join(LIST)).map_err(|error| error.to_string())? else {
            return Ok(Vec::new());
        };
        let text: Text = serde_json::from_slice(&text).map_err(|error| error.to_string())?;
        if text.format != FORMAT || text.version != VERSION {
            return Err("it is of another version".to_owned());
        }
        if text.grants.len() > KEPT_GRANTS_MAX {
            return Err(format!("it has more than {KEPT_GRANTS_MAX} grants"));
        }
        text.grants.into_iter().map(Line::entry).collect()
    }

    /// Adds `entry`; one that grants the same is there once, as it was. A list that does not read is put aside and a new one
    /// begins. Gives the entry of the list.
    pub(crate) fn add(&self, entry: &Entry, wait_max: Duration) -> Result<Entry, ChangeError> {
        let _turn = self.turn(wait_max)?;
        let mut list = match self.read() {
            Ok(list) => list,
            Err(why) => {
                let aside = std::fs::rename(self.folder.join(LIST), self.folder.join(ASIDE));
                aside.map_err(|error| ChangeError::Disk(format!("{why} It could not be put aside: {error}.")))?;
                Vec::new()
            }
        };
        if let Some(known) = list.iter().find(|known| known.grants_as(entry)) {
            return Ok(known.clone());
        }
        if list.len() >= KEPT_GRANTS_MAX {
            return Err(ChangeError::Full);
        }
        list.push(entry.clone());
        self.write(&list)?;
        Ok(entry.clone())
    }

    /// Takes every grant of what `entry` grants out of the list, whenever it was given.
    pub(crate) fn remove(&self, entry: &Entry, wait_max: Duration) -> Result<(), ChangeError> {
        let _turn = self.turn(wait_max)?;
        let mut list = self.read().map_err(ChangeError::Disk)?;
        list.retain(|known| !known.grants_as(entry));
        self.write(&list)
    }

    /// Notes that a call ran on `entry` at `at`. It never waits, and never brings back a grant that was taken out: one that
    /// cannot be noted now is noted at a later use.
    pub(crate) fn used(&self, entry: &Entry, at: WallTime) {
        let Ok(_turn) = self.turn(Duration::ZERO) else { return };
        let Ok(mut list) = self.read() else { return };
        let Some(known) = list.iter_mut().find(|known| known.grants_as(entry)) else {
            return;
        };
        known.used = Some(at);
        // the time of a use is a hint for the person; the grant itself stands in the file as it was
        self.write(&list).ok();
    }

    fn turn(&self, wait_max: Duration) -> Result<File, ChangeError> {
        sw_paths::take_turn(&self.folder.join(LOCK), wait_max).map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => ChangeError::Busy,
            _ => self.not_written(&error),
        })
    }

    fn write(&self, list: &[Entry]) -> Result<(), ChangeError> {
        let text = Text {
            format: FORMAT.to_owned(),
            version: VERSION,
            grants: list.iter().map(Line::of).collect(),
        };
        let text = serde_json::to_string_pretty(&text).map_err(|error| self.not_written(&error.into()))?;
        sw_paths::write_private(&self.folder.join(LIST), &text).map_err(|error| self.not_written(&error))
    }

    fn not_written(&self, error: &io::Error) -> ChangeError {
        let file = self.folder.join(LIST);
        ChangeError::Disk(format!(
            "The list of what is always allowed was not written: {error}. The file is {}.",
            file.display()
        ))
    }
}

/// The bytes of `file`, which nobody but this person may change; `None` where there is no file.
fn bytes(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let Some(open) = sw_paths::open_own(file)? else {
        return Ok(None);
    };
    let mut text = Vec::new();
    open.take(BYTES_MAX + 1).read_to_end(&mut text)?;
    if u64::try_from(text.len()).is_ok_and(|len| len <= BYTES_MAX) {
        Ok(Some(text))
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "it is too long"))
    }
}
