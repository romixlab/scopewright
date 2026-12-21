//! What a watched stream has brought: its latest items, a count of all, and how it ended.

use std::collections::VecDeque;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// Most items of one stream a watch keeps; older ones are dropped, and counted.
// spirit-level: allow(exact-units-plain-number) a bound on a list's length, compared with VecDeque::len
pub const WATCH_ITEMS_MAX: usize = 64;

/// The time the rate is taken over.
pub const RATE_WINDOW: Millis<u64> = Millis::new(2_000);

/// Most marks the rate is taken from; one per frame, older ones go first.
const RATE_MARKS_MAX: usize = 256;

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
    lost: Count<Item, u64>,
    flow: Flow,
    /// The items shown while paused, as they were at the pause.
    frozen: Option<VecDeque<Vec<u8>>>,
    /// When the items were counted and how many there were then, oldest first.
    marks: VecDeque<(Millis<u64>, Count<Item, u64>)>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
            seen: Count::new(0),
            lost: Count::new(0),
            flow: Flow::Opening,
            frozen: None,
            marks: VecDeque::new(),
        }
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
        self.lost = Count::new(self.lost.get().saturating_add(count.get()));
    }

    /// Items that came but were never taken: the reader fell behind.
    pub fn lost(&self) -> Count<Item, u64> {
        self.lost
    }

    /// Holds the items shown as they are now; items still come and are counted.
    pub fn pause(&mut self) {
        self.frozen.get_or_insert_with(|| self.items.clone());
    }

    /// Shows the items as they come again.
    pub fn resume(&mut self) {
        self.frozen = None;
    }

    /// Whether the items shown are held.
    pub fn is_paused(&self) -> bool {
        self.frozen.is_some()
    }

    /// Forgets the items and the counts; the stream stays as it is.
    pub fn clear(&mut self) {
        self.items.clear();
        if let Some(frozen) = self.frozen.as_mut() {
            frozen.clear();
        }
        self.seen = Count::new(0);
        self.lost = Count::new(0);
        self.marks.clear();
    }

    /// Notes how many items came by `now`, a time of the caller's clock; marks older than [RATE_WINDOW] go.
    pub fn mark(&mut self, now: Millis<u64>) {
        if self.marks.len() == RATE_MARKS_MAX {
            self.marks.pop_front();
        }
        self.marks.push_back((now, self.seen));
        let since = now.get().saturating_sub(RATE_WINDOW.get());
        while self.marks.get(1).is_some_and(|(at, _)| at.get() <= since) {
            self.marks.pop_front();
        }
    }

    /// Items per second over the last [RATE_WINDOW], once two marks lie apart.
    pub fn per_second(&self) -> Option<f64> {
        let (first_at, first) = self.marks.front()?;
        let (last_at, last) = self.marks.back()?;
        let span = last_at.get().saturating_sub(first_at.get());
        let came = last.get().saturating_sub(first.get());
        #[expect(
            clippy::cast_precision_loss,
            reason = "a count of items and a span of milliseconds within a window"
        )]
        let rate = came as f64 * 1_000.0 / span as f64;
        (span > 0).then_some(rate)
    }

    /// The stream now stands at `flow`.
    pub fn set(&mut self, flow: Flow) {
        self.flow = flow;
    }

    /// The items kept, oldest first.
    /// The items held at the pause while paused.
    pub fn items(&self) -> impl DoubleEndedIterator<Item = &[u8]> + ExactSizeIterator {
        self.frozen.as_ref().unwrap_or(&self.items).iter().map(Vec::as_slice)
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

    #[test]
    fn a_paused_watch_holds_its_items_and_counts_on() {
        let mut watch = Watch::new();
        watch.push(vec![1]);
        watch.pause();
        watch.push(vec![2]);
        assert_eq!(watch.items().collect::<Vec<_>>(), [&[1u8][..]]);
        assert_eq!(watch.seen().get(), 2);
        watch.resume();
        assert_eq!(watch.latest(), Some(&[2u8][..]));
        watch.pause();
        watch.clear();
        assert!(watch.items().next().is_none() && watch.seen().get() == 0 && watch.is_paused());
    }

    #[test]
    fn the_rate_is_of_the_last_window_and_lost_items_count() {
        let mut watch = Watch::new();
        assert_eq!(watch.per_second(), None);
        watch.mark(Millis::new(10_000));
        for _ in 0..10 {
            watch.push(vec![0]);
        }
        watch.skip(Count::new(10));
        watch.mark(Millis::new(11_000));
        assert_eq!(watch.per_second(), Some(20.0));
        assert_eq!(watch.lost().get(), 10);
        watch.mark(Millis::new(14_000));
        assert_eq!(watch.per_second(), Some(0.0), "nothing came in the last two seconds");
    }
}
