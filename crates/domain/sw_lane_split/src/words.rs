//! The words of a track's items, kept: every lane of the track reads an item once.

use crate::bands::Told;
use crate::layers::Lane;
use crate::source::Source;
use eventfull_core::RunId;
use eventfull_store::StoreError;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Most items of a track whose words are kept; past them the lanes begin anew.
pub const WORDS_KEPT_MAX: usize = 65_536;
/// Most items of a track read in one frame for its words; the others follow in the next frames.
pub const READS_MAX: usize = 4_096;

/// What one item says in each part of the track that has words.
type Said = Arc<[Option<Arc<str>>]>;

/// The words of the items of one track.
#[derive(Debug, Default)]
pub struct Words {
    /// By the run and the item's place in it: a sealed item keeps its place.
    kept: BTreeMap<(RunId, u64), Said>,
    /// The items read in this frame.
    read: usize,
}

impl Words {
    /// Begins a frame.
    pub fn frame(&mut self) {
        self.read = 0;
    }

    /// Forgets every item: the track splits otherwise, or its items are others.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// What the item at `place` of `lane`, a track of `source`, says in the part at `path`.
    ///
    /// # Errors
    ///
    /// The item does not read.
    pub fn told(&mut self, source: &Source, lane: &Lane<'_>, place: u64, path: &str) -> Result<Told, StoreError> {
        let Some(part) = source.worded().position(|part| part.path == path) else {
            return Ok(Told::Nothing);
        };
        let sealed = lane.sealed_at(place);
        let said = match sealed.and_then(|key| self.kept.get(&key)) {
            Some(said) => Arc::clone(said),
            None if sealed.is_some() && self.read >= READS_MAX => return Ok(Told::Later),
            None => self.read(source, lane, (place, sealed))?,
        };
        Ok(said.get(part).cloned().flatten().map_or(Told::Nothing, Told::Word))
    }

    /// Reads the item at `place`, and keeps it where it is `sealed`.
    fn read(&mut self, source: &Source, lane: &Lane<'_>, (place, sealed): (u64, Option<(RunId, u64)>)) -> Result<Said, StoreError> {
        self.read = self.read.saturating_add(1);
        let run = lane.run_of(place);
        let read = |payload: &[u8]| {
            let item = source.value(run?, payload)?;
            Some(source.worded().map(|part| part.word(&item)).collect::<Said>())
        };
        // an item that does not decode says nothing here; the lane of the items shows its bytes
        let said = lane.with_payload(place, read)?.flatten().unwrap_or_default();
        if let Some(key) = sealed {
            if self.kept.len() >= WORDS_KEPT_MAX {
                self.kept.clear();
            }
            self.kept.insert(key, Arc::clone(&said));
        }
        Ok(said)
    }
}
