//! The levels a spectrogram lane shows where it sets none of its own (TL-304): the app's setting
//! `timeline.spectrogram_levels`, given to the timelines through egui's memory.

use eventfull_view::heatmap::{LevelSpan, LevelsShown};
use sw_settings::SpectrogramLevels;

/// Where the setting is kept, in egui's memory.
fn given_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::spectrogram_levels")
}

/// Shows `levels` on the spectrogram lanes of `ctx`'s timelines that set none of their own; all until it is called. The
/// window calls it each frame from the setting `timeline.spectrogram_levels`.
pub fn give_levels(ctx: &egui::Context, levels: SpectrogramLevels) {
    ctx.data_mut(|d| d.insert_temp(given_id(), levels));
}

/// The levels last given.
pub(crate) fn given(ctx: &egui::Context) -> LevelsShown {
    match ctx.data(|d| d.get_temp(given_id())).unwrap_or_default() {
        SpectrogramLevels::All => LevelsShown::All,
        SpectrogramLevels::Quietest => LevelsShown::Quietest,
        SpectrogramLevels::Db60 => LevelsShown::Span(LevelSpan::new(60)),
        SpectrogramLevels::Db80 => LevelsShown::Span(LevelSpan::new(80)),
        SpectrogramLevels::Db90 => LevelsShown::Span(LevelSpan::new(90)),
        SpectrogramLevels::Db120 => LevelsShown::Span(LevelSpan::new(120)),
    }
}
