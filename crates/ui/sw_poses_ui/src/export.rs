//! "Export…" of the view (FILE-36): a picture of the robot as it stands, a film of it over a span with a lane below it or without,
//! and the data of the tracks that move its joints.

use crate::portrait::RobotPortrait;
use crate::rows::Row;
use egui::Vec2;
use sw_api_types::{SessionTime, TimeRange, TrackId};
use sw_commands::Commands;
use sw_export_ui::{ExportRequest, ExportSource, FilmView, First, PictureFact, PictureRequest, PictureView};
use sw_timeline_ui::{Exported, exported};

/// The robot of the view that is exported.
pub(crate) struct Exports<'a> {
    pub(crate) commands: &'a Commands,
    /// The pose set.
    pub(crate) set: &'a str,
    pub(crate) rows: &'a [Row],
    /// The rows whose joints are selected.
    pub(crate) selected: &'a [usize],
    /// The time it stands at; `None`: as its file has it.
    pub(crate) head: Option<SessionTime>,
    /// How large it is on screen, in points.
    pub(crate) points: Vec2,
}

impl Exports<'_> {
    /// What the export window asks about it, and what draws its pictures.
    pub(crate) fn asked(&self, ctx: &egui::Context) -> (ExportRequest, RobotPortrait) {
        let commands = self.commands.kept_to_project();
        let drawn = RobotPortrait::new(ctx, &commands, (self.set, self.head));
        let tracks = lanes_of(self.rows.iter());
        let Exported { mut sources, spans, lanes } = exported(ctx, &commands, &tracks);
        let hulls = sources.iter().filter_map(ExportSource::hull);
        let extent = hulls.reduce(|all, hull| TimeRange { start: all.start.min(hull.start), end: all.end.max(hull.end) });
        let no_data = sources.is_empty().then(|| "No track moves a joint of the robot".to_owned());
        if sources.is_empty() {
            sources.push(ExportSource {
                name: self.set.to_owned(),
                whats: Vec::new(),
                channels: Vec::new(),
                is_sound: false,
                sounds: Vec::new(),
                runs: Vec::new(),
            });
        }
        let film = if no_data.is_some() {
            Err("No track moves a joint of the robot, so it stands still")
        } else {
            let selected = lanes_of(self.selected.iter().filter_map(|row| self.rows.get(*row)));
            Ok(FilmView::Robot {
                set: self.set.to_owned(),
                beside: selected.first().copied(),
                lanes,
            })
        };
        let picture = PictureRequest { views: vec![self.picture(&commands.session_name(), extent)] };
        (ExportRequest { sources, picture, first: First::Picture, spans, no_data, film }, drawn)
    }

    /// The picture of it in the project called `project`, whose tracks cover `extent`.
    fn picture(&self, project: &str, extent: Option<TimeRange>) -> PictureView {
        let fact = |name: &str, value: &str| PictureFact { name: name.to_owned(), value: value.to_owned() };
        let mut facts = vec![fact("Project", project), fact("Pose set", self.set)];
        if let Some(head) = self.head {
            facts.push(fact("Session time", &sw_panels::clock::text(head)));
        }
        PictureView {
            label: "This view",
            about: "The robot in the pose of the playhead, from where the view looks at it now",
            title: self.set.to_owned(),
            facts,
            points: self.points,
            no_span: Some("The picture is of one moment: move the playhead to take another"),
            extent,
        }
    }
}

/// The lanes of the joints of `rows`, each once.
fn lanes_of<'a>(rows: impl Iterator<Item = &'a Row>) -> Vec<TrackId> {
    let mut tracks: Vec<TrackId> = Vec::new();
    for lane in rows.flat_map(|row| &row.lanes) {
        if !tracks.contains(&lane.track) {
            tracks.push(lane.track);
        }
    }
    tracks
}
