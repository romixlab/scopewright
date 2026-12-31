//! Where the frames of cameras are on a window, so that a picture leaves them blank for an agent that may not see them (CAM-3).

use crate::scene::Shown;
use egui::{LayerId, Rect};
use sw_api::sw_api_types::SessionId;
use sw_commands::CameraLeave;
use sw_timeline_ui::Looked;

/// The kind of the Camera view, as a tile is saved.
const VIEW: &str = "CameraWidget";

/// Where cameras are on a window, each with its project; `None` for one of no project.
#[derive(Clone, Default)]
pub(crate) struct Cameras {
    /// The Camera views, and the lanes of cameras once the timelines told of theirs.
    spots: Vec<(Option<SessionId>, Rect)>,
    /// The timelines, whose lanes nobody told yet.
    timelines: Vec<(Option<SessionId>, Rect)>,
}

impl Cameras {
    /// Those of the window `shown`, on `layer` alone where one is given: a tile under another layer is not on its picture.
    pub(crate) fn on(shown: &Shown, layer: Option<LayerId>) -> Self {
        let mut found = Self::default();
        for tile in shown.tiles.iter().chain(&shown.gone) {
            let Some(place) = tile.place.filter(|place| layer.is_none_or(|layer| place.layer == layer)) else {
                continue;
            };
            let spot = (tile.seen.project, place.rect);
            if tile.kind == VIEW {
                found.spots.push(spot);
            } else if tile.is_timeline {
                found.timelines.push(spot);
            }
        }
        found
    }

    /// These and the `later` ones.
    pub(crate) fn and(mut self, later: Self) -> Self {
        self.spots.extend(later.spots);
        self.timelines.extend(later.timelines);
        self
    }

    /// These with the lanes the timelines told in `looked`. A timeline that told nothing may show a camera, so all of it counts.
    pub(crate) fn told(mut self, looked: &[Looked]) -> Self {
        let silent = |(project, _): &(Option<SessionId>, Rect)| !looked.iter().any(|looked| Some(looked.project) == *project);
        self.spots.extend(self.timelines.extract_if(.., |timeline| silent(timeline)));
        self.timelines.clear();
        self.spots
            .extend(looked.iter().flat_map(|looked| looked.cameras().map(|rect| (Some(looked.project), rect))));
        self
    }

    /// Those that `leave` does not let see.
    pub(crate) fn hidden_from(&self, leave: CameraLeave) -> Vec<Rect> {
        let hidden = self.spots.iter().filter(|(project, _)| !leave.sees(*project));
        hidden.map(|(_, rect)| *rect).collect()
    }

    /// The projects of those in `within`, each once.
    pub(crate) fn projects(&self, within: Rect) -> Vec<Option<SessionId>> {
        let mut projects = Vec::new();
        for (project, _) in self.spots.iter().filter(|(_, rect)| rect.intersect(within).is_positive()) {
            if !projects.contains(project) {
                projects.push(*project);
            }
        }
        projects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn rect(left: f32) -> Rect {
        Rect::from_min_max(pos2(left, 0.0), pos2(left + 10.0, 10.0))
    }

    #[test]
    fn a_timeline_that_told_nothing_counts_as_a_camera_and_a_leave_is_for_its_project() {
        let (one, two) = (Some(SessionId(1)), Some(SessionId(2)));
        let cameras = Cameras {
            spots: vec![(one, rect(0.0))],
            timelines: vec![(two, rect(20.0))],
        }
        .told(&[]);
        assert_eq!(cameras.hidden_from(CameraLeave::None), [rect(0.0), rect(20.0)]);
        assert_eq!(cameras.hidden_from(CameraLeave::Of(SessionId(1))), [rect(20.0)]);
        assert!(cameras.hidden_from(CameraLeave::All).is_empty());
        assert_eq!(cameras.projects(rect(5.0)), [one], "the other is not on it");
    }
}
