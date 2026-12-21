//! The levels of a card as its `live` stream brings them, one item a window, for as long as a meter shows them.

use crate::read::{at, decode, model};
use eventfull_audio_in::{LevelsOwned, LiveOwned};
use futures_lite::{Stream, StreamExt as _, stream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use sw_api::Caller;
use sw_tree::device;
use wire_weaver::by_path::PathOp;
use wire_weaver::call::Error;

/// Most items that come with no meter drawn before the stream ends: half a second of the card's windows of 20 ms.
// spirit-level: allow(exact-units-plain-number) a bound on a counter of items, compared once
const UNSEEN_MAX: u32 = 25;

/// Whether anyone looks at the levels of one stream: the meter says so each time it is drawn, and the stream ends when
/// it no longer does, so a hidden or closed panel costs nothing.
#[derive(Debug, Clone, Default)]
pub struct Watched(Arc<Watch>);

#[derive(Debug, Default)]
struct Watch {
    /// The items since the meter was drawn last.
    unseen: AtomicU32,
    /// Whether the stream ended for want of a meter; it stays so, whoever draws one after.
    ran_out: AtomicBool,
}

impl Watched {
    /// The meter was drawn.
    pub fn seen(&self) {
        self.0.unseen.store(0, Ordering::Relaxed);
    }

    /// Whether the stream ended because no meter was drawn.
    pub fn ran_out(&self) -> bool {
        self.0.ran_out.load(Ordering::Acquire)
    }

    /// Counts an item; whether the stream goes on.
    fn item(&self) -> bool {
        let on = self.0.unseen.fetch_add(1, Ordering::Relaxed) < UNSEEN_MAX;
        if !on {
            self.0.ran_out.store(true, Ordering::Release);
        }
        on
    }
}

/// Follows the levels of the card of `role` while `watched` is seen: the levels of each window, or why they stopped.
pub fn levels(api: Caller, role: String, watched: Watched) -> impl Stream<Item = Result<LevelsOwned, String>> + Send + use<> {
    let opened = async move {
        let model = model(&api, &role).await?.ok_or_else(|| format!("no device is connected as {role}"))?;
        let path = at(&model, "live")?;
        let answer = device::request(api, role, path, PathOp::Open(Vec::new())).await.map_err(|e| e.to_string())?;
        answer.into_stream().map_err(|e| e.to_string())
    };
    stream::once_future(opened).flat_map(move |opened| match opened {
        Ok(items) => {
            let watched = watched.clone();
            items.take_while(move |_| watched.item()).filter_map(window).boxed()
        }
        Err(why) => stream::once(Err(why)).boxed(),
    })
}

/// The levels `item` brings; `None` before a window ended.
fn window(item: Result<Vec<u8>, Error>) -> Option<Result<LevelsOwned, String>> {
    match item {
        Ok(bytes) => decode::<LiveOwned>(&bytes).map(|live| live.levels).transpose(),
        Err(error) => Some(Err(error.to_string())),
    }
}
