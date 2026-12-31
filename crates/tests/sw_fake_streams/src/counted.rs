//! A counted stream of a fake: the items a test feeds and those it says were lost, each at its position.

use crate::room;
use futures_lite::StreamExt as _;
use tokio::sync::watch;
use wire_weaver::by_path::PathAnswer;
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use ww_si::units::Item;
use ww_si::{Count, Second};

/// The session of every counted stream: a fake never restarts, so it has one.
const SESSION: u32 = 1;

/// What a counted stream of a fake was fed.
#[derive(Debug, Clone)]
pub enum Fed {
    /// An item, as its bytes, at a time of the device.
    Item(Second, Vec<u8>),
    /// So many the device lost.
    Lost(Count<Item, u64>),
}

/// Feeds `stream` with `fed`, for whoever reads it now or later.
pub fn feed(stream: &watch::Sender<Vec<Fed>>, fed: Fed) {
    stream.send_modify(|all| {
        room(all);
        all.push(fed);
    });
}

/// A counted stream of what was `fed`, from the entry that has the position `from` on.
pub fn counted(fed: &watch::Sender<Vec<Fed>>, from: u64) -> PathAnswer {
    let start = futures_lite::stream::once(Ok(Positioned::Session(Session::new(SESSION, from))));
    let state = (fed.subscribe(), 0_usize, 0_u64);
    let items: ItemStream<Positioned<Vec<u8>>> =
        item_stream(futures_lite::stream::unfold(state, move |(mut fed, mut next, mut pos)| async move {
            loop {
                let entry = fed.borrow_and_update().get(next).cloned();
                let Some(entry) = entry else {
                    fed.changed().await.ok()?;
                    continue;
                };
                let at = pos;
                next += 1;
                let (units, item) = match entry {
                    Fed::Item(t, value) => (
                        1,
                        Positioned::Item {
                            pos: at,
                            units: 1,
                            t: Some(t),
                            clock_epoch: None,
                            run: Run::Live,
                            value,
                        },
                    ),
                    Fed::Lost(lost) => (lost.get(), Positioned::Gap { run: Run::Live, at, units: lost.get(), cause: Cause::Device }),
                };
                pos += units;
                if at >= from {
                    return Some((Ok(item), (fed, next, pos)));
                }
            }
        }));
    PathAnswer::Positioned { opened: Vec::new(), items: item_stream(start.chain(items)) }
}

/// [counted] from the place `cursor` names.
///
/// # Errors
///
/// When it names another session.
pub fn resumed(fed: &watch::Sender<Vec<Fed>>, cursor: Cursor) -> Result<PathAnswer, Error> {
    if cursor.session == SESSION {
        Ok(counted(fed, cursor.pos))
    } else {
        Err(Error::unavailable("no such session of the stream"))
    }
}
