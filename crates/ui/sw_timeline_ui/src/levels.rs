//! The levels a spectrogram lane shows where it sets none of its own (TL-304): the app's setting
//! `timeline.spectrogram_levels`, given to the timelines of all windows.

use eventfull_view::heatmap::{LevelSpan, LevelsShown};
use sw_across::Across;
use sw_settings::SpectrogramLevels;

/// The least span of a spectrogram's colours by default: noise alone, some 13 dB from its floor to its top, stays dark,
/// and a loud recording's signal, 40 dB over its noise, still takes the brightest colour. 60 dB would dim it.
const LEAST_SPAN: LevelSpan = LevelSpan::new(40);

/// The setting last given.
#[derive(Default, PartialEq)]
struct Given(SpectrogramLevels);

/// Shows `levels` on the spectrogram lanes of the timelines that set none of their own; the default until it is
/// called. The window calls it each frame from the setting `timeline.spectrogram_levels`.
pub fn give_levels(ctx: &egui::Context, levels: SpectrogramLevels) {
    Across::of(ctx).give(Given(levels));
}

/// The setting that holds in the window of `ctx`: the project's own, else the one last given.
fn setting(ctx: &egui::Context) -> SpectrogramLevels {
    let own = crate::project_look::own(ctx).map(|own| own.spectrogram_levels);
    own.unwrap_or_else(|| Across::of(ctx).show(ctx, |Given(levels)| *levels))
}

/// The levels that hold in the window of `ctx`.
pub(crate) fn given(ctx: &egui::Context) -> LevelsShown {
    match setting(ctx) {
        SpectrogramLevels::All => LevelsShown::All,
        SpectrogramLevels::Quietest => LevelsShown::Quietest,
        SpectrogramLevels::Db60 => LevelsShown::Span(LevelSpan::new(60)),
        SpectrogramLevels::Db80 => LevelsShown::Span(LevelSpan::new(80)),
        SpectrogramLevels::Db90 => LevelsShown::Span(LevelSpan::new(90)),
        SpectrogramLevels::Db120 => LevelsShown::Span(LevelSpan::new(120)),
    }
}

/// The least span of the lanes' colours: [LEAST_SPAN] at the default setting; none at levels a person picked, which show
/// as they are.
pub(crate) fn least(ctx: &egui::Context) -> Option<LevelSpan> {
    (setting(ctx) == SpectrogramLevels::default()).then_some(LEAST_SPAN)
}
