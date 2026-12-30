//! The bus's received frames, followed on the session's runtime and put in the panel's table once per frame of the window,
//! without blocking.

use crate::request::Rx;
use egui::Context;
use sw_can::table::{Came, FrameTable};
use sw_panels::window_time;
use ve_basics::calls::im_promise::{Follow, FollowEnd};
use wire_weaver::stream::Positioned;
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::RxFrameOwned;
use ww_si::{Count, Millis, Nanos, Overflow, Prefix, Rounding};

/// Most items taken in a frame of the window; the rest come in the next one.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 1_024;
/// How long after the stream stopped it is opened again.
const REOPEN: Millis<u64> = Millis::new(1_000);

/// The bus's `rx` stream and what came on it.
#[derive(Default)]
pub(crate) struct Receiving {
    follow: Option<Follow<Rx>>,
    table: FrameTable,
    /// Why the stream stopped, and when it is opened again on the window's clock.
    stopped: Option<(String, Millis<u64>)>,
}

impl Receiving {
    pub(crate) fn table(&self) -> &FrameTable {
        &self.table
    }

    /// Begins the table anew; the stream goes on.
    pub(crate) fn clear(&mut self) {
        self.table.clear();
    }

    /// Why nothing is received though the bus is reached.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.stopped.as_ref().map(|(why, _)| why.as_str())
    }

    /// Whether the stream of a bus that is reached should be opened now. Asks `ctx` for the frame in which it should.
    pub(crate) fn wants_open(&self, ctx: &Context) -> bool {
        if self.follow.is_some() {
            return false;
        }
        let Some((_, until)) = &self.stopped else { return true };
        let left = until.saturating_sub(window_time(ctx));
        ctx.request_repaint_after(left.into());
        left == Millis::new(0)
    }

    /// Follows `follow`, the bus's `rx` stream on its way.
    pub(crate) fn open(&mut self, follow: Follow<Rx>) {
        self.follow = Some(follow);
    }

    /// Closes the stream: the bus is no longer reached. The table stays.
    pub(crate) fn close(&mut self) {
        self.follow = None;
        self.stopped = None;
    }

    /// Takes the frames that came since the last frame of the window.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        let Some(follow) = self.follow.as_mut() else { return };
        let items = follow.take(ITEMS_PER_FRAME_MAX);
        let is_more = follow.has_items();
        let end = if is_more { None } else { follow.ended() };
        if let Some(skipped) = follow.gap() {
            self.table.lost(Count::new(skipped));
        }
        for item in items {
            if let Err(why) = take(&mut self.table, item) {
                self.stop(ctx, why);
                return;
            }
            self.stopped = None;
        }
        if is_more {
            ctx.request_repaint();
        }
        match end {
            None => {}
            Some(FollowEnd::Ended) => self.stop(ctx, "the bus's stream of frames ended".to_owned()),
            Some(FollowEnd::Lost) => self.stop(ctx, "the session stopped following the bus's frames".to_owned()),
            Some(FollowEnd::Full(full)) => self.stop(ctx, format!("the stream of frames was not opened: {full}")),
        }
    }

    fn stop(&mut self, ctx: &Context, why: String) {
        self.follow = None;
        self.stopped = Some((why, window_time(ctx).saturating_add(REOPEN)));
        ctx.request_repaint_after(REOPEN.into());
    }
}

/// Puts one item of the stream in `table`.
fn take(table: &mut FrameTable, item: Rx) -> Result<(), String> {
    let item = match item {
        Rx::Item(item) => item.map_err(|error| error.to_string())?,
        Rx::Refused(why) => return Err(why),
    };
    match item {
        Positioned::Item { t, value, .. } => {
            let received = RxFrameOwned::from_ww_bytes_owned(&value).map_err(|error| format!("a frame does not read: {error}"))?;
            let at = t
                .and_then(|t| t.to_in::<i64>(Prefix::Nano, Rounding::NearestEven, Overflow::Checked))
                .map(Nanos::new);
            table.push(Came { at, frame: received.frame });
        }
        Positioned::Gap { units, .. } => table.lost(Count::new(units)),
        _ => {}
    }
    Ok(())
}
