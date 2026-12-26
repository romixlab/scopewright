//! Whether lanes fold to one line and how high a folded one is (TL-318): the app's settings `timeline.fold_lanes` and
//! `timeline.folded_height`, given to the timelines of all windows. A project's layout keeps what the
//! timeline's own settings set for it, until the app's change.

use crate::project_look;
use eventfull_view::{FOLDED_PX_LIMITS, LayoutOwned};
use sw_across::Across;
use sw_settings::{FoldedHeight, TimelineSettings};

const _: () = assert!(
    *FOLDED_PX_LIMITS.start() == FoldedHeight::MIN && *FOLDED_PX_LIMITS.end() == FoldedHeight::MAX,
    "the setting takes the heights a layout does"
);

/// How lanes fold, as the app's settings say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LaneFolds {
    on: bool,
    height: FoldedHeight,
}

impl Default for LaneFolds {
    fn default() -> Self {
        Self::from(TimelineSettings::default())
    }
}

impl From<TimelineSettings> for LaneFolds {
    fn from(settings: TimelineSettings) -> Self {
        Self { on: settings.fold_lanes, height: settings.folded_height }
    }
}

/// Folds the lanes of the timelines as `settings` say. The window calls it each frame.
pub fn give_lane_folds(ctx: &egui::Context, settings: TimelineSettings) {
    Across::of(ctx).give(LaneFolds::from(settings));
}

impl LaneFolds {
    /// The settings last given, the project's own first; the defaults until then.
    pub(crate) fn given(ctx: &egui::Context) -> Self {
        if let Some(own) = project_look::own(ctx) {
            return Self::from(own);
        }
        Across::of(ctx).show(ctx, |given| *given)
    }

    /// Sets them in `layout`; the default height is written as none.
    pub(crate) fn set(self, layout: &mut LayoutOwned) {
        layout.lanes_stay_open = !self.on;
        layout.folded_px = (self.height != FoldedHeight::default()).then_some(self.height.points());
    }

    /// Sets the settings of `ctx` in `layout` where they changed since the last frame.
    pub(crate) fn follow(&mut self, ctx: &egui::Context, layout: &mut LayoutOwned) {
        let given = Self::given(ctx);
        if *self != given {
            *self = given;
            given.set(layout);
        }
    }
}
