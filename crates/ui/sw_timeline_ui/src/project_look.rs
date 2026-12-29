//! How the project in front of a window has the timeline drawn (DATA-11), over the app's settings.
//!
//! Two windows may show two projects, so each keeps its own, unlike what all windows share.

use egui::{Context, Id};
use sw_settings::TimelineSettings;

fn id(ctx: &Context) -> Id {
    Id::unique(("sw_timeline_ui::project_look", ctx.viewport_id()))
}

/// Has the timelines of this window drawn as `settings` say, those of the project in front; none leaves them to the app's. The
/// window calls it each frame.
pub fn give_project_timeline(ctx: &Context, settings: Option<TimelineSettings>) {
    let id = id(ctx);
    ctx.data_mut(|data| match settings {
        Some(settings) => {
            data.insert_temp(id, settings);
        }
        None => data.remove::<TimelineSettings>(id),
    });
}

/// What the project in front of this window says.
pub(crate) fn own(ctx: &Context) -> Option<TimelineSettings> {
    let id = id(ctx);
    ctx.data(|data| data.get_temp(id))
}

#[cfg(test)]
mod tests {
    use super::give_project_timeline;
    use crate::lane_folds::LaneFolds;
    use sw_settings::{SpectrogramLevels, TimelineSettings};

    #[test]
    fn a_projects_own_look_goes_before_the_apps_until_another_is_in_front() {
        let ctx = egui::Context::default();
        let app = TimelineSettings::default();
        crate::give_lane_folds(&ctx, app);
        crate::give_levels(&ctx, app.spectrogram_levels);
        let before = (LaneFolds::given(&ctx), crate::levels::given(&ctx));
        let own = TimelineSettings {
            fold_lanes: !app.fold_lanes,
            spectrogram_levels: SpectrogramLevels::Db60,
            ..app
        };
        give_project_timeline(&ctx, Some(own));
        assert_eq!(LaneFolds::given(&ctx), LaneFolds::from(own));
        assert_ne!(crate::levels::given(&ctx), before.1);
        give_project_timeline(&ctx, None);
        assert_eq!((LaneFolds::given(&ctx), crate::levels::given(&ctx)), before);
    }
}
