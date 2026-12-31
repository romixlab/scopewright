//! What this PC keeps of each port a terminal opened (UART-6): the line settings that worked, how the terminal sends
//! and shows, and which one was opened last. By a name of the port that stays the same when it is plugged in again.
//!
//! A change counts at once ([KeptPorts::change]) and is written by [KeptPorts::save], which may block. A project
//! keeps none of it: another PC has other devices.

use crate::line::{self, DATA_BITS, MODES, PARITIES, STOP_BITS};
use crate::send::LineEnding;
use exact_units::Millis;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use ww_si::prefix::{Milli, One};
use ww_si::units::Char;
use ww_si::{Count, Fixed, Overflow, Prefix, Rounding, Volt};
use ww_uart::{Baud, UartConfig};

/// Most ports kept; the one opened longest ago goes first.
pub const KEPT_PORTS_MAX: usize = 256;

/// Most bytes read of the file: far more than [KEPT_PORTS_MAX] ports take.
const FILE_BYTES_MAX: u64 = 1024 * 1024;

/// What a file that does not read is called from then on, after its own name.
const BROKEN: &str = ".broken";

/// The name a shell on this PC is kept by; the name of a port has a slash.
pub const SHELL: &str = "shell";

/// Why what is kept was not read or written.
#[derive(Debug)]
pub enum KeptPortsError {
    /// The file.
    File(io::Error),
    /// Its text is not this file's.
    Format(serde_json::Error),
}

impl core::fmt::Display for KeptPortsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(error) => write!(f, "the settings of the serial ports are not kept: {error}"),
            Self::Format(error) => {
                write!(f, "the file of the serial ports' settings does not read, and is kept beside as {BROKEN}: {error}")
            }
        }
    }
}

impl core::error::Error for KeptPortsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Format(error) => Some(error),
        }
    }
}

/// How a terminal sends what is typed and shows what comes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// What Enter sends, and what ends each line pasted.
    pub ending: LineEnding,
    /// What is typed shows too, for a device that does not send it back.
    pub echo: bool,
    /// The time stands before each line.
    pub stamps: bool,
    /// What comes shows as hex bytes.
    pub hex: bool,
    /// How long the port rests after each line sent, for a device that reads slowly.
    pub line_delay: Millis<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ending: LineEnding::Cr,
            echo: false,
            stamps: false,
            hex: false,
            line_delay: Millis::new(0),
        }
    }
}

/// The line settings of a port, as the file has them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct KeptLine {
    baud: Fixed<ww_si::units::Baud, One, u32>,
    data: String,
    parity: String,
    stop: String,
    mode: String,
    #[serde(default)]
    prevent_back_feed: bool,
    #[serde(default)]
    io_level: Option<Fixed<ww_si::units::Volt, Milli, u32>>,
    idle_chars: Count<Char, u8>,
}

/// The one of `all` that `name` gives the name `wanted`.
fn named<T: Copy>(all: &[T], wanted: &str, name: impl Fn(T) -> String) -> Option<T> {
    all.iter().copied().find(|each| name(*each) == wanted)
}

impl KeptLine {
    /// `config` as it is kept; `None` for a rate that is no whole number of baud.
    fn of(config: &UartConfig) -> Option<Self> {
        let level = |level: &Volt| level.to_in::<u32>(Prefix::Milli, Rounding::NearestEven, Overflow::Checked);
        Some(Self {
            baud: Fixed::new(config.baud_rate.to_in::<u32>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked)?),
            data: line::data_name(config.data_bits),
            parity: line::parity_name(config.parity).to_owned(),
            stop: line::stop_name(config.stop_bits),
            mode: line::mode_name(config.mode).to_owned(),
            prevent_back_feed: config.prevent_back_feed,
            io_level: config.io_level.as_ref().and_then(level).map(Fixed::new),
            idle_chars: config.idle_chars,
        })
    }

    /// The settings it stands for; `None` for a name this version does not know.
    fn config(&self) -> Option<UartConfig> {
        Some(UartConfig {
            baud_rate: Baud::base(self.baud.get()),
            data_bits: named(&DATA_BITS, &self.data, line::data_name)?,
            parity: named(&PARITIES, &self.parity, |parity| line::parity_name(parity).to_owned())?,
            stop_bits: named(&STOP_BITS, &self.stop, line::stop_name)?,
            mode: named(&MODES, &self.mode, |mode| line::mode_name(mode).to_owned())?,
            prevent_back_feed: self.prevent_back_feed,
            io_level: self.io_level.map(|level| Volt::milli(level.get())),
            idle_chars: self.idle_chars,
        })
    }
}

/// What is kept of one port.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptPort {
    #[serde(default)]
    line: Option<KeptLine>,
    /// How its terminal sends and shows.
    #[serde(default)]
    pub options: Options,
    /// Its place in the order the ports were opened: the highest was opened last.
    #[serde(default)]
    // spirit-level: allow(exact-units-plain-number) an order, which counts nothing
    opened: u64,
}

impl KeptPort {
    /// The line settings that worked last; `None` before any did.
    #[must_use]
    pub fn line(&self) -> Option<UartConfig> {
        self.line.as_ref()?.config()
    }

    /// Keeps `config`, which the port took.
    pub fn set_line(&mut self, config: &UartConfig) {
        if let Some(line) = KeptLine::of(config) {
            self.line = Some(line);
        }
    }
}

/// The file's text.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Text {
    #[serde(default)]
    ports: BTreeMap<String, KeptPort>,
}

impl Text {
    /// Keeps `port` as `name`; past [KEPT_PORTS_MAX] the one opened longest ago goes.
    fn keep(&mut self, name: &str, port: KeptPort) {
        self.ports.insert(name.to_owned(), port);
        while self.ports.len() > KEPT_PORTS_MAX {
            let oldest = self.ports.iter().min_by_key(|(_, port)| port.opened).map(|(name, _)| name.clone());
            let Some(oldest) = oldest else { return };
            self.ports.remove(&oldest);
        }
    }
}

/// What this PC keeps of the ports, in memory and, where there is a file, in that.
#[derive(Debug, Default)]
pub struct KeptPorts {
    held: Mutex<Text>,
    /// The ports changed since the file was written.
    unsaved: Mutex<BTreeSet<String>>,
    file: Option<PathBuf>,
    /// Held while the file is read and written, so that two saves do not overtake each other.
    saving: Mutex<()>,
}

/// The value of `mutex`; what a panic left there is whole, as each change is one step.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl KeptPorts {
    /// None yet, to be kept in `file`; in memory alone without one.
    #[must_use]
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { file, ..Self::default() }
    }

    /// Takes what the file holds, but for ports changed meanwhile; blocks on the disk.
    ///
    /// # Errors
    ///
    /// [KeptPortsError] when it does not read: the ports start with none kept.
    pub fn load(&self) -> Result<(), KeptPortsError> {
        let Some(file) = &self.file else { return Ok(()) };
        let read = {
            let _saving = locked(&self.saving);
            read(file)?
        };
        let mut held = locked(&self.held);
        for (name, port) in read.ports {
            held.ports.entry(name).or_insert(port);
        }
        Ok(())
    }

    /// What is kept of the port `name`.
    #[must_use]
    pub fn of(&self, name: &str) -> Option<KeptPort> {
        locked(&self.held).ports.get(name).cloned()
    }

    /// The name of the port opened last, or [SHELL].
    #[must_use]
    pub fn last(&self) -> Option<String> {
        let held = locked(&self.held);
        let last = held.ports.iter().filter(|(_, port)| port.opened > 0).max_by_key(|(_, port)| port.opened);
        last.map(|(name, _)| name.clone())
    }

    /// Notes that `name` was opened now.
    pub fn opened(&self, name: &str) {
        let newest = locked(&self.held).ports.values().map(|port| port.opened).max().unwrap_or(0);
        self.change(name, |port| port.opened = newest.saturating_add(1));
    }

    /// Changes what is kept of the port `name`: at once in memory, in the file with the next [Self::save].
    pub fn change(&self, name: &str, change: impl FnOnce(&mut KeptPort)) {
        {
            let mut held = locked(&self.held);
            let mut port = held.ports.get(name).cloned().unwrap_or_default();
            change(&mut port);
            held.keep(name, port);
        }
        if self.file.is_some() {
            locked(&self.unsaved).insert(name.to_owned());
        }
    }

    /// Writes the ports changed since the last time; blocks on the disk. Those another process of the app wrote stay.
    ///
    /// # Errors
    ///
    /// [KeptPortsError] when the file does not keep them: they hold in memory and are written with the next change.
    pub fn save(&self) -> Result<(), KeptPortsError> {
        let Some(file) = &self.file else { return Ok(()) };
        let _saving = locked(&self.saving);
        // spirit-level: allow(nested-locks) `saving` is held over the whole save, taken before every other
        let names = std::mem::take(&mut *locked(&self.unsaved));
        if names.is_empty() {
            return Ok(());
        }
        let written = self.write(file, &names);
        if written.is_err() {
            locked(&self.unsaved).extend(names);
        }
        written
    }

    /// Writes the ports `names` over what `file` holds of them.
    fn write(&self, file: &Path, names: &BTreeSet<String>) -> Result<(), KeptPortsError> {
        let mut text = match read(file) {
            Ok(text) => text,
            // it is beside now, and the place is free
            Err(KeptPortsError::Format(_)) => Text::default(),
            Err(error) => return Err(error),
        };
        for name in names {
            if let Some(port) = self.of(name) {
                text.keep(name, port);
            }
        }
        let text = serde_json::to_vec_pretty(&text).map_err(KeptPortsError::Format)?;
        replace(file, &text).map_err(KeptPortsError::File)
    }
}

/// `file` with `ending` after its whole name.
fn beside(file: &Path, ending: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// What `file` holds; nothing when there is none. One that is not this file's text is renamed to end in [BROKEN].
fn read(file: &Path) -> Result<Text, KeptPortsError> {
    let opened = match File::open(file) {
        Ok(opened) => opened,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Text::default()),
        Err(error) => return Err(KeptPortsError::File(error)),
    };
    let mut bytes = Vec::new();
    // a longer one ends in the middle, which is no text of this file
    opened.take(FILE_BYTES_MAX).read_to_end(&mut bytes).map_err(KeptPortsError::File)?;
    serde_json::from_slice(&bytes).map_err(|error| match fs::rename(file, beside(file, BROKEN)) {
        Ok(()) => KeptPortsError::Format(error),
        Err(error) => KeptPortsError::File(error),
    })
}

/// Puts `text` in the place of `file` at once, readable by this user alone.
fn replace(file: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // named after the process: two apps on this PC write their own
    let new = beside(file, &format!(".{}.new", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&new)?;
    out.write_all(text)?;
    out.sync_all()?;
    drop(out);
    fs::rename(&new, file)
}

#[cfg(test)]
mod tests {
    use super::{KEPT_PORTS_MAX, KeptPorts, KeptPortsError, Options, SHELL};
    use crate::line::default_config;
    use crate::send::LineEnding;
    use exact_units::Millis;
    use ww_si::Volt;
    use ww_uart::{Baud, Mode, Parity, UartConfig};

    const PORT: &str = "bridge/0A1B/uart";

    #[test]
    fn the_settings_of_a_port_come_back_from_the_file() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("library/terminals.json");
        let line = UartConfig {
            baud_rate: Baud::base(921_600u32),
            parity: Parity::Even,
            mode: Mode::HardwareFlowControl,
            io_level: Some(Volt::milli(1_800u32)),
            ..default_config()
        };
        let options = Options {
            ending: LineEnding::CrLf,
            line_delay: Millis::new(20),
            ..Options::default()
        };
        let kept = KeptPorts::new(Some(file.clone()));
        kept.load().expect("none yet");
        kept.opened(PORT);
        kept.change(PORT, |port| {
            port.set_line(&line);
            port.options = options;
        });
        kept.save().expect("writes");

        let again = KeptPorts::new(Some(file));
        again.load().expect("reads");
        let port = again.of(PORT).expect("kept");
        assert_eq!((port.line(), port.options), (Some(line), options));
        assert_eq!(again.last().as_deref(), Some(PORT));
        again.opened(SHELL);
        assert_eq!(again.last().as_deref(), Some(SHELL));
    }

    #[test]
    fn two_processes_keep_each_others_ports() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("terminals.json");
        let (one, other) = (KeptPorts::new(Some(file.clone())), KeptPorts::new(Some(file.clone())));
        one.opened("a/1/uart");
        other.opened("b/2/uart");
        one.save().expect("writes");
        other.save().expect("writes");
        let read = KeptPorts::new(Some(file));
        read.load().expect("reads");
        assert!(read.of("a/1/uart").is_some(), "the first stays");
        assert!(read.of("b/2/uart").is_some());
    }

    #[test]
    fn a_file_that_does_not_read_is_kept_beside() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("terminals.json");
        std::fs::write(&file, "ports").expect("ours");
        let kept = KeptPorts::new(Some(file.clone()));
        assert!(matches!(kept.load(), Err(KeptPortsError::Format(_))));
        kept.opened(PORT);
        kept.save().expect("a new one");
        let broken = std::fs::read_to_string(folder.path().join("terminals.json.broken")).expect("beside");
        assert_eq!(broken, "ports");
        assert!(file.exists());
    }

    #[test]
    fn past_the_most_ports_the_one_opened_longest_ago_goes() {
        let kept = KeptPorts::new(None);
        for port in 0..=KEPT_PORTS_MAX {
            kept.opened(&format!("p/{port}/uart"));
        }
        assert!(kept.of("p/0/uart").is_none());
        assert!(kept.of("p/1/uart").is_some());
        kept.save().expect("in memory alone");
    }
}
