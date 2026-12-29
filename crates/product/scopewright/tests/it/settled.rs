//! A test's session whose background work the harness waits for each frame, so a count of frames decides a test the
//! same on a fast machine and a slow one.

use eventfull_audio_in::{FakeEndpoint, FakeInput, UMC202HD_ID};
use scopewright::session::Session;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;
use sw_commands::{Limits, ProjectError, SettledTasks};
use sw_session_host::{Clock, HeldTasks, SystemClock};

/// A [Session] on [SettledTasks]: [crate::ui::Settled] waits for its disk work, saves, spills, reads and analyses
/// before each frame ends.
#[derive(Clone)]
pub struct TestSession {
    session: Session,
    tasks: Arc<SettledTasks>,
}

impl TestSession {
    /// `session`, whose background work runs on `tasks`. It reads files in place, for no worker lies beside a test.
    fn settled(session: Session, tasks: Arc<SettledTasks>) -> Self {
        session.commands().use_importer(sw_data::import::Importer::in_place());
        Self { session, tasks }
    }

    /// [Session::new] on settled tasks.
    pub fn new(name: &str, record: [u8; 16]) -> Self {
        Self::on_clock(name, record, Arc::new(SystemClock::new()))
    }

    /// [Session::on_clock] on settled tasks.
    pub fn on_clock(name: &str, record: [u8; 16], clock: Arc<dyn Clock>) -> Self {
        let tasks = Arc::new(SettledTasks::new());
        let session = Session::running(name, record, (clock, tasks.clone()));
        Self::settled(session, tasks)
    }

    /// [Session::on_files] on settled tasks.
    pub fn on_files(name: &str, record: [u8; 16], root: PathBuf, limits: Limits) -> Result<Self, ProjectError> {
        Self::on_files_at(name, record, (root, limits), Arc::new(SystemClock::new()))
    }

    /// [Session::on_files_at] on settled tasks.
    pub fn on_files_at(name: &str, record: [u8; 16], place: (PathBuf, Limits), clock: Arc<dyn Clock>) -> Result<Self, ProjectError> {
        let tasks = Arc::new(SettledTasks::new());
        let session = Session::on_files_running(name, record, place, (clock, tasks.clone()))?;
        Ok(Self::settled(session, tasks))
    }

    /// [Session::on_files] whose work named `held` waits until the test runs it, such as a save; the rest is settled.
    pub fn on_files_holding(
        name: &str,
        record: [u8; 16],
        place: (PathBuf, Limits),
        held: &'static str,
    ) -> Result<(Self, Arc<HeldTasks>), ProjectError> {
        let tasks = Arc::new(SettledTasks::new());
        let holding = Arc::new(HeldTasks::new(held, tasks.clone()));
        let session = Session::on_files_running(name, record, place, (Arc::new(SystemClock::new()), holding.clone()))?;
        Ok((Self::settled(session, tasks), holding))
    }

    /// This session on a PC with no sound card, whichever PC the test runs on.
    pub fn without_sound_cards(self) -> Self {
        let none = FakeInput::new(FakeEndpoint::umc202hd());
        none.unplug(UMC202HD_ID).expect("the fake has the card");
        Self { session: self.session.with_sound_cards(Arc::new(none)), ..self }
    }

    /// The tasks the harness waits for.
    pub fn tasks(&self) -> &Arc<SettledTasks> {
        &self.tasks
    }
}

impl Deref for TestSession {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.session
    }
}
