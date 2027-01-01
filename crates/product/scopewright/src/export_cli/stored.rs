//! The file of a project, exported without the app. It is opened to read only: nothing is written into it or locked, and
//! a program that writes it goes on.

use super::output::{Forward, Output, writable};
use super::told::{Told, far};
use super::wanted::{Kind, Offer, Wanted, tracks};
use super::{Ended, FORWARD_ONLY};
use core::ops::ControlFlow;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_api::sw_exports_api::{
    ExportKind, ExportRefused, ExportWhatOwned, FramesExportOwned, ItemsExport, LevelsExportOwned, SeriesExportOwned, SpectrogramExport,
};
use sw_capture::{Captures, Tick};
use sw_export::{Chosen, ExportError, Layers, Modules, OpenError, Origin, Pace, Progress, Ready, WriteError};
use sw_project_reader::{Project, Run};
use sw_session::Tapes;
use sw_session_clock::SessionClock;
use sw_settings::ExportsSettings;
use sw_settings::project_keys::ProjectValue;
use vc_ui::{Exit, ExitError};
use ww_api::prelude::MaxLen;

/// The record of a session that writes nothing.
const NO_RECORD: [u8; 16] = [0; 16];

/// A project's file, open to read.
struct Stored {
    tapes: Tapes,
    project: Project,
}

/// A track of a project with the runs that hold it.
struct Lane {
    name: String,
    track: TrackId,
    runs: Vec<Run>,
}

impl Stored {
    /// Opens the project in `file`, its time counted from the start of its first dated run, as the app that recorded it
    /// counts it.
    fn open(file: &Path) -> Result<Self, ExitError> {
        if !file.is_file() {
            return Err(Exit::BAD_ARGS.error(format!("there is no file {}", file.display())));
        }
        let since_1970 = Self::counted_from(file, Tick(0))?;
        // a run whose start does not read says so when it is exported
        let dated = since_1970.project.runs().iter().filter_map(|run| run.started().ok().flatten());
        match dated.map(|start| start.get()).min() {
            Some(start) => Self::counted_from(file, Tick(start)),
            None => Ok(since_1970),
        }
    }

    /// Opens the project in `file` with its time 0 at `zero` of UTC.
    fn counted_from(file: &Path, zero: Tick) -> Result<Self, ExitError> {
        let unread = || Exit::FAILURE.error(format!("{} does not open as a project", file.display()));
        let captures = Captures::open_still(file, SessionClock::new(NO_RECORD, zero)).map_err(|error| unread().with_source(error))?;
        let tapes = Tapes::stored(captures, NO_RECORD).map_err(|error| unread().with_source(error))?;
        let project = Project::of(&tapes).map_err(|error| unread().with_source(error))?;
        Ok(Self { tapes, project })
    }

    fn captures(&self) -> &Captures {
        self.tapes.captures()
    }

    /// Its tracks, and in words the runs that do not read.
    fn lanes(&self) -> (Vec<Lane>, Vec<String>) {
        let (mut lanes, mut unread): (Vec<Lane>, Vec<String>) = (Vec::new(), Vec::new());
        let mut places = std::collections::BTreeMap::new();
        for run in self.project.runs() {
            let tracks = match run.tracks() {
                Ok(tracks) => tracks,
                Err(error) => {
                    unread.push(format!("the run {} does not read: {}", run.name(), error.text()));
                    continue;
                }
            };
            for track in tracks {
                let at = *places.entry(track.id()).or_insert(lanes.len());
                match lanes.get_mut(at) {
                    Some(lane) => lane.runs.push(run.clone()),
                    None => lanes.push(Lane {
                        name: track.name().to_owned(),
                        track: track.id(),
                        runs: vec![run.clone()],
                    }),
                }
            }
        }
        (lanes, unread)
    }

    /// What of `lane` is written: its `kind`, over the span that `wanted` asks for.
    fn what(&self, lane: &Lane, kind: Kind, wanted: &Wanted) -> Result<ExportWhatOwned, ExitError> {
        let unread = || Exit::FAILURE.error(format!("the track {} does not read", lane.name));
        let run = lane.runs.first().map(Run::id).ok_or_else(unread)?;
        let track = TrackRef { run, track: lane.track };
        let span = if wanted.is_span() { self.span(lane, wanted)? } else { None };
        Ok(match kind {
            Kind::Series => ExportWhatOwned::Series(SeriesExportOwned { track, span, channels: MaxLen::default() }),
            Kind::Items => ExportWhatOwned::Items(ItemsExport { track, span }),
            Kind::Frames => ExportWhatOwned::Frames(FramesExportOwned { tracks: only(track), span }),
            Kind::Levels => ExportWhatOwned::Levels(LevelsExportOwned { tracks: only(track), span }),
            Kind::Spectrogram => ExportWhatOwned::Spectrogram(SpectrogramExport { track, span }),
        })
    }

    /// The span of `lane` that `wanted` asks for, on the clock of the session.
    fn span(&self, lane: &Lane, wanted: &Wanted) -> Result<Option<TimeRange>, ExitError> {
        let unread = || Exit::FAILURE.error(format!("where the track {} lies does not read", lane.name));
        let reach = sw_export::reach(self.captures(), lane.track).map_err(|error| unread().with_source(error))?;
        let mut first: Option<i64> = None;
        for run in &lane.runs {
            let origin = run.origin().map_err(|error| unread().with_source(error))?.0;
            first = Some(first.map_or(origin, |first| first.min(origin)));
        }
        let start = first.unwrap_or_default();
        let (from, to) = wanted.span(start, reach.map_or(start, |reach| reach.end().0))?;
        let at = |nanos| SessionTime::new(Nanos::new(nanos));
        let backwards = |error| Exit::FAILURE.error("the span ends before it starts").with_source(error);
        TimeRange::new(at(from), at(to)).map(Some).map_err(backwards)
    }

    /// Opens `what` of this project, which lies in `file`, for `format` to write to `path`.
    fn ready(&self, (file, what): (&Path, &ExportWhatOwned), format: Chosen, path: &Path) -> Result<Ready, WriteError> {
        let project = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let origin = Origin::of(what, &self.tapes, (project, env!("CARGO_PKG_VERSION").to_owned())).map_err(OpenError::from)?;
        let opened = sw_export::open(self.captures(), what, &origin, &sw_describers::describers())?;
        sw_export::ready(opened, format, path)
    }

    /// The runs of `lane` that something still writes, or whose writer went away.
    fn open_runs(lane: &Lane) -> impl Iterator<Item = RunId> {
        lane.runs.iter().filter(|run| run.is_open()).map(Run::id)
    }
}

/// What the project in `file` sets (DATA-11); the value is empty where this version does not read it.
pub(super) fn settings(file: &Path) -> Result<Vec<ProjectValue>, ExitError> {
    let unread = |error| Exit::FAILURE.error(format!("{} does not open as a project", file.display())).with_source(error);
    let captures = Captures::open_still(file, SessionClock::new(NO_RECORD, Tick(0))).map_err(unread)?;
    let value = |stored: sw_data::settings::Stored| ProjectValue { key: stored.key, value: stored.value.unwrap_or_default() };
    Ok(sw_data::settings::values(captures.store()).into_iter().map(value).collect())
}

/// A list of `track` alone, for a command that takes at most `MAX`.
fn only<const MAX: usize>(track: TrackRef) -> MaxLen<Vec<TrackRef>, MAX> {
    MaxLen::new(vec![track]).expect("every command takes one track")
}

/// Writes what is `wanted` of the project in `file` to `output`, until `stop` is set.
pub(super) fn export(
    (file, settings): (&Path, &ExportsSettings),
    wanted: &Wanted,
    (output, out): (&Output, &mut dyn Write),
    (told, stop): (&Told<'_>, &AtomicBool),
) -> Result<Ended, ExitError> {
    let modules = modules()?;
    let format = chosen(&modules, (wanted, settings), output)?;
    let ready = prepared((file, &modules), (wanted, format), output, told)?;
    let pace = pace(told, stop);
    let written = match output {
        Output::File(_) => write(ready, file, told, &pace)?,
        Output::Standard => forward(ready, out, &pace)?,
    };
    match written {
        Ok(()) => Ok(Ended::Done),
        Err(WriteError::Export(ExportError::Stopped)) => Ok(Ended::Stopped),
        Err(error) => Err(not_exported(wanted, error)),
    }
}

/// Opens the project in `file` and what is `wanted` of it, for `format` to write to `output`. Says what the project and the
/// file will not hold.
fn prepared(
    (file, modules): (&Path, &Modules),
    (wanted, format): (&Wanted, Chosen),
    output: &Output,
    told: &Told<'_>,
) -> Result<Ready, ExitError> {
    let stored = Stored::open(file)?;
    let (lanes, unread) = stored.lanes();
    unread.iter().for_each(|why| told.warn(why));
    stored.project.notes().iter().for_each(|note| told.warn(&note.text));
    let lane = wanted.lane(&lanes, |lane| &lane.name)?;
    if Stored::open_runs(lane).next().is_some() {
        told.warn("the recording is not finished: the export holds what is on disk now");
    }
    let kind = wanted.kind(&offers(modules, stored.captures(), lane.track))?;
    let what = stored.what(lane, kind, wanted)?;
    let path = match output {
        Output::File(path) => path.clone(),
        Output::Standard => PathBuf::from(format!("export.{}", format.extension())),
    };
    let ready = stored.ready((file, &what), format, &path).map_err(|error| not_exported(wanted, error))?;
    ready.losses().iter().for_each(|loss| told.warn(loss));
    Ok(ready)
}

/// Tells the progress of an export, and stops it once `stop` is set.
fn pace(told: &Told<'_>, stop: &AtomicBool) -> impl Fn(Progress) -> ControlFlow<()> {
    move |progress| {
        told.progress(far(progress));
        if stop.load(Ordering::Acquire) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// The format `wanted` of `modules`, as `settings` set it; refused where `output` cannot take its files.
fn chosen(modules: &Modules, (wanted, settings): (&Wanted, &ExportsSettings), output: &Output) -> Result<Chosen, ExitError> {
    let known = modules.formats();
    if !known.iter().any(|format| format.id.as_str() == wanted.format) {
        return Err(wanted.no_format(known.iter().map(|format| format.id.to_string())));
    }
    let layers = Layers { program: Some(settings), project: "", export: "" };
    let format = modules.choose(&wanted.format, &layers).map_err(|error| {
        Exit::CONFIG
            .error("the settings of the format are not taken")
            .with_source(OpenError::Refused(error))
    })?;
    if *output == Output::Standard && format.goes_back() {
        return Err(Exit::BAD_ARGS.error(FORWARD_ONLY));
    }
    Ok(format)
}

/// The error for a track that was found and not written, for `why`.
fn not_exported(wanted: &Wanted, why: WriteError) -> ExitError {
    let failed = Exit::FAILURE.error(format!("the track {} was not exported", wanted.track));
    match why {
        WriteError::Open(OpenError::Refused(ExportRefused::TooShort { .. })) => failed.with_source("no sample was recorded in this time"),
        why => failed.with_source(why),
    }
}

/// Writes `ready` to its files, over those that are there but never over `source`, the project it is of.
fn write(ready: Ready, source: &Path, told: &Told<'_>, pace: Pace<'_>) -> Result<Result<(), WriteError>, ExitError> {
    let targets = ready.targets().to_vec();
    let source = source.canonicalize().ok();
    for target in &targets {
        writable(target)?;
        if source.is_some() && target.canonicalize().ok() == source {
            return Err(Exit::BAD_ARGS.error(format!("{} is the project itself", target.display())));
        }
    }
    let there: Vec<PathBuf> = targets.iter().filter(|target| sw_export::is_there(target)).cloned().collect();
    let written = ready.write(&there, pace);
    if written.is_ok() {
        targets.iter().for_each(|target| told.wrote(target));
    }
    Ok(written)
}

/// Writes `ready` to `out`, a pipe.
fn forward(ready: Ready, out: &mut dyn Write, pace: Pace<'_>) -> Result<Result<(), WriteError>, ExitError> {
    if ready.targets().len() > 1 {
        return Err(Exit::BAD_ARGS.error("the format writes several files: give -o FILE"));
    }
    let mut pipe = Forward::new(out);
    let written = ready.write_to(&mut pipe, pace);
    let flushed = |()| pipe.flush().map_err(|error| WriteError::Export(ExportError::Write(error)));
    Ok(written.and_then(flushed))
}

/// The formats of this program: those of others are run by the app alone, which asks before it starts one.
fn modules() -> Result<Modules, ExitError> {
    Modules::built_in().map_err(|error| Exit::FAILURE.error("the export formats do not start").with_source(error))
}

/// What `track` can be exported as.
fn offers(modules: &Modules, captures: &Captures, track: TrackId) -> Vec<Offer> {
    let offers = sw_export::offers(modules, captures, track);
    let offer = |offer: &sw_api::sw_exports_api::ExportOfferOwned| Offer {
        kind: match offer.kind {
            ExportKind::Series => Some(Kind::Series),
            ExportKind::Items => Some(Kind::Items),
            ExportKind::Frames => Some(Kind::Frames),
            ExportKind::Levels => Some(Kind::Levels),
            ExportKind::Spectrogram => Some(Kind::Spectrogram),
            // a spectrum is computed with settings of its own, which this command does not take
            _ => None,
        },
        format: offer.format.to_string(),
        off: offer.off.as_ref().map(|why| why.as_str().to_owned()),
    };
    offers.iter().map(offer).collect()
}

/// The error for a FILE given without a TRACK: it names the tracks.
pub(super) fn ask_for_track(file: &Path) -> ExitError {
    match names(file) {
        Ok(names) => Exit::BAD_ARGS.error(format!("give the TRACK to export: {}", tracks(names.iter().map(String::as_str)))),
        Err(error) => error,
    }
}

/// The names of the tracks in `file`.
pub(super) fn names(file: &Path) -> Result<Vec<String>, ExitError> {
    Ok(Stored::open(file)?.lanes().0.into_iter().map(|lane| lane.name).collect())
}

/// The formats, each with what it is called.
pub(super) fn formats() -> Result<Vec<(String, String)>, ExitError> {
    let formats = modules()?.formats();
    let format = |format: &sw_api::sw_exports_api::ExportFormatOwned| {
        let id = super::wanted::short(&format.id).to_owned();
        (id, format.says_label.to_string())
    };
    Ok(formats.iter().map(format).collect())
}
