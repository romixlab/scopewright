//! A test's session whose background work the harness waits for each frame, so a count of frames decides a test the
//! same on a fast machine and a slow one.

use std::ops::Deref;
use std::sync::Arc;
use sw_actors::Actors;
use sw_commands::{Commands, Limits, Served, SettledTasks};
use sw_session_host::{Clock, HeldTasks};

/// The version of the app that exported files name in every test: a picture shows their size, which a release must not change.
const APP_VERSION: &str = "99.0.0";

/// A session's [Commands] on [SettledTasks]: the harness waits for its disk work, saves, spills, reads and analyses
/// before each frame ends.
#[derive(Clone)]
pub(crate) struct TestSession {
    commands: Commands,
    tasks: Arc<SettledTasks>,
}

impl TestSession {
    /// [Commands::new] on settled tasks.
    pub(crate) fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>) -> Self {
        let tasks = Arc::new(SettledTasks::new());
        Self::settled(Commands::new(actors, clock, tasks.clone(), [7; 16]), tasks)
    }

    /// [Self::new] whose work named `held`, such as an analysis, waits until the test runs it.
    pub(crate) fn holding(actors: Arc<Actors>, clock: Arc<dyn Clock>, held: &'static str) -> (Self, Arc<HeldTasks>) {
        let tasks = Arc::new(SettledTasks::new());
        let holding = Arc::new(HeldTasks::new(held, tasks.clone()));
        let commands = Commands::new(actors, clock, holding.clone(), [7; 16]);
        (Self::settled(commands, tasks), holding)
    }

    /// [Commands::on_files] on settled tasks, its folders under `folders`.
    pub(crate) fn on_files(actors: Arc<Actors>, clock: Arc<dyn Clock>, folders: sw_paths::Folders) -> Self {
        let tasks = Arc::new(SettledTasks::new());
        let commands = Commands::on_files(actors, clock, tasks.clone(), folders, [7; 16], Limits::default()).expect("a session");
        Self::settled(commands, tasks)
    }

    /// `commands`, whose background work runs on `tasks`, such as a testkit's bench.
    pub(crate) fn settled(commands: Commands, tasks: Arc<SettledTasks>) -> Self {
        commands.set_app_version(APP_VERSION);
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        Self { commands, tasks }
    }

    /// `commands`, whose background work runs where the test turns it, such as on a runtime the test steps: the
    /// harness has none of it to wait for.
    pub(crate) fn driven(commands: Commands) -> Self {
        Self::settled(commands, Arc::new(SettledTasks::new()))
    }

    /// The tasks the harness waits for.
    pub(crate) fn tasks(&self) -> &Arc<SettledTasks> {
        &self.tasks
    }

    /// [Commands::served].
    pub(crate) fn served(self) -> Served {
        self.commands.served()
    }

    /// The session's commands, for the panel's context.
    pub(crate) fn into_commands(self) -> Commands {
        self.commands
    }
}

impl Deref for TestSession {
    type Target = Commands;

    fn deref(&self) -> &Commands {
        &self.commands
    }
}
