//! The log of a device as a panel shows it (LOG-1).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_log::{DefmtFramesOwned, DefmtInfoOwned};
use ww_si::units::Item;
use ww_si::{Count, Index, Second};

/// The property that says which firmware the frames belong to.
pub const INFO: &str = "device.log.defmt";
/// The stream of the frames.
pub const FRAMES: &str = "device.log.frames";
/// The most entries a log keeps; the oldest go first.
pub const ENTRIES_MAX: usize = 1_000;

/// The number of the next entry of any log of this process.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// One thing that came on the stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Its place among all entries of this process. It never repeats, so a log that started anew has only new ones.
    pub number: Index<Item, u64>,
    /// When the device sent it, on its own clock, where it says so.
    pub at: Option<Second>,
    /// What came.
    pub what: Came,
}

/// What came on the stream.
#[derive(Debug, Clone, PartialEq)]
pub enum Came {
    /// Whole defmt frames, encoded as [Log::defmt] says.
    Frames(Vec<u8>),
    /// So many frames are missing here.
    Lost(Count<Item, u64>),
}

/// What the device last said.
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Which firmware the frames belong to and how they are encoded.
    pub defmt: Option<DefmtInfoOwned>,
    entries: VecDeque<Entry>,
    lost: Count<Item, u64>,
    let_go: Count<Item, u64>,
}

impl Log {
    /// What came, the oldest first: at most [ENTRIES_MAX].
    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }

    /// The frames that never arrived.
    pub fn lost(&self) -> Count<Item, u64> {
        self.lost
    }

    /// The older entries that went to make room.
    pub fn let_go(&self) -> Count<Item, u64> {
        self.let_go
    }

    /// Adds what came at `at`; the oldest entry goes when there are too many.
    fn push(&mut self, at: Option<Second>, what: Came) {
        let number = Index::new(NEXT.fetch_add(1, Ordering::Relaxed));
        self.entries.push_back(Entry { number, at, what });
        if self.entries.len() > ENTRIES_MAX {
            self.entries.pop_front();
            self.let_go = self.let_go.saturating_add(Count::new(1));
        }
    }
}

impl Model for Log {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().read(INFO).open(FRAMES))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            INFO => self.defmt = Some(value.read()?),
            FRAMES => {
                let frames: DefmtFramesOwned = value.read()?;
                self.push(value.at, Came::Frames(frames.bytes.into_inner()));
            }
            _ => {}
        }
        Ok(())
    }

    fn missed(&mut self, name: &str, items: Count<Item, u64>) {
        if name == FRAMES {
            self.lost = self.lost.saturating_add(items);
            self.push(None, Came::Lost(items));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Came, ENTRIES_MAX, FRAMES, INFO, Log};
    use sw_tree::live::Model as _;
    use sw_tree::typed::Value;
    use wire_weaver::prelude::MaxLen;
    use ww_log::{DefmtEncoding, DefmtFramesOwned, DefmtInfoOwned};
    use ww_si::{Count, Second};

    fn frames(bytes: &[u8]) -> Value {
        let frames = DefmtFramesOwned { bytes: MaxLen::new(bytes.to_vec()).expect("a short frame") };
        Value::of(FRAMES, Some(Second::base(1.5)), &frames).expect("frames are written")
    }

    #[test]
    fn it_keeps_what_came_and_marks_the_gap_in_its_place() {
        let mut log = Log::default();
        log.take(&frames(&[1, 0])).expect("frames are read");
        log.missed(FRAMES, Count::new(3));
        log.take(&frames(&[2, 0])).expect("frames are read");
        let came: Vec<Came> = log.entries().iter().map(|entry| entry.what.clone()).collect();
        assert_eq!(came, [Came::Frames(vec![1, 0]), Came::Lost(Count::new(3)), Came::Frames(vec![2, 0])]);
        assert_eq!(log.lost(), Count::new(3));
        assert!(log.entries().iter().any(|entry| entry.at.is_some()));
    }

    #[test]
    fn a_gap_of_another_stream_is_not_one_of_the_log() {
        let mut log = Log::default();
        log.missed("device.events", Count::new(3));
        assert!(log.entries().is_empty());
        assert_eq!(log.lost(), Count::new(0));
    }

    #[test]
    fn the_oldest_go_first_and_are_counted() {
        let mut log = Log::default();
        for _ in 0..ENTRIES_MAX {
            log.take(&frames(&[1, 0])).expect("frames are read");
        }
        assert_eq!(log.let_go(), Count::new(0));
        log.take(&frames(&[2, 0])).expect("frames are read");
        assert_eq!(log.entries().len(), ENTRIES_MAX);
        assert_eq!(log.let_go(), Count::new(1));
        assert_eq!(log.entries().back().map(|entry| entry.what.clone()), Some(Came::Frames(vec![2, 0])));
    }

    #[test]
    fn it_reads_which_firmware_the_frames_belong_to() {
        let build_id = MaxLen::new(vec![7; 20]).expect("a short build id");
        let info = DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id };
        let mut log = Log::default();
        log.take(&Value::of(INFO, None, &info).expect("the info is written")).expect("the info is read");
        assert_eq!(log.defmt.map(|info| info.build_id.to_vec()), Some(vec![7; 20]));
    }
}
