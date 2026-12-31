//! What is served in the mock's place: values of a read or a call, and the items of a stream.

use futures_lite::StreamExt as _;
use futures_lite::stream;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::stream::{Cause, Positioned, Run, Session};
use ww_si::units::Item;
use ww_si::{Count, Index, Second};

/// Most items and gaps kept of one stream; the oldest go first, and who is behind them gets a gap.
pub const FED_MAX: usize = 4_096;

/// The session every fed stream is in.
const SESSION: u32 = 1;

/// An item, or a gap, of a stream by its bytes.
type Sent = Positioned<Vec<u8>>;

/// A position in a stream.
type Pos = Index<Item, u64>;

/// What a stream that is opened starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backlog {
    /// Every item kept, from the first on: a test feeds before the panel opens the stream.
    Kept,
    /// The next item, as a device sends it.
    Live,
}

/// What is served, by the item's ids.
pub(crate) struct Fed {
    backlog: Backlog,
    answers: Mutex<BTreeMap<Vec<u32>, Vec<u8>>>,
    /// The answers to a call with exactly these arguments.
    calls: Mutex<BTreeMap<(Vec<u32>, Vec<u8>), Vec<u8>>>,
    streams: Mutex<BTreeMap<Vec<u32>, watch::Sender<Kept>>>,
}

/// The last items of a stream.
#[derive(Default)]
struct Kept {
    sent: VecDeque<Sent>,
    /// The position after the last item.
    next: Pos,
}

impl Kept {
    fn push(&mut self, sent: Sent) {
        if self.sent.len() == FED_MAX {
            self.sent.pop_front();
        }
        self.next = after(&sent).unwrap_or(self.next);
        self.sent.push_back(sent);
    }

    /// What follows position `pos`; a gap where that is no longer kept.
    fn following(&self, pos: Pos) -> Option<Sent> {
        let index = self.sent.partition_point(|sent| after(sent).is_some_and(|after| after <= pos));
        let sent = self.sent.get(index)?;
        let from = start(sent).unwrap_or(pos);
        if from <= pos {
            return Some(sent.clone());
        }
        Some(Positioned::Gap {
            run: Run::Live,
            at: pos.get(),
            units: from.get() - pos.get(),
            cause: Cause::Device,
        })
    }
}

/// What `mutex` guards; each change of it is one step, so a poisoned one is whole.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fed {
    pub(crate) fn new(backlog: Backlog) -> Self {
        Self {
            backlog,
            answers: Mutex::default(),
            calls: Mutex::default(),
            streams: Mutex::default(),
        }
    }

    /// Answers `value` at `path` from now on.
    pub(crate) fn answer(&self, path: Vec<u32>, value: Vec<u8>) {
        locked(&self.answers).insert(path, value);
    }

    /// Answers `value` to a call at `path` with `args` from now on.
    pub(crate) fn answer_call(&self, path: Vec<u32>, args: Vec<u8>, value: Vec<u8>) {
        locked(&self.calls).insert((path, args), value);
    }

    /// Adds an item to the stream at `path`.
    pub(crate) fn item(&self, path: Vec<u32>, at: Option<Second>, value: Vec<u8>) {
        self.push(path, |pos| Positioned::Item {
            pos: pos.get(),
            units: 1,
            t: at,
            clock_epoch: None,
            run: Run::Live,
            value,
        });
    }

    /// Adds a gap of `lost` items to the stream at `path`.
    pub(crate) fn gap(&self, path: Vec<u32>, lost: Count<Item, u64>) {
        self.push(path, |at| Positioned::Gap {
            run: Run::Live,
            at: at.get(),
            units: lost.get(),
            cause: Cause::Device,
        });
    }

    fn push(&self, path: Vec<u32>, make: impl FnOnce(Pos) -> Sent) {
        locked(&self.streams).entry(path).or_default().send_modify(|kept| kept.push(make(kept.next)));
    }

    /// Serves the stream at `path`, with no item yet.
    pub(crate) fn serve(&self, path: Vec<u32>) {
        locked(&self.streams).entry(path).or_default();
    }

    /// What is served for `op` at `path`; `None` when that is the mock's. `plain`: the item is a stream without
    /// positions.
    pub(crate) fn request(&self, path: &[u32], op: &PathOp, plain: bool) -> Option<Result<PathAnswer, Error>> {
        let answer = match op {
            PathOp::Call(args) => PathAnswer::Bytes(self.called(path, args).or_else(|| self.answered(path))?),
            PathOp::Read => PathAnswer::Bytes(self.answered(path)?),
            PathOp::Open(_) => {
                let (opened, items) = (self.answered(path).unwrap_or_default(), self.follow(path, None)?);
                if plain {
                    PathAnswer::Stream { opened, items: values(items) }
                } else {
                    PathAnswer::Positioned { opened, items }
                }
            }
            PathOp::Resume(cursor) => PathAnswer::Positioned {
                opened: Vec::new(),
                items: self.follow(path, Some(Pos::new(cursor.pos)))?,
            },
            PathOp::Write(_) | PathOp::Sink(_) | PathOp::Observe(_) | PathOp::Introspect | PathOp::InMount { .. } => return None,
        };
        Some(Ok(answer))
    }

    fn answered(&self, path: &[u32]) -> Option<Vec<u8>> {
        locked(&self.answers).get(path).cloned()
    }

    fn called(&self, path: &[u32], args: &[u8]) -> Option<Vec<u8>> {
        locked(&self.calls).get(&(path.to_vec(), args.to_vec())).cloned()
    }

    /// The items of the stream at `path` from position `from` on, or from where [Backlog] says.
    fn follow(&self, path: &[u32], from: Option<Pos>) -> Option<ItemStream<Sent>> {
        let streams = locked(&self.streams);
        let kept = streams.get(path)?;
        let opened = match self.backlog {
            Backlog::Kept => Pos::new(0),
            Backlog::Live => kept.borrow().next,
        };
        Some(follow(kept, from.unwrap_or(opened)))
    }
}

/// The values alone of `items`, as a plain stream gives them.
fn values(items: ItemStream<Sent>) -> ItemStream<Vec<u8>> {
    Box::pin(items.filter_map(|item| match item {
        Ok(Positioned::Item { value, .. }) => Some(Ok(value)),
        Ok(_) => None,
        Err(e) => Some(Err(e)),
    }))
}

/// The position `sent` starts at.
fn start(sent: &Sent) -> Option<Pos> {
    match sent {
        Positioned::Item { pos, .. } => Some(Pos::new(*pos)),
        Positioned::Gap { at, .. } => Some(Pos::new(*at)),
        _ => None,
    }
}

/// The position after `sent`.
fn after(sent: &Sent) -> Option<Pos> {
    match sent {
        Positioned::Item { pos, units, .. } => Some(Pos::new(pos + units)),
        Positioned::Gap { at, units, .. } => Some(Pos::new(at + units)),
        _ => None,
    }
}

/// The session, every item kept from position `from` on, then each new one, until the sender is gone.
fn follow(kept: &watch::Sender<Kept>, from: Pos) -> ItemStream<Sent> {
    let items = stream::unfold((kept.subscribe(), from), |(mut kept, pos)| async move {
        loop {
            let next = kept.borrow_and_update().following(pos);
            if let Some(sent) = next {
                let pos = after(&sent).unwrap_or(pos);
                return Some((Ok(sent), (kept, pos)));
            }
            kept.changed().await.ok()?;
        }
    });
    item_stream(stream::once(Ok(Positioned::Session(Session::new(SESSION, from.get())))).chain(items))
}

#[cfg(test)]
mod tests {
    use super::{Backlog, FED_MAX, Fed};
    use futures_lite::{StreamExt as _, future::block_on};
    use wire_weaver::by_path::PathOp;
    use wire_weaver::stream::Positioned;

    #[test]
    fn who_is_behind_the_kept_items_gets_a_gap() {
        let fed = Fed::new(Backlog::Kept);
        for _ in 0..FED_MAX + 3 {
            fed.item(vec![1], None, vec![7]);
        }
        let opened = fed.request(&[1], &PathOp::Open(Vec::new()), false).expect("the stream is served");
        let mut items = opened.and_then(|answer| answer.into_positioned()).expect("a stream with positions");
        let mut next = || block_on(items.next()).expect("an item").expect("no error");
        assert!(matches!(next(), Positioned::Session(_)));
        assert!(matches!(next(), Positioned::Gap { at: 0, units: 3, .. }));
        assert!(matches!(next(), Positioned::Item { pos: 3, .. }));
    }

    #[test]
    fn a_live_stream_starts_with_the_next_item() {
        let fed = Fed::new(Backlog::Live);
        fed.item(vec![1], None, vec![7]);
        let opened = fed.request(&[1], &PathOp::Open(Vec::new()), false).expect("the stream is served");
        let mut items = opened.and_then(|answer| answer.into_positioned()).expect("a stream with positions");
        fed.item(vec![1], None, vec![8]);
        block_on(items.next()).expect("the session").expect("no error");
        let item = block_on(items.next()).expect("an item").expect("no error");
        assert!(matches!(item, Positioned::Item { pos: 1, .. }));
    }
}
