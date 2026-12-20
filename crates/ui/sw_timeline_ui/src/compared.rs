//! A comparison's view (PLAT-32): the layout its project holds, each compared project in lanes of its own, kept with
//! `session.set_layout` once a change of it settles, so the comparison opens again as it was left.

use eventfull_view::LayoutOwned;
use sw_api::sw_session_api::{LAYOUT_BYTES_MAX, ViewLayoutOwned};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// The layout of the comparison the panel draws, as its project holds it or as it was last sent.
pub(crate) struct Kept {
    /// The layout's bytes as last read or sent.
    sent: Vec<u8>,
    calls: Started<()>,
    /// What the last keep that failed came to, until the next one goes through.
    failed: Option<String>,
}

impl Kept {
    /// The layout of the comparison `commands` shows, and its keeper; `None` for a session that is no comparison.
    pub(crate) fn of(commands: &Commands) -> Option<(LayoutOwned, Self)> {
        let bytes = commands.view_layout()?;
        let layout = LayoutOwned::from_ww_bytes_owned(&bytes).ok()?;
        Some((layout, Self { sent: bytes, calls: Started::new(), failed: None }))
    }

    /// Takes the answer of the last keep, and keeps `layout` through `api` when it changed and no button is held: a
    /// drag ends before its layout is kept.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, api: Option<&Api>, layout: &LayoutOwned) {
        for done in self.calls.poll() {
            self.failed = done.err().map(|failure| format!("The layout was not kept: {failure}"));
        }
        if !self.calls.is_empty() {
            ctx.request_repaint();
            return;
        }
        if ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        let (Some(api), Ok(bytes)) = (api, layout.to_ww_bytes_owned()) else {
            return;
        };
        if bytes == self.sent {
            return;
        }
        let Ok(kept) = MaxLen::<Vec<u8>, LAYOUT_BYTES_MAX>::new(bytes.clone()) else {
            self.failed = Some(format!("The layout was not kept: it passed {LAYOUT_BYTES_MAX} bytes"));
            self.sent = bytes;
            return;
        };
        let call = |caller: sw_api::Caller| async move {
            let layout = ViewLayoutOwned { bytes: kept };
            caller.session().set_layout(&caller.cx(), layout).await.map_err(Failed::from)
        };
        if self.calls.start(|| sw_panels::spawn(api, "timeline.keep_layout", call)).is_ok() {
            self.sent = bytes;
        }
    }

    /// What the last keep that failed came to.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}
