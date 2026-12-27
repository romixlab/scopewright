//! One who reads a shared stream.

use super::kept::{At, Nth, Piece, Place};
use super::{Opened, Shared, copy_of};
use crate::lock::locked;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_lite::stream;
use std::collections::VecDeque;
use std::sync::Arc;
use wire_weaver::by_path::PathAnswer;
use wire_weaver::call::{Error, item_stream};
use wire_weaver::stream::{Cursor, Positioned};
use ww_si::Count;
use ww_si::units::Item;

/// One who reads a shared stream; the last one dropped closes it.
pub(super) struct Reader {
    shared: Arc<Shared>,
    id: u64,
    /// What it is given before the pieces kept.
    ahead: VecDeque<Piece>,
    /// The number of its next piece.
    nth: Nth,
    place: Place,
    skips_backfill: bool,
}

impl Reader {
    /// A reader of `shared` from now on, or from the cursor `from`.
    pub(super) fn join(shared: Arc<Shared>, from: Option<Cursor>) -> Self {
        let mut state = locked(&shared.state);
        let id = state.readers;
        state.readers += 1;
        let start = state.place.start(&state.kept, from);
        // a counted stream that told no session yet gave nothing a new reader misses; a plain one goes on from now
        let nth = if state.is_positioned() {
            state.kept.first()
        } else {
            state.kept.end()
        };
        drop(state);
        let (ahead, nth, skips_backfill) =
            start.map_or((VecDeque::new(), nth, false), |start| (start.pieces, start.nth, start.skips_backfill));
        Self { shared, id, ahead, nth, place: Place::default(), skips_backfill }
    }

    /// The answer to the one who asked, once the device gave its own.
    pub(super) async fn answer(mut self) -> Result<PathAnswer, Error> {
        match poll_fn(|cx| self.poll_opened(cx)).await {
            Opened::Plain(opened) => {
                let items = stream::poll_fn(move |cx| self.poll_next(cx).map(|piece| piece.map(|piece| given(piece, plain))));
                Ok(PathAnswer::Stream { opened, items: item_stream(items) })
            }
            Opened::Positioned(opened) => {
                let items = stream::poll_fn(move |cx| self.poll_next(cx).map(|piece| piece.map(|piece| given(piece, positioned))));
                Ok(PathAnswer::Positioned { opened, items: item_stream(items) })
            }
            Opened::Refused(result) => Ok(PathAnswer::Bytes(result)),
            Opened::Failed(error) => Err(copy_of(&error)),
        }
    }

    fn poll_opened(&self, cx: &Context<'_>) -> Poll<Opened> {
        self.shared.wakers.insert(self.id, cx.waker().clone());
        loop {
            if let Some(opened) = locked(&self.shared.state).opened.clone() {
                return Poll::Ready(opened);
            }
            if self.shared.step(self.id).is_pending() {
                return Poll::Pending;
            }
        }
    }

    fn poll_next(&mut self, cx: &Context<'_>) -> Poll<Option<Piece>> {
        self.shared.wakers.insert(self.id, cx.waker().clone());
        loop {
            if let Some(piece) = self.ahead.pop_front() {
                self.place.pass(&piece);
                return Poll::Ready(Some(piece));
            }
            let (at, is_over) = {
                let state = locked(&self.shared.state);
                (state.kept.at(self.nth), state.is_over())
            };
            match at {
                At::Piece(piece) => {
                    self.nth += Count::<Item, u64>::new(1);
                    if self.takes(&piece) {
                        self.place.pass(&piece);
                        return Poll::Ready(Some(piece));
                    }
                }
                At::Gone(missed) => self.skip_to_newest(missed),
                At::Ahead if is_over => return Poll::Ready(None),
                At::Ahead => {
                    if self.shared.step(self.id).is_pending() {
                        return Poll::Pending;
                    }
                }
            }
        }
    }

    /// Whether `piece` is for this reader: one that came during a backfill run is not given the rest of it.
    fn takes(&mut self, piece: &Piece) -> bool {
        if self.skips_backfill && piece.is_backfill() {
            self.skips_backfill = !matches!(piece, Piece::Positioned(Positioned::BackfillDone));
            return false;
        }
        if matches!(piece, Piece::Positioned(Positioned::Session(_))) {
            self.skips_backfill = false;
        }
        true
    }

    /// Goes on with the newest item, told what it missed: at least `missed` items are kept no more.
    fn skip_to_newest(&mut self, missed: Count<Item, u64>) {
        fell_behind(missed);
        let state = locked(&self.shared.state);
        self.nth = state.kept.end();
        self.ahead = self.place.missed(&state.place);
        self.skips_backfill = state.place.is_backfilling();
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.wakers.remove(self.id);
        // another reader takes what this one was woken for
        self.shared.wakers.wake_but(None);
    }
}

/// What a reader gets for `piece`, an item as `of_stream` takes it out.
fn given<T>(piece: Piece, of_stream: fn(Piece) -> Option<T>) -> Result<T, Error> {
    match piece {
        Piece::Broken(error) => Err(copy_of(&error)),
        piece => of_stream(piece).ok_or_else(|| Error::internal("a stream gave an item of another kind of stream")),
    }
}

/// The item of a plain stream.
fn plain(piece: Piece) -> Option<Vec<u8>> {
    if let Piece::Plain(item) = piece { Some(item) } else { None }
}

/// The item of a counted or reliable stream.
fn positioned(piece: Piece) -> Option<Positioned<Vec<u8>>> {
    if let Piece::Positioned(item) = piece { Some(item) } else { None }
}

/// A reader did not take `missed` items of a stream before they were dropped: it goes on with the newest.
fn fell_behind(missed: Count<Item, u64>) {
    logweaver_marks::warn!(
        name: "stream.reader_behind",
        "a reader of a device's stream fell behind and missed {missed} items",
        missed: u64 = missed.get()
    );
}
