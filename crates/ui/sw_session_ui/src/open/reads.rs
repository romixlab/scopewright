//! The sound files being read into the session (FILE-2): each read is a session job, shown among the bottom bar's
//! jobs with its progress. Cancel on the bar cancels the session's job; its end becomes a notice. The run of an
//! import read to its end is handed on: the timeline glides to it (FILE-5).

use crate::notice::Notice;
use std::path::PathBuf;
use sw_api::sw_api_types::RunId;
use sw_api::sw_session_api::{JOBS_MAX, JobId, JobInfoOwned, JobStateOwned, OpenedFile, READ_BUT};
use ve_theme::Tone;

/// Most reads followed at once: the session runs no more jobs.
pub(super) const READS_MAX: usize = JOBS_MAX;

/// A read of a sound file, as the bar shows it.
pub(super) struct Read {
    /// The file.
    file: PathBuf,
    /// What the session answered.
    opened: OpenedFile,
    /// The bar's job; dropped, it leaves the bar.
    shown: ve_dash::Job,
    /// The cancel was sent.
    stopping: bool,
    /// The timeline glides to its run once it is read: File, Import read it.
    glides: bool,
}

/// How a read ended.
pub(super) struct Ended {
    /// What the person is told.
    pub(super) notice: Notice,
    /// The file.
    pub(super) file: PathBuf,
    /// Its run, when it was read to its end.
    pub(super) run: Option<RunId>,
    /// The timeline glides to the run.
    pub(super) glides: bool,
}

/// The reads followed, oldest first.
#[derive(Default)]
pub(super) struct Reads {
    list: Vec<Read>,
}

impl Reads {
    /// Follows the read `opened` of `file`, shown in `jobs`, whose run the timeline glides to once read when
    /// `glides`; `false` when [READS_MAX] are followed already.
    pub(super) fn push(&mut self, jobs: &ve_dash::Jobs, (file, opened): (PathBuf, OpenedFile), glides: bool) -> bool {
        if self.list.len() >= READS_MAX {
            return false;
        }
        let shown = jobs.start(format!("Reading {}", super::name(&file)));
        self.list.push(Read { file, opened, shown, stopping: false, glides });
        true
    }

    /// The jobs to read.
    pub(super) fn jobs(&self) -> Vec<JobId> {
        self.list.iter().map(|read| read.opened.job).collect()
    }

    /// The jobs whose cancel the person asked for on the bar and that were not sent yet; they count as sent.
    pub(super) fn take_stops(&mut self) -> Vec<JobId> {
        let asked = self.list.iter_mut().filter(|read| !read.stopping && read.shown.cancelled());
        asked
            .map(|read| {
                read.stopping = true;
                read.opened.job
            })
            .collect()
    }

    /// Takes the state of `job` the session listed: a running job moves its bar; one that ended leaves.
    pub(super) fn update(&mut self, job: JobId, listed: Result<JobInfoOwned, String>) -> Option<Ended> {
        let at = self.list.iter().position(|read| read.opened.job == job)?;
        match listed {
            Ok(info) if info.state == JobStateOwned::Running => {
                self.list.get(at)?.shown.set(f32::from(info.done.get()) / 1000.0);
                None
            }
            Ok(info) => {
                let read = self.list.remove(at);
                let run = (info.state == JobStateOwned::Done).then_some(read.opened.run);
                Some(Ended {
                    notice: ended(&read, info),
                    run,
                    glides: read.glides,
                    file: read.file,
                })
            }
            Err(error) => {
                let read = self.list.remove(at);
                let text = format!("{}: its read is not listed any more: {error}", super::name(&read.file));
                Some(Ended {
                    notice: Notice::new(Tone::Warn, text),
                    run: None,
                    glides: false,
                    file: read.file,
                })
            }
        }
    }
}

/// The notice of `read`, ended as `info` says.
fn ended(read: &Read, info: JobInfoOwned) -> Notice {
    let name = super::name(&read.file);
    let missing = info.phase.as_str().strip_prefix(READ_BUT);
    if let (JobStateOwned::Done, Some(missing)) = (&info.state, missing) {
        return Notice::new(Tone::Warn, format!("Opened {name}, but {missing}"));
    }
    let (tone, text) = match info.state {
        JobStateOwned::Done if read.opened.offer_own_tape => (
            Tone::Good,
            format!("Opened {name} on tape 1; it is large, `extract_tape` gives it a tape of its own"),
        ),
        JobStateOwned::Failed { error } => (Tone::Crit, format!("{name} was not opened: {}", error.as_str())),
        JobStateOwned::Cancelled => (Tone::Warn, format!("{name} was not opened: its read was cancelled")),
        JobStateOwned::Done | JobStateOwned::Running => (Tone::Good, format!("Opened {name}")),
        JobStateOwned::Unknown(_) => (Tone::Warn, format!("{name}: its read ended in a state this app does not know")),
    };
    Notice::new(tone, text)
}
