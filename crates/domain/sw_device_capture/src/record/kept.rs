//! A lane that goes on after its stream ended: the stream is opened again once its device is back, and the device's
//! clock is followed.

use super::{Backfill, Items, Lane, Taken, Turn, Untimed, not_written};
use crate::head::HeadClock;
use core::task::{Context, Poll};
use eventfull_time::Tick;
use std::sync::Arc;
use sw_clock::DeviceClock;
use wire_weaver::call::{BoxFuture, Error};

/// How a lane goes on once its stream ended.
pub(super) struct Kept {
    again: Box<dyn FnMut() -> BoxFuture<'static, Option<Items>> + Send>,
    clock: Arc<dyn Fn() -> Option<DeviceClock> + Send + Sync>,
    /// The stream being opened again; `None` while it is open.
    opening: Option<BoxFuture<'static, Option<Items>>>,
}

impl Kept {
    /// The items of `items` themselves, and how they go on if they do.
    pub(super) fn split(items: Items) -> (Items, Option<Self>) {
        match items {
            Items::Kept { items, again, clock } => (*items, Some(Self { again, clock, opening: None })),
            items => (items, None),
        }
    }
}

impl Items {
    /// The next item.
    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Taken, Error>>> {
        match self {
            Self::Plain(items) => futures_lite::Stream::poll_next(items.as_mut(), cx).map(|next| next.map(|item| item.map(Taken::Plain))),
            Self::Positioned(items) => {
                futures_lite::Stream::poll_next(items.as_mut(), cx).map(|next| next.map(|item| item.map(Taken::Positioned)))
            }
            Self::Observed { updates, .. } => {
                futures_lite::Stream::poll_next(updates.as_mut(), cx).map(|next| next.map(|item| item.map(Taken::Observed)))
            }
            Self::Kept { items, .. } => items.poll(cx),
        }
    }
}

impl Lane {
    /// Ready once the stream is open, with whether it is: `false` when it is never opened again.
    pub(super) fn opened(&mut self, cx: &mut Context<'_>) -> Poll<bool> {
        let Some(kept) = &mut self.kept else { return Poll::Ready(true) };
        let Some(opening) = &mut kept.opening else {
            return Poll::Ready(true);
        };
        let Poll::Ready(items) = opening.as_mut().poll(cx) else {
            return Poll::Pending;
        };
        kept.opening = None;
        let Some(items) = items else {
            given_up(&self.name);
            return Poll::Ready(false);
        };
        self.untimed = Untimed::of(&items);
        self.items = items;
        reopened(&self.name);
        Poll::Ready(true)
    }

    /// Takes the device's clock as last read, for the items to come.
    pub(super) fn follow_clock(&mut self) {
        let Some(kept) = &self.kept else { return };
        let clock = (kept.clock)();
        let boot = |clock: Option<DeviceClock>| clock.map(|clock| clock.boot());
        if boot(clock) != boot(self.clock) {
            // The device started anew: its times count from another boot.
            self.head = HeadClock::new(clock);
        }
        self.clock = clock;
    }

    /// Has the stream that ended at `at` opened again; its track has a gap up to the first item after that.
    pub(super) fn reopen(&mut self, at: Tick) -> Turn {
        let Some(kept) = &mut self.kept else { return Turn::Ends };
        // The ended items are let go before the stream is opened again.
        self.items = Items::Plain(Box::pin(futures_lite::stream::empty()));
        kept.opening = Some((kept.again)());
        self.head.restart();
        self.session = None;
        self.backfill = Backfill::Done;
        self.epoch = None;
        let slot = self.slot.clone();
        let mut slot = crate::locked(&slot);
        // An empty slot: the recording stopped.
        let Some(track) = slot.as_mut() else { return Turn::Ends };
        if let Err(error) = track.write_first() {
            not_written(&self.name, &error);
            return Turn::Ends;
        }
        self.lost(track, at);
        Turn::Goes
    }
}

fn reopened(name: &str) {
    logweaver_marks::info!(name: "record.reopened", "{stream} is recorded again", stream: str = name);
}

fn given_up(name: &str) {
    logweaver_marks::warn!(name: "record.given_up", "{stream} is recorded no more, it did not open again", stream: str = name);
}
