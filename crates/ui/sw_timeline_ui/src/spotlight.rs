//! The light on what the pointer is over (TL-365): the app's settings `timeline.spotlight`, `timeline.spotlight_animation`,
//! `timeline.torch_width` and `timeline.card_update`, given to the timelines of all windows.

use eventfull_timeline::theme::Theme;
use eventfull_timeline::widget::Timeline;
use eventfull_view::events::TORCH_RANGE_PX;
use std::time::Duration;
use sw_across::Across;
use sw_settings::{CardUpdate, SpotlightAnimation, TimelineSettings, TorchWidth};

const _: () = assert!(
    TORCH_RANGE_PX.0 == TorchWidth::MIN && TORCH_RANGE_PX.1 == TorchWidth::MAX,
    "the setting takes the widths a timeline does"
);

/// The light as the app's settings say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Spotlight {
    on: bool,
    animation: SpotlightAnimation,
    torch: TorchWidth,
    card: CardUpdate,
}

impl Default for Spotlight {
    fn default() -> Self {
        Self::from(TimelineSettings::default())
    }
}

impl From<TimelineSettings> for Spotlight {
    fn from(settings: TimelineSettings) -> Self {
        Self {
            on: settings.spotlight,
            animation: settings.spotlight_animation,
            torch: settings.torch_width,
            card: settings.card_update,
        }
    }
}

/// Lights what the pointer is over as `settings` say, in every timeline. The window calls it each frame.
pub fn give_spotlight(ctx: &egui::Context, settings: TimelineSettings) {
    Across::of(ctx).give(Spotlight::from(settings));
}

/// Sets the settings last given on `timeline` and in the `theme` it is drawn with; the defaults until one was given.
pub(crate) fn follow(ctx: &egui::Context, timeline: &mut Timeline, theme: &mut Theme) {
    let given = Across::of(ctx).show(ctx, |given: &mut Spotlight| *given);
    timeline.set_spotlight(given.on);
    theme.sizes.torch_px = f32::from(given.torch.points());
    let ease = given.animation.millis().map_or(Duration::ZERO, |time| Duration::from_millis(time.get().into()));
    theme.motion = theme.motion.eased(ease);
    theme.motion.card_update = Duration::from_millis(given.card.millis().get().into());
}
