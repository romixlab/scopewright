//! The sound files being read into the session (FILE-2): each read is a session job, shown among the bottom bar's
//! jobs with its progress. Cancel on the bar cancels the session's job; its end becomes a notice.

use crate::notice::Notice;
use std::path::PathBuf;
use sw_api::sw_session_api::{JOBS_MAX, JobId, JobInfoOwned, JobStateOwned, OpenedFile};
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
}

/// The reads followed, oldest first.
#[derive(Default)]
pub(super) struct Reads {
    list: Vec<Read>,
}

impl Reads {
    /// Follows the read `opened` of `file`, shown in `jobs`; `false` when [READS_MAX] are followed already.
    pub(super) fn push(&mut self, jobs: &ve_dash::Jobs, file: PathBuf, opened: OpenedFile) -> bool {
        if self.list.len() >= READS_MAX {
            return false;
        }
        let shown = jobs.start(format!("Reading {}", super::name(&file)));
        self.list.push(Read { file, opened, shown, stopping: false });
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

    /// Takes the state of `job` the session listed: a running job moves its bar; one that ended leaves, with a
    /// notice.
    pub(super) fn update(&mut self, job: JobId, listed: Result<JobInfoOwned, String>) -> Option<Notice> {
        let at = self.list.iter().position(|read| read.opened.job == job)?;
        match listed {
            Ok(info) if info.state == JobStateOwned::Running => {
                self.list.get(at)?.shown.set(f32::from(info.done.get()) / 1000.0);
                None
            }
            Ok(info) => Some(ended(&self.list.remove(at), info.state)),
            Err(error) => {
                let read = self.list.remove(at);
                let text = format!("{}: its read is not listed any more: {error}", super::name(&read.file));
                Some(Notice { tone: Tone::Warn, text })
            }
        }
    }
}

/// The notice of `read`, ended as `state`.
fn ended(read: &Read, state: JobStateOwned) -> Notice {
    let name = super::name(&read.file);
    let (tone, text) = match state {
        JobStateOwned::Done if read.opened.offer_own_tape => (
            Tone::Good,
            format!("Opened {name} on tape 1; it is large, `extract_tape` gives it a tape of its own"),
        ),
        JobStateOwned::Failed { error } => (Tone::Crit, format!("{name} was not opened: {}", error.as_str())),
        JobStateOwned::Cancelled => (Tone::Warn, format!("{name} was not opened: its read was cancelled")),
        JobStateOwned::Done | JobStateOwned::Running => (Tone::Good, format!("Opened {name}")),
        JobStateOwned::Unknown(_) => (Tone::Warn, format!("{name}: its read ended in a state this app does not know")),
    };
    Notice { tone, text }
}
