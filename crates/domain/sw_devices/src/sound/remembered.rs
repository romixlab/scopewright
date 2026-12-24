//! The rate and bits each sound card was used at last (REC-22): given to the port as it starts, and told as they change,
//! so that whoever holds them keeps them over a restart.

use crate::lock::locked;
use std::collections::BTreeMap;
use std::sync::Mutex;
use sw_api::sw_session_api::InputFormat;

/// Told an endpoint's id and what it was used at, each time that changes.
type FormatTold = Box<dyn Fn(&str, &InputFormat) + Send + Sync>;

/// What each card was used at last, by its endpoint's id.
pub(super) struct Remembered {
    cards: Mutex<BTreeMap<String, Last>>,
    told: FormatTold,
}

/// What a card was used at last.
#[derive(Debug, Clone, Copy)]
struct Last {
    format: InputFormat,
    /// What it was used at before, which the card did not offer any more.
    missed: Option<InputFormat>,
}

impl Default for Remembered {
    /// Nothing remembered, and nobody told.
    fn default() -> Self {
        Self::new(BTreeMap::new(), Box::new(|_, _| {}))
    }
}

impl Remembered {
    /// `formats` by endpoint id; `told` hears each change.
    pub(super) fn new(formats: BTreeMap<String, InputFormat>, told: FormatTold) -> Self {
        let cards = formats.into_iter().map(|(id, format)| (id, Last { format, missed: None })).collect();
        Self { cards: Mutex::new(cards), told }
    }

    /// What endpoint `id` was used at last.
    pub(super) fn last(&self, id: &str) -> Option<InputFormat> {
        locked(&self.cards).get(id).map(|last| last.format)
    }

    /// The format endpoint `id` did not offer any more, so that it was used at another.
    pub(super) fn missed(&self, id: &str) -> Option<InputFormat> {
        locked(&self.cards).get(id).and_then(|last| last.missed)
    }

    /// Keeps that endpoint `id` was used at `format`, in place of `missed` where it did not offer that any more.
    pub(super) fn keep(&self, id: &str, format: InputFormat, missed: Option<InputFormat>) {
        self.put(id, format, |last| missed.or_else(|| last.filter(|last| last.format == format)?.missed));
    }

    /// Keeps that a person chose `format` for endpoint `id`, which settles what it missed.
    pub(super) fn choose(&self, id: &str, format: InputFormat) {
        self.put(id, format, |_last| None);
    }

    /// Keeps `format` for endpoint `id` with what `missed` says of the entry before; tells a format that changed.
    fn put(&self, id: &str, format: InputFormat, missed: impl FnOnce(Option<Last>) -> Option<InputFormat>) {
        let changed = {
            let mut cards = locked(&self.cards);
            let last = cards.get(id).copied();
            cards.insert(id.to_owned(), Last { format, missed: missed(last) });
            last.is_none_or(|last| last.format != format)
        };
        // told without the lock: the teller may ask the port
        if changed {
            (self.told)(id, &format);
        }
    }
}
