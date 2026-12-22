//! What a test serves in the mock's place: values of a read or a call, and the items of a stream.

use futures_lite::stream;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::stream::{Cause, Positioned, Run, Session};
use ww_si::units::Item;
use ww_si::{Count, Second};

/// Most items and gaps one stream is fed; a test that feeds more panics.
// spirit-level: allow(exact-units-plain-number) a bound on a list's length, compared with Vec::len
pub const FED_MAX: usize = 4_096;

/// The session every fed stream is in.
const SESSION: u32 = 1;

/// An item, or a gap, of a stream by its bytes.
type Sent = Positioned<Vec<u8>>;

/// What the test serves, by the item's ids.
#[derive(Default)]
pub(crate) struct Fed {
    answers: Mutex<BTreeMap<Vec<u32>, Vec<u8>>>,
    streams: Mutex<BTreeMap<Vec<u32>, watch::Sender<Vec<Sent>>>>,
}

/// What `mutex` guards; each change of it is one step, so a poisoned one is whole.
fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fed {
    /// Answers `value` at `path` from now on.
    pub(crate) fn answer(&self, path: Vec<u32>, value: Vec<u8>) {
        held(&self.answers).insert(path, value);
    }

    /// Adds an item to the stream at `path`.
    pub(crate) fn item(&self, path: Vec<u32>, at: Option<Second>, value: Vec<u8>) {
        self.push(path, |pos| Positioned::Item { pos, units: 1, t: at, clock_epoch: None, run: Run::Live, value });
    }

    /// Adds a gap of `lost` items to the stream at `path`.
    pub(crate) fn gap(&self, path: Vec<u32>, lost: Count<Item, u64>) {
        self.push(path, |at| Positioned::Gap { run: Run::Live, at, units: lost.get(), cause: Cause::Device });
    }

    fn push(&self, path: Vec<u32>, make: impl FnOnce(u64) -> Sent) {
        held(&self.streams).entry(path).or_default().send_modify(|fed| {
            assert!(fed.len() < FED_MAX, "a test feeds a stream at most {FED_MAX} items");
            fed.push(make(next(fed)));
        });
    }

    /// What the test serves for `op` at `path`; `None` when that is the mock's. `plain`: the item is a stream without
    /// positions.
    pub(crate) fn request(&self, path: &[u32], op: &PathOp, plain: bool) -> Option<Result<PathAnswer, Error>> {
        let answer = match op {
            PathOp::Call(_) | PathOp::Read => PathAnswer::Bytes(self.answered(path)?),
            PathOp::Open(_) => {
                let (opened, items) = (self.answered(path).unwrap_or_default(), self.follow(path, 0)?);
                match plain {
                    true => PathAnswer::Stream { opened, items: values(items) },
                    false => PathAnswer::Positioned { opened, items },
                }
            }
            PathOp::Resume(cursor) => PathAnswer::Positioned { opened: Vec::new(), items: self.follow(path, cursor.pos)? },
            PathOp::Write(_) | PathOp::Sink(_) | PathOp::Observe(_) => return None,
        };
        Some(Ok(answer))
    }

    fn answered(&self, path: &[u32]) -> Option<Vec<u8>> {
        held(&self.answers).get(path).cloned()
    }

    fn follow(&self, path: &[u32], from: u64) -> Option<ItemStream<Sent>> {
        Some(follow(held(&self.streams).get(path)?, from))
    }
}

/// The values alone of `items`, as a plain stream gives them.
fn values(items: ItemStream<Sent>) -> ItemStream<Vec<u8>> {
    use futures_lite::StreamExt as _;
    Box::pin(items.filter_map(|item| match item {
        Ok(Positioned::Item { value, .. }) => Some(Ok(value)),
        Ok(_) => None,
        Err(e) => Some(Err(e)),
    }))
}

/// The position after the last of `fed`.
fn next(fed: &[Sent]) -> u64 {
    match fed.last() {
        Some(Positioned::Item { pos, units, .. }) => pos + units,
        Some(Positioned::Gap { at, units, .. }) => at + units,
        Some(_) | None => 0,
    }
}

/// The session, every item fed from position `from` on, then each new one, until the sender is gone.
fn follow(fed: &watch::Sender<Vec<Sent>>, from: u64) -> ItemStream<Sent> {
    use futures_lite::StreamExt as _;
    let known = fed.borrow().iter().take_while(|sent| next(core::slice::from_ref(sent)) <= from).count();
    let items = stream::unfold((fed.subscribe(), known), |(mut items, sent)| async move {
        loop {
            let next = items.borrow_and_update().get(sent).cloned();
            if let Some(item) = next {
                return Some((Ok(item), (items, sent + 1)));
            }
            items.changed().await.ok()?;
        }
    });
    item_stream(stream::once(Ok(Positioned::Session(Session::new(SESSION, from)))).chain(items))
}
