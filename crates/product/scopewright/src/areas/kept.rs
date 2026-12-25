//! An area made of what a window drew and of its picture.

use sw_api::sw_api_types::ww_si::Count;
use sw_api::sw_api_types::{AreaId, AreaOwned, AreaPoint, AreaTool, PictureAboutOwned, ProposedTime, SessionId, TimeFrom, cut_list};
use ve_picture::{Outline, Tool};

/// The area `outline` goes around in `project`, with what is `about` on its picture. The app numbers it as it is kept.
pub(crate) fn area_of(outline: &Outline, project: Option<SessionId>, about: &PictureAboutOwned) -> AreaOwned {
    let points = outline.points().iter().map(|point| AreaPoint { x: point.x, y: point.y });
    AreaOwned {
        id: AreaId(0),
        project,
        tool: match outline.tool {
            Tool::Rectangle => AreaTool::Rectangle,
            Tool::Lasso => AreaTool::Lasso,
            Tool::Stroke => AreaTool::Stroke,
        },
        outline: cut_list(points),
        time: time_drawn(project, about),
        about: about.clone(),
        // TODO(AI-37): what the widgets under it tell
        widgets: cut_list([]),
        widgets_left_out: Count::new(0),
    }
}

/// The start of the part of the project's timeline in the drawing.
fn time_drawn(project: Option<SessionId>, about: &PictureAboutOwned) -> Option<ProposedTime> {
    let mut own = about.timelines.iter().filter(|timeline| Some(timeline.project) == project);
    let range = own.find_map(|timeline| timeline.range)?;
    Some(ProposedTime { at: range.start, from: TimeFrom::Drawing })
}
