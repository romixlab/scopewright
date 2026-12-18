//! The question a large sound file asks before it is read into a session in RAM (FILE-2): on the bottom bar, its
//! size and three buttons, spill the session to disk first, read it into RAM, or leave it unopened.

use super::model::How;
use std::path::PathBuf;
use sw_api::sw_session_api::Spill;
use ve_dash::Item;
use ve_theme::Tone;
use ww_si::Count;
use ww_si::units::Byte;

/// The button that spills the session to disk before the file is read.
pub const SPILL_FIRST: &str = "Spill first";
/// The button that reads the file into RAM.
pub const KEEP_IN_RAM: &str = "Keep in RAM";
/// The button that leaves the file unopened.
pub const DONT_OPEN: &str = "Don't open";

/// Most questions that wait at once; a file past them is not opened, and a notice says so.
pub(super) const ASKS_MAX: usize = 4;

/// The start of the ids of the questions' bar items.
const PREFIX: &str = "open.ask.";

/// A file that waits for the person's answer.
pub(super) struct Ask {
    /// The file.
    pub(super) file: PathBuf,
    /// Where it was asked to go.
    pub(super) how: How,
    /// The drop it came from.
    pub(super) offer: Option<u32>,
    /// What its samples take.
    bytes: Count<Byte, u64>,
    /// Its items' ids end in it.
    key: u32,
}

/// What the person answered.
pub(super) enum Answer {
    /// Open the file so.
    Open(Spill),
    /// Leave it unopened.
    Skip,
}

/// The questions that wait, oldest first.
#[derive(Default)]
pub(super) struct Asks {
    list: Vec<Ask>,
    next: u32,
}

impl Asks {
    /// Asks about `file` of the drop `offer`, to go as `how` says, whose samples take `bytes`; `false` when
    /// [ASKS_MAX] wait already.
    pub(super) fn push(&mut self, file: PathBuf, (how, offer): (How, Option<u32>), bytes: Count<Byte, u64>) -> bool {
        if self.list.len() >= ASKS_MAX {
            return false;
        }
        self.list.push(Ask { file, how, offer, bytes, key: self.next });
        self.next = self.next.wrapping_add(1);
        true
    }

    /// The bottom bar's items of every question: the file and its size, then the three answers.
    pub(super) fn items(&self) -> Vec<Item> {
        self.list.iter().flat_map(items).collect()
    }

    /// The question and its answer when `clicked` is one of the answers' ids.
    pub(super) fn answer(&mut self, clicked: &str) -> Option<(Ask, Answer)> {
        let (key, answer) = clicked.strip_prefix(PREFIX)?.split_once('.')?;
        let answer = match answer {
            "spill" => Answer::Open(Spill::First),
            "ram" => Answer::Open(Spill::Later),
            "skip" => Answer::Skip,
            _ => return None,
        };
        let at = self.list.iter().position(|ask| key.parse() == Ok(ask.key))?;
        Some((self.list.remove(at), answer))
    }
}

/// The items of `ask`.
fn items(ask: &Ask) -> [Item; 4] {
    let name = super::name(&ask.file);
    let size = ve_basics::trim::bytes_text(ask.bytes.get());
    let id = |answer: &str| format!("{PREFIX}{}.{answer}", ask.key);
    [
        Item::text(format!("Open {name}, {size}?")).id(id("file")).tone(Tone::Accent).hover(format!(
            "{name}'s samples take {size}, at least session.import_spill_bytes: the session is in RAM and can spill to disk first"
        )),
        Item::button(id("spill"), SPILL_FIRST)
            .hover(format!("Move the session's data to disk, then read {name}: RAM holds only the pieces in flight")),
        Item::button(id("ram"), KEEP_IN_RAM).hover(format!(
            "Read {name} into RAM, up to session.memory_max; at that limit the session does what session.memory_full says"
        )),
        Item::button(id("skip"), DONT_OPEN).hover(format!("Leave {name} unopened")),
    ]
}
