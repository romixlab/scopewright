//! The view in a tile: its kind, and what a layout saves of it.

use crate::panel::{RobotPanel, Saved};
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api_types::{DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_panels::{Home, WidgetKind};
use sw_poses::ROBOT_VIEW;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// How the name of the file of a pose set ends.
const ENDING: &str = ".kdl";

inventory::submit!(WidgetKind {
    kind: ROBOT_VIEW,
    about: "A robot in the pose of the playhead, with its joints and the tracks that move them",
    traits: &[],
    spawn: |source| {
        let bound = match source {
            Some(WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path })) => Some(path.0.to_string()),
            _ => None,
        };
        Box::new(RobotWidget { bound, ..RobotWidget::default() })
    },
});

/// The name of the pose set whose file lies at `path` of a project; `None` for another file.
pub(crate) fn set_at(path: &str) -> Option<&str> {
    let name = path.strip_prefix(sw_poses::kept::FOLDER)?.strip_prefix('/')?.strip_suffix(ENDING)?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// One robot of the project.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RobotWidget {
    /// Settings: the path of the pose set in the project.
    bound: Option<String>,
    /// Visual: the list of the joints is folded away.
    is_list_shut: bool,
    /// Visual: the robot is shown beside its setpoints. Not chosen until the view is drawn: a demo opens with them (PLAT-87).
    is_setpoint_shown: Option<bool>,
    /// Visual: the timelines show the robot as a row of small pictures.
    is_row_shown: bool,
    #[serde(skip)]
    panel: Option<RobotPanel>,
    #[serde(skip)]
    home: Home,
}

/// Whether `widget` is a Robot view.
pub fn is_robot(widget: &dyn Widget) -> bool {
    widget.typetag_name() == "RobotWidget"
}

#[typetag::serde]
impl Widget for RobotWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        let through = sw_panels::api(cx, &self.home).zip(sw_panels::commands(cx));
        let name = self.bound.as_deref().and_then(set_at);
        let panel = through.zip(name);
        self.panel = panel.map(|(through, name)| RobotPanel::new(through, name.to_owned(), &self.home));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(panel) = &mut self.panel {
            panel.moved(&self.home);
        }
    }

    fn base_title(&self) -> &'static str {
        "Robot"
    }

    fn widget_text(&self) -> WidgetText {
        let name = self.bound.as_deref().and_then(set_at);
        name.map_or_else(|| self.base_title().into(), |name| sw_panels::shown_name(name).into())
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.bound.as_deref().and_then(set_at).is_none() {
            let text = "This view names no robot: import one by File > Import > Robot or mesh.";
            ve_theme::props::notice(ui, Tone::Crit, text);
            return;
        }
        let is_of_demo = self.panel.as_ref().is_some_and(RobotPanel::is_of_demo);
        let saved = Saved {
            is_list_shut: &mut self.is_list_shut,
            is_setpoint_shown: self.is_setpoint_shown.get_or_insert(is_of_demo),
            is_row_shown: &mut self.is_row_shown,
        };
        sw_panels::show(self.panel.as_mut(), ui, |panel, ui| panel.ui(ui, saved));
    }

    fn frame_spec(&self) -> FrameSpec {
        let stats = self.panel.as_ref().map(RobotPanel::stats).unwrap_or_default();
        FrameSpec {
            about: "A robot in the pose of the playhead. Each joint holds the last value its track had. Drag to turn the view, with \
                    the middle button to move it; the wheel zooms. A part drawn grey has no known place. A see-through robot shows its setpoints or another recording."
                .to_owned(),
            stats,
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::set_at;

    #[test]
    fn only_a_pose_set_is_shown() {
        assert_eq!(set_at("files/poses/arm.kdl"), Some("arm"));
        assert_eq!(set_at("files/poses/old/arm.kdl"), None);
        assert_eq!(set_at("files/poses/.kdl"), None);
        assert_eq!(set_at("files/models/arm.kdl"), None);
    }
}
