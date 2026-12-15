//! The streams the view watches, polled once per frame without blocking: their items go to the watch of their
//! place.

use crate::state::Places;
use std::task::{Context, Poll};
use sw_tree::{Flow, Path, Watch};
use wire_weaver::call::ItemStream;

/// Most streams watched at once; one more is refused and the view says so.
pub(crate) const LIVE_MAX: usize = 16;

/// Most items of one stream taken in a frame; the rest come in the next one.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 256;

/// A stream being watched.
struct Live {
    path: Path,
    items: ItemStream<Vec<u8>>,
}

/// The streams being watched.
#[derive(Default)]
pub(crate) struct Lives {
    live: Vec<Live>,
}

impl Lives {
    /// Watches `items` of the stream at `path`, in its place's watch.
    ///
    /// # Errors
    ///
    /// The reason when [`LIVE_MAX`] streams are watched already; the stream is dropped, which closes it.
    pub(crate) fn add(&mut self, path: Path, items: ItemStream<Vec<u8>>) -> Result<(), String> {
        if self.live.len() >= LIVE_MAX {
            return Err(format!("At most {LIVE_MAX} streams are watched at once; stop one first."));
        }
        self.live.retain(|live| live.path != path);
        self.live.push(Live { path, items });
        Ok(())
    }

    /// Whether the stream at `path` is watched.
    pub(crate) fn is_live(&self, path: &Path) -> bool {
        self.live.iter().any(|live| &live.path == path)
    }

    /// How many streams are watched.
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }

    /// Stops watching the stream at `path`: dropping it closes it.
    pub(crate) fn stop(&mut self, path: &Path, places: &mut Places) {
        self.live.retain(|live| &live.path != path);
        if let Some(watch) = places.entry(path).watch.as_mut() {
            watch.set(Flow::Stopped);
        }
    }

    /// Ends every stream in its watch of `places`: the device went away.
    pub(crate) fn clear(&mut self, places: &mut Places) {
        for live in self.live.drain(..) {
            if let Some(watch) = places.entry(&live.path).watch.as_mut() {
                watch.set(Flow::Ended);
            }
        }
    }

    /// Takes the items that came since the last frame into the watches of `places`; one that waits wakes `ctx`.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, places: &mut Places) {
        if self.live.is_empty() {
            return;
        }
        let waker = ve_basics::calls::waker(ctx);
        let mut cx = Context::from_waker(&waker);
        self.live.retain_mut(|live| {
            let watch = places.entry(&live.path).watch.get_or_insert_with(Watch::new);
            for _ in 0..ITEMS_PER_FRAME_MAX {
                match live.items.as_mut().poll_next(&mut cx) {
                    Poll::Ready(Some(Ok(item))) => watch.push(item),
                    Poll::Ready(Some(Err(error))) => {
                        watch.set(Flow::Failed(error.to_string()));
                        return false;
                    }
                    Poll::Ready(None) => {
                        watch.set(Flow::Ended);
                        return false;
                    }
                    Poll::Pending => return true,
                }
            }
            ctx.request_repaint();
            true
        });
    }
}
