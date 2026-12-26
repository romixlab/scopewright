//! Where an export's data comes from.

use crate::about;
use sw_api_types::RunId;
use sw_capture::DEVICE_DIMENSION;
use sw_project_reader::{Project, ProjectError, Run, RunKind};
use sw_session::Tapes;
use sw_session_api::ExportWhatOwned;
use ww_tape::TrackDefOwned;

/// Where an export's data comes from, as its file says.
#[derive(Debug, Clone, Default)]
pub struct Origin {
    /// The project's name.
    pub project: String,
    /// The file the track was read from; `None` for a recorded one.
    pub file: Option<String>,
    /// The app's version.
    pub app: String,
    /// The runs of the tracks, whose names and starts a format that holds runs apart tells.
    pub runs: Vec<Run>,
}

impl Origin {
    /// Where `what` of `tapes`, the recordings of `project`, comes from, as version `app` of the app writes it.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the runs of the project do not read.
    pub fn of(what: &ExportWhatOwned, tapes: &Tapes, (project, app): (String, String)) -> Result<Self, ProjectError> {
        // Each file once: several tracks are often of one.
        let mut files: Vec<String> = Vec::new();
        for track in what.tracks() {
            let file = tapes.run(track.run).and_then(|(_, run)| run.file().map(str::to_owned));
            files.extend(file.filter(|file| !files.contains(file)));
        }
        let runs = Project::of(tapes)?.runs().to_vec();
        let file = (!files.is_empty()).then(|| files.join(", "));
        Ok(Self { project, file, app, runs })
    }

    /// The run `id`; `None` where it is not known.
    pub(crate) fn run(&self, id: RunId) -> Option<&Run> {
        self.runs.iter().find(|run| run.id() == id)
    }

    /// The same for the run `id` alone.
    pub(crate) fn of_run(&self, id: RunId) -> Self {
        let run = self.run(id);
        let file = run.filter(|run| run.kind() == RunKind::File).map(|run| run.name().to_owned());
        Self {
            project: self.project.clone(),
            file,
            app: self.app.clone(),
            runs: run.into_iter().cloned().collect(),
        }
    }

    /// What the track `def` was read from: the file, else the device.
    pub(crate) fn source(&self, def: &TrackDefOwned) -> String {
        let device = || about::dimension(def, DEVICE_DIMENSION).map(str::to_owned);
        self.file.clone().or_else(device).unwrap_or_default()
    }
}
