//! The films being made: each ends with the connection and the project of its call.

use crate::host::{PictureHost, PicturedSession};
use std::sync::Mutex;
use sw_actors::{Connection, ProjectKey};
use sw_picture_api::video::{ClipEnd, ClipId, ClipInfoOwned, ClipStateOwned};
use sw_session_api::JobId;
use sw_session_host::lock::locked;
use sw_video::Looks;

/// The films being made, with what each ends.
#[derive(Default)]
pub(crate) struct Films(Mutex<Vec<Making>>);

/// A film being made.
#[derive(Debug, Clone, Copy)]
pub(super) struct Making {
    pub(super) clip: ClipId,
    pub(super) connection: Connection,
    pub(super) project: ProjectKey,
    /// The job that draws it; `None` for a film of the screen.
    pub(super) job: Option<JobId>,
}

impl Films {
    /// Notes `film`, and forgets those that `clips` tells are made.
    pub(super) fn add(&self, clips: &sw_video::Clips, film: Making) {
        let all = clips.seen(Looks::Person);
        let being_made: Vec<ClipId> = all.iter().filter(|info| is_being_made(info)).map(|info| info.clip).collect();
        let mut films = locked(&self.0);
        films.retain(|film| being_made.contains(&film.clip));
        films.push(film);
    }

    /// Takes out those that `ends` names.
    fn take(&self, ends: impl Fn(&Making) -> bool) -> Vec<Making> {
        locked(&self.0).extract_if(.., |film| ends(film)).collect()
    }
}

/// Whether the clip `info` tells of is still being made.
pub(super) fn is_being_made(info: &ClipInfoOwned) -> bool {
    !matches!(info.state, ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. })
}

/// Ends the films of the screen whose caller left, for [ClipEnd::CallerGone]; called when the connections change.
pub fn follow_connections<H: PictureHost>(process: &H) {
    // the films first: one that begins meanwhile on a new connection is none of these
    let filmed: Vec<ClipId> = locked(&process.studio().films.0)
        .iter()
        .filter(|film| film.job.is_none())
        .map(|film| film.clip)
        .collect();
    let connected = process.actors().connections();
    let left = process
        .studio()
        .films
        .take(|film| filmed.contains(&film.clip) && !connected.contains(&film.connection));
    stop_all(process, &left, ClipEnd::CallerGone);
}

/// Ends the films of the project `key` of `session`, which closes: those of the screen for [ClipEnd::ProjectClosed]; the
/// jobs of the drawn ones are cancelled.
pub fn end_project<H: PictureHost>(process: &H, session: &H::Session, key: ProjectKey) {
    let ended = process.studio().films.take(|film| film.project == key);
    for job in ended.iter().filter_map(|film| film.job) {
        session.jobs().cancel(job);
    }
    let filmed: Vec<Making> = ended.into_iter().filter(|film| film.job.is_none()).collect();
    stop_all(process, &filmed, ClipEnd::ProjectClosed);
}

/// Has the app end `films` for the reason `end`.
fn stop_all<H: PictureHost>(process: &H, films: &[Making], end: ClipEnd) {
    let videographer = process.studio().videographer();
    let Some(videographer) = videographer else { return };
    for film in films {
        videographer.stop(film.clip, end);
    }
}
