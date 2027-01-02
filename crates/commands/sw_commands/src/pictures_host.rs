//! What the pictures and films need of the process (AI-33, PLAT-82), and what the app gives them and asks of them.

use crate::commands::Commands;
use crate::process::Process;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_actors::{Actors, Connection, ProjectKey};
use sw_agent::TileId;
use sw_api_types::SessionId;
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::TrackId;
use sw_areas::Areas;
use sw_devices::VoiceSource;
use sw_jobs::{Ended, Jobs};
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::{Folders, Trash};
use sw_pictures::{Photographer, PictureHost, PicturedSession, Studio, Videographer, VoiceAnswer, VoiceWanted, VoiceWantedId};
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks};
use wire_weaver::CallContext;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::CallError;
use wire_weaver::call::Error;
use ww_si::Permille;

impl PicturedSession for Session {
    fn id(&self) -> SessionId {
        self.id
    }

    fn tapes(&self) -> MutexGuard<'_, Tapes> {
        Self::tapes(self)
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.work.jobs()
    }

    fn stores(&self) -> u64 {
        self.stores.load(Ordering::Acquire)
    }

    fn is_closing(&self) -> bool {
        Self::is_closing(self)
    }

    fn note(&self, what: ChangeKind) {
        Self::note(self, what);
    }

    fn wake(&self) {
        self.feed.wake();
    }
}

impl PictureHost for Process {
    type Session = Session;

    fn studio(&self) -> &Studio {
        &self.studio
    }

    fn areas(&self) -> &Mutex<Areas> {
        &self.areas
    }

    fn actors(&self) -> &Arc<Actors> {
        &self.actors
    }

    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn sessions(&self) -> Vec<Arc<Session>> {
        Self::sessions(self)
    }

    fn session_of(&self, cx: &CallContext) -> Result<Arc<Session>, Error> {
        Self::session(self, cx)
    }

    fn fixed_of(&self, cx: &CallContext) -> Result<(ProjectKey, Arc<Session>), Error> {
        Self::fixed(self, cx)
    }

    fn is_open(&self, key: ProjectKey) -> bool {
        self.project(key).is_some()
    }

    fn tile_of(&self, connection: Connection) -> Option<TileId> {
        Self::tile_of(self, connection)
    }

    fn sees_frames(&self, connection: Connection, project: ProjectKey) -> bool {
        locked(&self.works).frames_of(connection).contains(&project)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Option<Folders> {
        locked(&self.folders).clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file_to_write(
        &self,
        folders: &Folders,
        cx: &CallContext,
        (path, extension, arg): (&str, &str, u8),
    ) -> Result<PathBuf, CallError<SessionError>> {
        let named = crate::project::Named { path, extension, arg };
        crate::project::file_named(folders, &self.actors, (cx, sw_actors::Access::Write), named)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn to_trash(trash: &Trash, file: &Path) -> Result<(), Box<dyn core::error::Error>> {
        crate::joining::to_trash(trash, file)
    }
}

impl Commands {
    /// Lets the `picture` commands show the app through `photographer` (AI-33).
    pub fn use_photographer(&self, photographer: Arc<dyn Photographer>) {
        self.process.studio.use_photographer(photographer);
    }

    /// Lets the `picture.video` commands film the app through `videographer` (PLAT-82).
    pub fn use_videographer(&self, videographer: Arc<dyn Videographer>) {
        self.process.studio.use_videographer(videographer);
    }

    /// Reads the frames of the clips through `reader`; without a call, out of their files.
    pub fn use_clip_reader(&self, reader: Arc<dyn sw_video::ClipReader>) {
        self.process.studio.use_clip_reader(reader);
    }

    /// The clips of the app, for the window that shows how they stand.
    pub fn clips(&self) -> sw_video::Clips {
        self.process.studio.clips()
    }

    /// Tells that the drawn film of `job` in `session` is `done` so far, in `phase` (PLAT-83).
    pub fn render_progress(&self, session: SessionId, job: JobId, done: Permille<u16>, phase: &str) {
        self.of_job(session, |session| session.work.jobs().progress(job, done, phase));
    }

    /// Tells that the drawn film of `job` in `session` is made, failed or was cancelled.
    pub fn render_ended(&self, session: SessionId, job: JobId, ended: Ended<'_>) {
        self.of_job(session, |session| session.work.jobs().end(job, ended));
    }

    /// Changes a job of `session` and tells of it; nothing happens once that is closed.
    fn of_job(&self, session: SessionId, change: impl FnOnce(&Session)) {
        let session = self.process.with_sessions(|sessions| sessions.get(session).cloned());
        if let Some(session) = session {
            change(&session);
            session.note(ChangeKind::Jobs);
        }
    }

    /// Lets films take a voice from the sound cards of `voices` (PLAT-82).
    pub fn use_voices(&self, voices: Arc<dyn VoiceSource>) {
        self.process.studio.use_voices(voices);
    }

    /// The sound cards a voice can come from, once the app gave them.
    pub fn voices(&self) -> Option<Arc<dyn VoiceSource>> {
        self.process.studio.voices()
    }

    /// The films that wait for the person to pick a microphone, oldest first. Each call was allowed before.
    pub fn voices_wanted(&self) -> Vec<VoiceWanted> {
        self.process.studio.voices_wanted()
    }

    /// Answers the film `wanted`, for the person; nothing happens where it no longer waits.
    pub fn answer_voice(&self, wanted: VoiceWantedId, answer: VoiceAnswer) {
        sw_pictures::answer_voice(&*self.process, wanted, answer);
    }

    /// The lanes of the caller's project as sound, for the one thread that writes a film.
    ///
    /// The project is the one the caller shows now. A lane it does not hold is looked for in the other open projects.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn lane_sounds(&self) -> Box<dyn sw_video::LaneSounds> {
        sw_pictures::lane_sounds(&self.process, self.shown().id)
    }

    /// The lane whose take the sound card `key` records onto now, in the caller's project before the other open ones;
    /// `None` while the card records nowhere. Of a take with a lane for each input, the first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_of_card(&self, key: &str) -> Option<TrackId> {
        sw_pictures::take_of_card(&*self.process, self.shown().id, key)
    }
}
