//! The log as lines to show (LOG-1).

use crate::firmware::Firmware;
use crate::log::{Came, Entry, Log};
use std::sync::Arc;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Why a frame is bytes while no firmware file reads it.
pub const NO_FILE: &str = "the device's firmware file is not open";

/// How much a message matters, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Every step.
    Trace,
    /// For who works on the firmware.
    Debug,
    /// What happens.
    Info,
    /// Something needs a look.
    Warn,
    /// Something went wrong.
    Error,
}

impl Level {
    /// The level defmt calls `name`.
    pub fn named(name: &str) -> Option<Self> {
        let level = match name {
            "trace" => Self::Trace,
            "debug" => Self::Debug,
            "info" => Self::Info,
            "warn" => Self::Warn,
            "error" => Self::Error,
            _ => return None,
        };
        Some(level)
    }

    /// Its name in the words of the app.
    pub fn word(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warning",
            Self::Error => "error",
        }
    }
}

/// What a line says.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// A message of the firmware.
    Message {
        /// How much it matters; `None` for one printed without a level.
        level: Option<Level>,
        /// Its words.
        text: String,
    },
    /// A frame nobody could read.
    Bytes {
        /// Its bytes, as hexadecimal numbers.
        hex: String,
        /// Why it could not be read.
        why: &'static str,
    },
    /// So many frames are missing here.
    Lost(Count<Item, u64>),
}

impl What {
    /// `bytes` as they came, and `why` they could not be read.
    pub fn bytes(bytes: &[u8], why: &'static str) -> Self {
        let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Self::Bytes { hex: hex.join(" "), why }
    }

    /// Whether it shows when only messages from `least` on are wanted. Bytes and gaps always do: nobody knows what
    /// they said.
    pub fn is_from(&self, least: Option<Level>) -> bool {
        match (self, least) {
            (Self::Message { level, .. }, Some(least)) => level.is_some_and(|level| level >= least),
            _ => true,
        }
    }
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The device's time, as it says it.
    pub time: Option<String>,
    /// What it says.
    pub what: What,
    entry: Index<Item, u64>,
}

/// The lines of a [Log], each frame read once.
#[derive(Debug, Default)]
pub struct Lines {
    firmware: Option<Arc<Firmware>>,
    lines: Vec<Line>,
    /// The last entry read.
    last: Option<Index<Item, u64>>,
}

impl Lines {
    /// The lines, the oldest first.
    pub fn all(&self) -> &[Line] {
        &self.lines
    }

    /// Takes over what changed in `log`, read with `firmware`. Another file reads the whole log again.
    pub fn follow(&mut self, log: &Log, firmware: Option<&Arc<Firmware>>) {
        let is_same = match (&self.firmware, firmware) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            *self = Self { firmware: firmware.cloned(), ..Self::default() };
        }
        let Some(first) = log.entries().front().map(|entry| entry.number) else {
            self.lines.clear();
            return;
        };
        let gone = self.lines.partition_point(|line| line.entry < first);
        self.lines.drain(..gone);
        let last = self.last;
        for entry in log.entries().iter().filter(|entry| last.is_none_or(|last| entry.number > last)) {
            self.read(entry);
            self.last = Some(entry.number);
        }
    }

    fn read(&mut self, entry: &Entry) {
        let read = match (&entry.what, &self.firmware) {
            (Came::Lost(frames), _) => vec![(None, What::Lost(*frames))],
            (Came::Frames(bytes), None) => vec![(None, What::bytes(bytes, NO_FILE))],
            (Came::Frames(bytes), Some(firmware)) => firmware.read(bytes),
        };
        let sent = entry.at.map(|at| format!("{:.3}", at.to_f64()));
        let lines = read
            .into_iter()
            .map(|(time, what)| Line { time: time.or_else(|| sent.clone()), what, entry: entry.number });
        self.lines.extend(lines);
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, Lines, NO_FILE, What};
    use crate::firmware::Firmware;
    use crate::fixture::elf;
    use crate::log::{ENTRIES_MAX, FRAMES, Log};
    use std::sync::Arc;
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use wire_weaver::prelude::MaxLen;
    use ww_log::DefmtFramesOwned;
    use ww_si::{Count, Second};

    /// The frame of `sample` with `value`.
    fn sample(log: &mut Log, value: u8) {
        let bytes = MaxLen::new(vec![1, 0, value]).expect("a short frame");
        let value = Value::of(FRAMES, Some(Second::base(1.5)), &DefmtFramesOwned { bytes });
        log.take(&value.expect("frames are written")).expect("frames are read");
    }

    fn whats(lines: &Lines) -> Vec<What> {
        lines.all().iter().map(|line| line.what.clone()).collect()
    }

    fn said(text: &str) -> What {
        What::Message { level: Some(Level::Warn), text: text.to_owned() }
    }

    #[test]
    fn bytes_become_messages_once_the_file_is_open() {
        let mut log = Log::default();
        sample(&mut log, 5);
        log.missed(FRAMES, Count::new(2));
        let mut lines = Lines::default();
        lines.follow(&log, None);
        let bytes = What::Bytes { hex: "01 00 05".to_owned(), why: NO_FILE };
        assert_eq!(whats(&lines), [bytes, What::Lost(Count::new(2))]);
        assert_eq!(lines.all().first().and_then(|line| line.time.as_deref()), Some("1.500"));

        let elf = elf(&[], "raw", &[("defmt_warn", "sample {=u8}")]).expect("the file is written");
        let firmware = Arc::new(Firmware::parse("app.elf", &elf).expect("the file is read"));
        lines.follow(&log, Some(&firmware));
        sample(&mut log, 6);
        lines.follow(&log, Some(&firmware));
        assert_eq!(whats(&lines), [said("sample 5"), What::Lost(Count::new(2)), said("sample 6")]);
    }

    #[test]
    fn it_drops_what_the_log_dropped_and_starts_anew_with_it() {
        let (mut log, mut lines) = (Log::default(), Lines::default());
        for _ in 0..ENTRIES_MAX {
            sample(&mut log, 1);
        }
        lines.follow(&log, None);
        sample(&mut log, 2);
        lines.follow(&log, None);
        assert_eq!(lines.all().len(), ENTRIES_MAX);

        let mut anew = Log::default();
        lines.follow(&anew, None);
        assert!(lines.all().is_empty());
        sample(&mut anew, 3);
        lines.follow(&anew, None);
        assert_eq!(whats(&lines), [What::Bytes { hex: "01 00 03".to_owned(), why: NO_FILE }]);
    }

    #[test]
    fn a_level_hides_lesser_messages_but_never_bytes_or_gaps() {
        assert!(said("a").is_from(None) && said("a").is_from(Some(Level::Warn)));
        assert!(!said("a").is_from(Some(Level::Error)));
        assert!(!What::Message { level: None, text: String::new() }.is_from(Some(Level::Warn)));
        assert!(What::bytes(&[1], NO_FILE).is_from(Some(Level::Error)));
        assert!(What::Lost(Count::new(1)).is_from(Some(Level::Error)));
    }
}
