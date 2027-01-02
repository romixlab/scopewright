//! The timeline's layout as its project holds it: the lanes' order, sizes and groups, and of a comparison (PLAT-32)
//! each compared project in lanes of its own. Kept with `session.set_layout` once a change of it settles, so the
//! project opens again as it was left.

use crate::lane_folds::LaneFolds;
use eventfull_view::LayoutOwned;
use eventfull_view::numbers::LaneNumbers;
use sw_api::sw_session_api::{LAYOUT_BYTES_MAX, ViewLayoutOwned};
use sw_capture::eventfull_store::ClockNames;
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// The layout the panel draws, as its project holds it or as it was last sent.
pub(crate) struct Kept {
    /// The layout as last read or sent, its clocks by their names in the project.
    sent: LayoutOwned,
    calls: Started<()>,
    /// What the last keep that failed came to, until the next one goes through.
    failed: Option<String>,
}

impl Kept {
    /// The layout of the project `commands` shows, and its keeper; a project that holds none yet, or none this version
    /// reads, starts with the layout named `fresh`, its lanes folding as the app's settings say and the numbers in items
    /// as graphs (TL-378), not kept until it changes.
    pub(crate) fn of(commands: &Commands, (fresh, folds): (&str, LaneFolds)) -> (LayoutOwned, Self) {
        let held = commands.view_layout().and_then(|bytes| read(&bytes, &commands.captures().store().clock_names()));
        let layout = held.unwrap_or_else(|| {
            let mut layout = LayoutOwned::new(fresh);
            folds.set(&mut layout);
            // a layout the project holds stays as it is
            layout.numbers = LaneNumbers::Graphs;
            layout
        });
        (layout.clone(), Self { sent: layout, calls: Started::new(), failed: None })
    }

    /// Makes `change` to `layout`, one the app makes by itself: a layout the project keeps is not kept anew for it alone.
    pub(crate) fn by_itself(&mut self, layout: &mut LayoutOwned, change: impl FnOnce(&mut LayoutOwned) -> bool) -> bool {
        let is_kept = *layout == self.sent;
        let is_changed = change(layout);
        if is_kept && is_changed {
            self.sent = layout.clone();
        }
        is_changed
    }

    /// Takes the answer of the last keep, and keeps `layout` through `api` when it changed and no button is held: a
    /// drag ends before its layout is kept. `names` tells how the project keeps each clock.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, api: Option<&Api>, (layout, names): (&LayoutOwned, &ClockNames)) {
        for done in self.calls.poll() {
            self.failed = done.err().map(|failure| format!("The layout was not kept: {failure}"));
        }
        if !self.calls.is_empty() {
            ctx.request_repaint();
            return;
        }
        if ctx.input(|input| input.pointer.any_down()) || *layout == self.sent {
            return;
        }
        let (Some(api), Ok(bytes)) = (api, saved(layout, names).to_ww_bytes_owned()) else {
            return;
        };
        let Ok(kept) = MaxLen::<Vec<u8>, LAYOUT_BYTES_MAX>::new(bytes) else {
            self.failed = Some(format!("The layout was not kept: it passed {LAYOUT_BYTES_MAX} bytes"));
            self.sent = layout.clone();
            return;
        };
        let call = |caller: sw_api::Caller| async move {
            let layout = ViewLayoutOwned { bytes: kept };
            caller.session().set_layout(&caller.cx(), layout).await.map_err(Failed::from)
        };
        if self.calls.start(|| sw_panels::spawn(api, "timeline.keep_layout", call)).is_ok() {
            self.sent = layout.clone();
        }
    }

    /// What the last keep that failed came to.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// The layout saved as `bytes`, its clocks by their names in the project of `names`; `None` for one this version cannot
/// read.
fn read(bytes: &[u8], names: &ClockNames) -> Option<LayoutOwned> {
    let mut layout = LayoutOwned::from_ww_bytes_owned(bytes).ok()?;
    layout.load_clocks(names);
    Some(layout)
}

/// `layout` as a project keeps it: a clock of a recording with that recording, since its name is no key of a file.
fn saved(layout: &LayoutOwned, names: &ClockNames) -> LayoutOwned {
    let mut saved = layout.clone();
    saved.save_clocks(names);
    saved
}

#[cfg(test)]
mod tests {
    use super::{read, saved};
    use eventfull_view::{GroupKeyOwned, LayoutOwned};
    use sw_capture::{Captures, EventsTrack, Tick, TrackHints};
    use sw_session_clock::SessionClock;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned;

    #[test]
    fn a_group_on_a_recordings_clock_is_kept_with_that_recording_and_read_again() {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let mut run = captures.begin(7).expect("a run");
        let text = EventsTrack {
            label: "text",
            dimensions: &[],
            item_crate: sw_items::ITEMS_VERSION,
            item_path: "Text",
            item_wire: sw_items::WIRE,
            spans: false,
        };
        run.add_events(&text, TrackHints::default()).expect("a track");
        let names = captures.store().clock_names();
        let folded = GroupKeyOwned::User {
            clock: Some(captures.clock().key()),
            run: None,
            name: "mine".to_owned(),
        };
        let mut layout = LayoutOwned::new("session");
        assert!(layout.set_collapsed(&folded, true));

        let kept = saved(&layout, &names);
        let GroupKeyOwned::User { run: named, .. } = &kept.collapsed[0] else {
            panic!("the group folded, not {:?}", kept.collapsed)
        };
        assert_eq!(*named, Some(run.id()), "kept with the recording whose clock it is");
        assert_eq!(read(&kept.to_ww_bytes_owned().expect("encodes"), &names), Some(layout.clone()), "the same layout");
        // a layout of a version before had the key alone
        assert_eq!(read(&layout.to_ww_bytes_owned().expect("encodes"), &names), Some(layout));
    }
}
