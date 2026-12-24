//! What the person said of the devices' gain knobs, kept outside the panel: every window reads the same answer.

use std::collections::BTreeMap;

/// Keeps whether a device has a gain knob, by its endpoint's id. The product crate hands it to [`crate::SoundParts`].
pub trait Knobs: Send {
    /// What the person said of the device `id`; `None` when nobody said it.
    fn of(&self, id: &str) -> Option<bool>;

    /// Keeps the new answer on the device `id`, `None` once it is taken back; never blocks.
    fn keep(&mut self, id: &str, has: Option<bool>);
}

/// Answers kept for as long as the panel lives.
impl Knobs for BTreeMap<String, bool> {
    fn of(&self, id: &str) -> Option<bool> {
        self.get(id).copied()
    }

    fn keep(&mut self, id: &str, has: Option<bool>) {
        match has {
            Some(has) => self.insert(id.to_owned(), has),
            None => self.remove(id),
        };
    }
}
