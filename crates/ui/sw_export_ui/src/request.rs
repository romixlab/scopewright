//! What a view offers the export window.

use egui::Vec2;
use eventfull_export_picture::PictureFact;
use sw_api::sw_exports_api::{ExportKind, ExportWhatOwned, TableExportOwned};
use sw_api_types::{DataPathOwned, SessionTime, TimeRange, TrackId, TrackPair};

/// What a view offers to export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    /// The tracks or the tables it is of, one of them exported at a time: an XY view has one or two. Never empty.
    pub sources: Vec<ExportSource>,
    /// The pictures it can draw of itself.
    pub picture: PictureRequest,
    /// What is chosen at first.
    pub first: First,
    /// The spans the view has.
    pub spans: ViewSpans,
    /// Why no data can be exported, only a picture: the view is of another project than the one in front.
    pub no_data: Option<String>,
    /// The film of it, or why there is none.
    pub film: Result<FilmView, &'static str>,
}

/// The film a view offers: its playhead moves over the span chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilmView {
    /// A lane with its head and the time axis.
    Lane(TrackId),
    /// Two series against each other.
    Xy(TrackPair),
    /// A robot in its pose at the playhead (FILE-36).
    Robot {
        /// Its pose set.
        set: String,
        /// The lane drawn below it at first; `None`: the robot alone.
        beside: Option<TrackId>,
        /// The lanes that can be drawn below it, with their names.
        lanes: Vec<(TrackId, String)>,
    },
}

impl FilmView {
    /// Why a table, a chart and a spectrum have no film.
    pub const ONLY: &'static str = "Only a lane, an XY view or a robot can be a video";
}

/// What a window has chosen at first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum First {
    /// What the source is: samples, frames, levels, items, a table.
    Track,
    /// This kind.
    Kind(ExportKind),
    /// This format, by the id the commands name it with, for the data of the source that it takes.
    Format(String),
    /// The picture.
    Picture,
}

/// A track or a table of the project to export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSource {
    /// The name on its lane, or that of the table.
    pub name: String,
    /// What can be exported of it, a kind each. The span and the channels are the window's choice.
    pub whats: Vec<ExportWhatOwned>,
    /// The names of its channels, in order; a choice where there are several.
    pub channels: Vec<String>,
    /// Whether its samples are a sound, which goes to sound formats first.
    pub is_sound: bool,
    /// The other lanes of its project that are a sound, with their names: a film of the source may play one of them.
    pub sounds: Vec<(TrackId, String)>,
    /// The runs that draw its lane, in order of their starts.
    pub runs: Vec<RunChoice>,
}

impl ExportSource {
    /// The table at `path` of the project, called `name`: its rows, and what the steps found that made it.
    pub fn table(name: String, path: DataPathOwned) -> Self {
        let asked = TableExportOwned { path };
        Self {
            name,
            whats: vec![ExportWhatOwned::Table(asked.clone()), ExportWhatOwned::Findings(asked)],
            channels: Vec::new(),
            is_sound: false,
            sounds: Vec::new(),
            runs: Vec::new(),
        }
    }

    /// Where the table lies; `None` for a track.
    pub(crate) fn table_path(&self) -> Option<&DataPathOwned> {
        self.whats.iter().find_map(|what| match what {
            ExportWhatOwned::Table(asked) | ExportWhatOwned::Findings(asked) => Some(&asked.path),
            _ => None,
        })
    }

    /// From the start of its first run to the end of its last; `None` without one.
    pub fn hull(&self) -> Option<TimeRange> {
        let spans = self.runs.iter().map(|run| run.span);
        spans.reduce(|all, span| TimeRange { start: all.start.min(span.start), end: all.end.max(span.end) })
    }
}

/// A run on a track.
#[derive(Clone, Debug, PartialEq)]
pub struct RunChoice {
    /// The name of the file it is from; `None` for a recording.
    pub name: Option<String>,
    /// What it covers.
    pub span: TimeRange,
}

/// The spans a view has, each with why it cannot be taken now.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSpans {
    /// The span selected.
    pub selection: Result<TimeRange, String>,
    /// What that is in this view.
    pub about_selection: &'static str,
    /// What the timeline shows.
    pub visible: Result<TimeRange, String>,
}

/// The pictures a view can draw of itself.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureRequest {
    /// Each with a name of its own; never empty.
    pub views: Vec<PictureView>,
}

/// A picture a view can draw.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureView {
    /// What it is called: "This lane".
    pub label: &'static str,
    /// What it shows.
    pub about: &'static str,
    /// The first name of the file.
    pub title: String,
    /// Where it is from: they stand below the view and in the file. The window adds the span.
    pub facts: Vec<PictureFact>,
    /// The size first offered, in points.
    pub points: Vec2,
    /// Whether it is drawn over the span chosen; else as the view stood, with why.
    pub no_span: Option<&'static str>,
    /// What all of it covers where that is more than the track exported, as of a picture of every lane; `None`: the track.
    pub extent: Option<TimeRange>,
}

/// The picture the window asks a view to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureOf {
    /// The place of the picture among [PictureRequest::views].
    pub view: usize,
    /// The span; `None`: as the view stood.
    pub span: Option<TimeRange>,
    /// Where the playhead stands, for a frame of a film; `None`: as the view stood.
    pub at: Option<SessionTime>,
    /// The lane drawn below a robot, over the span (FILE-36); `None`: none.
    pub beside: Option<TrackId>,
}
