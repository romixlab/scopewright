//! Whether the tracks a view reads are still in its project (TL-368): a tape removed, a result dropped or an undo takes
//! them away while the view stays open. It then says so and offers Remove, and shows them again once they are back.

use std::collections::BTreeSet;
use sw_api::sw_api_types::{WidgetRefOwned, WidgetSourceOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, is_taken_off};
use sw_panels::{Changes, Home};
use ve_basics::calls::Trigger as _;
use ve_theme::{Tip, Tone};
use ve_widget::Widget;
use ve_widget::context::Context;
use ww_api::prelude::MaxLen;

/// What a view says once its tracks left the project.
pub(crate) const REMOVED: &str = "The tracks this view shows were removed from the project, or computed anew. The view shows them \
                       again once they are back, such as by an undo or a redo.";
/// The runs a view reads, looked at in each frame.
#[derive(Default)]
pub(crate) struct Kept {
    /// What wakes the view's window once the session's tracks changed; `None` without a session.
    changes: Option<Changes>,
    /// The runs a lane drew at some look. One that no lane draws any more is gone, though its bytes may still read.
    drawn: BTreeSet<RunId>,
    gone: bool,
}

impl Kept {
    /// The look of a widget made in the context `cx`, whose window is `home`.
    pub(crate) fn of(cx: &Context, home: &Home) -> Self {
        let changes = sw_panels::api(cx, home).map(|api| sw_panels::change_feed(api, moves_tracks));
        Self { changes, ..Self::default() }
    }

    /// Looks whether every one of `tracks` is still in the store of `captures`. A change of the session's tracks wakes the
    /// window of `ctx` for the next look.
    pub(crate) fn look(&mut self, ctx: &egui::Context, captures: &Captures, tracks: &[TrackRef]) {
        if let Some(changes) = &mut self.changes
            && changes.start(ctx)
        {
            // each frame looks: the feed is followed for its wake
            changes.done(ctx);
        }
        let store = captures.store();
        let written = store.snapshot().map(|shown| shown.runs).unwrap_or_default();
        self.gone = false;
        for track in tracks {
            if store.stack(track.track).iter().any(|layer| layer.run == track.run) {
                self.drawn.insert(track.run);
            } else if !written.contains_key(&track.run) {
                self.gone |= self.drawn.contains(&track.run) || !is_held(store, track.run);
            }
        }
    }

    /// Whether the last look missed a track.
    pub(crate) fn is_gone(&self) -> bool {
        self.gone
    }
}

/// Whether a change of kind `what` may take tracks out of the session or bring them back.
fn moves_tracks(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Tapes | ChangeKind::Sources | ChangeKind::Jobs)
}

/// Whether `store` holds `run`, and neither hides it nor keeps it off the timeline after an undo.
fn is_held(store: &Store, run: RunId) -> bool {
    store.run_state(run).is_some_and(|state| !state.hidden) && !is_taken_off(&store.project().state(), run)
}

/// Says in place of the content of `view`, which is of `kind` and bound to `source`, that its tracks are `missing`, and
/// offers to remove it.
pub fn missing_ui(ui: &mut egui::Ui, view: &dyn Widget, missing: &str, named: (&str, Option<WidgetSourceOwned>)) {
    ve_theme::props::notice(ui, Tone::Crit, missing);
    remove_ui(ui, view, named);
}

/// Offers to remove `view` of `kind`, bound to `source`, which cannot show what it is bound to.
// spirit-level: allow(ui-destructive-unconfirmed) it closes a view that shows nothing; the recorded data stays
pub(crate) fn remove_ui(ui: &mut egui::Ui, view: &dyn Widget, (kind, source): (&str, Option<WidgetSourceOwned>)) {
    let remove = Tip::new("Remove")
        .text("Closes this view and takes it out of the layout. The recorded data stays.")
        .show(ui.button("Remove"));
    if remove.clicked()
        && let Ok(kind) = MaxLen::new(kind.to_owned())
    {
        sw_panels::ask_to_close(ui.ctx(), view, WidgetRefOwned { kind, source, instance: 0 });
    }
}
