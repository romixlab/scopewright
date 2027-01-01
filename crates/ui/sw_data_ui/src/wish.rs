//! What the page asks the app to open: a file dialog, a window and another crate's tile are the app's. And what the app made,
//! for the page to pick.

use crate::acts::Act;
use crate::moment::RowTimes;
use sw_across::Across;
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_api_types::ProjectId;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned, SessionId, TimeRange};
use sw_api::sw_data_api::StepRefOwned;
use sw_api::sw_script_api::ScriptId;
#[cfg(not(target_arch = "wasm32"))]
use sw_export_ui::First;
use sw_recipe_ui::StepName;

/// What a table asks the timeline to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineWish {
    /// The time of the rows picked in a table of the project; what is in front stays there.
    Moments(RowTimes),
    /// This span; the timeline comes to the front.
    Span(TimeRange),
    /// The timeline itself, where a span is selected and made into a table.
    Selection,
}

/// What a click on the Data page asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataWish {
    /// Choose a file to import and open the import window on it.
    Import,
    /// Choose a file for the project to keep as it is.
    KeepFile,
    /// Take in what the clipboard holds: this text, or without one what the app finds there.
    Paste(Option<String>),
    /// Open the tile of this table or grid of the project.
    Entry(DataPathOwned),
    /// Open the tile of this entry of another place.
    Elsewhere(DataRefOwned),
    /// Open the view that runs a step on these tables of the project.
    Step(Vec<DataPathOwned>),
    /// Open the view that runs a recipe on each of these tables of the project.
    EachRecipe(Vec<DataPathOwned>),
    /// Open the tile of this table of the project and its export window.
    Export(DataPathOwned),
    /// The same with this format chosen, as `session.exports` names it.
    ExportAs(DataPathOwned, String),
    /// Put the example data into the project.
    Example,
    /// Show something on the timeline.
    OnTimeline(TimelineWish),
    /// Open that view with this step, which the person chose in the menu of the table there.
    StepOf(DataPathOwned, StepName),
    /// Call the module of this entry about that table of the project (DATA-26).
    CallModule(DataPathOwned, StepRefOwned),
    /// Open the panel of the recipe there, of the one that made the table there, or of a new one on that table.
    Recipe(DataPathOwned),
    /// Open the settings of the project, in the Settings window.
    Settings,
    /// Open the tile of this script, or one that offers a new script.
    Script(Option<ScriptId>),
}

impl DataWish {
    /// What `act` asks, where it is about no entry.
    pub(crate) fn of_none(act: Act) -> Option<Self> {
        Some(match act {
            Act::SetSetting => Self::Settings,
            Act::NewScript => Self::Script(None),
            Act::Import => Self::Import,
            Act::FromSelection => Self::OnTimeline(TimelineWish::Selection),
            Act::KeepFile => Self::KeepFile,
            Act::Example => Self::Example,
            _ => return None,
        })
    }
}

/// The entry the app made last in a session, for the page there to pick.
#[derive(Default)]
struct Made(Option<(SessionId, DataPathOwned)>);

/// Tells which session is in front in the window of a tile.
pub(crate) type SessionInFront = Box<dyn Fn() -> SessionId + Send>;

/// Tells the Data page of `session` that the app put an entry at `path`: the page shows and picks it, now or once it is open.
pub fn show_entry(ctx: &egui::Context, session: SessionId, path: DataPathOwned) {
    Across::of(ctx).change(|Made(held)| *held = Some((session, path)));
}

/// The entry to pick in `session`, told since the last call.
pub(crate) fn take_made(ctx: &egui::Context, session: SessionId) -> Option<DataPathOwned> {
    Across::of(ctx).show(ctx, |Made(held)| held.take_if(|(of, _)| *of == session).map(|(_, path)| path))
}

/// The table to export that no tile took yet.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Exported(Option<(ProjectId, DataPathOwned, Option<String>)>);

/// Has the tile of the table at `path` of `project` open its export window, with `format` chosen where one is named, now or once it is open.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_entry(ctx: &egui::Context, project: ProjectId, (path, format): (DataPathOwned, Option<String>)) {
    Across::of(ctx).change(|Exported(held)| *held = Some((project, path, format)));
}

/// What is to be chosen first in the export window of the table at `path` of the project that `project` tells, where one was asked
/// for since the last call.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn take_export(ctx: &egui::Context, project: impl Fn() -> ProjectId, path: &DataPathOwned) -> Option<First> {
    Across::of(ctx).show(ctx, |Exported(held)| {
        held.take_if(|(of, at, _)| at == path && *of == project())
            .map(|(_, _, format)| format.map_or(First::Track, First::Format))
    })
}

/// Keeps `wish`, made in `session`, for the app, over an earlier one it did not take.
pub(crate) fn tell(ctx: &egui::Context, session: SessionId, wish: DataWish) {
    Across::of(ctx).hand(session, wish);
}

/// What the Data page asked since the last call, in any window, in a session that `is_own`; the app follows it.
pub fn take_wish(ctx: &egui::Context, is_own: impl Fn(SessionId) -> bool) -> Option<DataWish> {
    Across::of(ctx).take(ctx, is_own)
}

#[cfg(test)]
mod tests {
    use super::{DataWish, export_entry, take_export, take_wish, tell};
    use sw_api::sw_api_types::{DataPathOwned, ProjectId, SessionId};
    use sw_export_ui::First;
    use ww_api::prelude::MaxLen;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_table_to_export_goes_once_to_the_tile_of_its_path_in_its_project() {
        let ctx = egui::Context::default();
        let path = |text: &str| DataPathOwned(MaxLen::new(text.to_owned()).expect("a short path"));
        let (project, other) = (ProjectId([1; 16]), ProjectId([2; 16]));
        let format = "org.example.bench/log".to_owned();
        export_entry(&ctx, project, (path("data/gain"), Some(format.clone())));
        assert!(take_export(&ctx, || other, &path("data/gain")).is_none(), "a table of another project");
        assert!(take_export(&ctx, || project, &path("data/loss")).is_none());
        assert_eq!(take_export(&ctx, || project, &path("data/gain")), Some(First::Format(format)));
        assert!(take_export(&ctx, || project, &path("data/gain")).is_none(), "taken once");
    }

    #[test]
    fn a_wish_goes_once_to_the_window_of_its_session() {
        let ctx = egui::Context::default();
        tell(&ctx, SessionId(3), DataWish::Import);
        assert_eq!(take_wish(&ctx, |id| id == SessionId(4)), None, "another session's window leaves it");
        assert_eq!(take_wish(&ctx, |id| id == SessionId(3)), Some(DataWish::Import));
        assert_eq!(take_wish(&ctx, |_| true), None, "taken once");
    }
}
