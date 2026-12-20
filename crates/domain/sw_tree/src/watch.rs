//! What a watched stream has brought: its latest items, a count of all, and how it ended.

use std::collections::VecDeque;
use ww_si::Count;
use ww_si::units::Item;

/// Most items of one stream a watch keeps; older ones are dropped, and counted.
// spirit-level: allow(exact-units-plain-number) a bound on a list's length, compared with VecDeque::len
pub const WATCH_ITEMS_MAX: usize = 64;

/// Where a watched stream stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flow {
    /// It is being opened.
    Opening,
    /// Items may still come.
    Open,
    /// The device closed it.
    Ended,
    /// It was stopped by the person.
    Stopped,
    /// It failed, with the reason.
    Failed(String),
}

/// The items of one watched stream, each as its bytes, newest last.
#[derive(Debug, Clone)]
pub struct Watch {
    items: VecDeque<Vec<u8>>,
    seen: Count<Item, u64>,
    flow: Flow,
}

impl Default for Watch {
    fn default() -> Self {
        Self { items: VecDeque::new(), seen: Count::new(0), flow: Flow::Opening }
    }
}

impl Watch {
    /// A watch of a stream being opened.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the next item, dropping the oldest past [WATCH_ITEMS_MAX].
    pub fn push(&mut self, item: Vec<u8>) {
        if self.items.len() == WATCH_ITEMS_MAX {
            self.items.pop_front();
        }
        self.items.push_back(item);
        self.seen = Count::new(self.seen.get().saturating_add(1));
        self.flow = Flow::Open;
    }

    /// Counts `count` items the reader fell behind on: they came, but the watch never got them.
    pub fn skip(&mut self, count: Count<Item, u64>) {
        self.seen = Count::new(self.seen.get().saturating_add(count.get()));
    }

    /// The stream now stands at `flow`.
    pub fn set(&mut self, flow: Flow) {
        self.flow = flow;
    }

    /// The items kept, oldest first.
    pub fn items(&self) -> impl DoubleEndedIterator<Item = &[u8]> + ExactSizeIterator {
        self.items.iter().map(Vec::as_slice)
    }

    /// The newest item.
    pub fn latest(&self) -> Option<&[u8]> {
        self.items.back().map(Vec::as_slice)
    }

    /// All items the stream brought, the dropped ones too.
    pub fn seen(&self) -> Count<Item, u64> {
        self.seen
    }

    /// Where the stream stands.
    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    /// Whether items may still come.
    pub fn is_live(&self) -> bool {
        matches!(self.flow, Flow::Opening | Flow::Open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_keeps_the_latest_items_and_counts_all() {
        let mut watch = Watch::new();
        assert!(watch.is_live() && watch.latest().is_none());
        for n in 0..(WATCH_ITEMS_MAX as u8 + 2) {
            watch.push(vec![n]);
        }
        assert_eq!(watch.items().len(), WATCH_ITEMS_MAX);
        assert_eq!(watch.items().next(), Some(&[2u8][..]), "the two oldest went");
        assert_eq!(watch.latest(), Some(&[WATCH_ITEMS_MAX as u8 + 1][..]));
        assert_eq!(watch.seen().get(), WATCH_ITEMS_MAX as u64 + 2);
        watch.set(Flow::Ended);
        assert!(!watch.is_live());
    }
}
