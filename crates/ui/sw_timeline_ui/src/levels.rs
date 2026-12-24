//! The levels a spectrogram lane shows where it sets none of its own (TL-304): the app's setting
//! `timeline.spectrogram_levels`, given to the timelines of all windows.

use eventfull_view::heatmap::{LevelSpan, LevelsShown};
use sw_panels::across::Across;
use sw_settings::SpectrogramLevels;

/// The setting last given.
#[derive(Default, PartialEq)]
struct Given(SpectrogramLevels);

/// Shows `levels` on the spectrogram lanes of the timelines that set none of their own; all until it is called. The
/// window calls it each frame from the setting `timeline.spectrogram_levels`.
pub fn give_levels(ctx: &egui::Context, levels: SpectrogramLevels) {
    Across::of(ctx).give(Given(levels));
}

/// The levels last given.
pub(crate) fn given(ctx: &egui::Context) -> LevelsShown {
    match Across::of(ctx).show(ctx, |Given(levels)| *levels) {
        SpectrogramLevels::All => LevelsShown::All,
        SpectrogramLevels::Quietest => LevelsShown::Quietest,
        SpectrogramLevels::Db60 => LevelsShown::Span(LevelSpan::new(60)),
        SpectrogramLevels::Db80 => LevelsShown::Span(LevelSpan::new(80)),
        SpectrogramLevels::Db90 => LevelsShown::Span(LevelSpan::new(90)),
        SpectrogramLevels::Db120 => LevelsShown::Span(LevelSpan::new(120)),
    }
}
