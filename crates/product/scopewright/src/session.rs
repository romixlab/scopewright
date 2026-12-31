//! The window's session: the command API behind its gate, the actors with the person at the window, the tapes.
//!
//! Transient state: made at start, never saved. Every panel shares the one [Session]: a panel calls the commands
//! through [Session::served] as the person, on `ConnectionId::LOCAL`, and reads track data from
//! [Session::commands].
//!
//! A widget of another crate cannot name [Session]: the widgets' shared context holds its [Commands] instead
//! (`sw_panels`), which the widget takes in `Widget::init`. Every [Served] made from them passes the same gate.

use std::num::NonZeroUsize;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_commands::{Commands, Limits, Served};
use sw_session_host::{Clock, SystemClock, Tasks, Threads};

/// The API snapshots of the crates the app's build uses and of every crate of ww_stdlib, embedded when it compiles: a
/// rate's filter on a field of a quantity type reads the field by them, with nothing on disk and no network (TL-17),
/// and the inspector shows a type the project's file only names (PLAT-77).
static SNAPSHOTS: ww_snapshots::Set = ww_api::snapshot_set!(siblings_of = "ww_gpio");

/// Finds the snapshots the bundle of a track's items leaves out, in [SNAPSHOTS].
static RESOLVER: LazyLock<ww_snapshots::Resolver> = LazyLock::new(|| ww_snapshots::Resolver::new().with_set(&SNAPSHOTS));

/// Gives every client of the process the embedded snapshots: a device's model leaves out the traits of shared crates,
/// and a PC without Cargo's sources or a network finds them nowhere else.
pub fn embed_snapshots() {
    ww_snapshots::embed(&SNAPSHOTS);
}

/// The person's name when the system gives none that can be an actor's.
pub const PERSON_FALLBACK: &str = "person";

/// The settings of the runtime the panels' calls run on, from the app's `calls` settings (PLAT-53).
pub fn promise_settings(calls: &sw_settings::CallsSettings) -> im_promise::Settings {
    im_promise::Settings {
        calls_max: calls.calls_max,
        follows_max: calls.follows_max,
        follow_queue_max: calls.follow_queue_max,
        slow_after: Duration::from(calls.slow_after),
        poll_slow: Duration::from(calls.poll_slow),
        backoff: im_promise::Backoff {
            tries_max: calls.tries_max,
            first: Duration::from(calls.retry_wait),
            delay_max: Duration::from(calls.retry_wait_max),
            ..im_promise::Backoff::default()
        },
    }
}

/// The command API of the window's session, shared by every panel.
#[derive(Clone)]
pub struct Session {
    commands: Commands,
    served: Arc<Served>,
    /// The rate a sound card nobody has set records at (REC-14).
    default_rate: sw_devices::DefaultRate,
    /// The sound cards listed beside the hub's devices.
    cards: crate::cards::Cards,
    /// The runtime the session's work runs on, `None` for a session on threads of its own (PLAT-53).
    #[cfg(not(target_arch = "wasm32"))]
    runtime: Option<Arc<crate::runtime::SessionRuntime>>,
}

impl Session {
    /// A session on the host's clock with the person `name` at the window, its tapes under the record `record`.
    ///
    /// A name that cannot be an actor's (empty, too long) makes the person [PERSON_FALLBACK].
    pub fn new(name: &str, record: [u8; 16]) -> Self {
        Self::on_clock(name, record, Arc::new(SystemClock::new()))
    }

    /// [Self::new] on `clock`, such as one a test moves.
    pub fn on_clock(name: &str, record: [u8; 16], clock: Arc<dyn Clock>) -> Self {
        Self::running(name, record, (clock, Arc::new(Threads)))
    }

    /// [Self::on_clock] with its background work run by `tasks`, such as a test's that waits for the disk work.
    pub fn running(name: &str, record: [u8; 16], (clock, tasks): (Arc<dyn Clock>, Arc<dyn Tasks>)) -> Self {
        let actors = person(name, clock.as_ref());
        Self::over(Commands::new(Arc::new(actors), clock, tasks, record))
    }

    /// [Self::new] within `limits`: how much a session holds in RAM (PLAT-8).
    ///
    /// # Errors
    ///
    /// When the store in RAM cannot be made within `limits`.
    pub fn within(name: &str, record: [u8; 16], limits: Limits) -> Result<Self, sw_commands::ProjectError> {
        Self::within_running(name, record, limits, Arc::new(Threads))
    }

    /// [Self::within], its background work run by `tasks`.
    fn within_running(name: &str, record: [u8; 16], limits: Limits, tasks: Arc<dyn Tasks>) -> Result<Self, sw_commands::ProjectError> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let actors = person(name, clock.as_ref());
        Ok(Self::over(Commands::within(Arc::new(actors), clock, tasks, record, limits)?))
    }

    /// [Self::new] on files under `root`, the app's data folder, within `limits`: its project and the saved layouts
    /// lie there (PLAT-8, PLAT-9).
    ///
    /// # Errors
    ///
    /// When the folder or the file of the untitled project cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files(name: &str, record: [u8; 16], root: std::path::PathBuf, limits: Limits) -> Result<Self, sw_commands::ProjectError> {
        Self::on_files_at(name, record, (root, limits), Arc::new(SystemClock::new()))
    }

    /// [Self::on_files] on `clock`, such as one a test holds: `place` is the data folder and the limits.
    ///
    /// # Errors
    ///
    /// When the folder or the file of the untitled project cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files_at(
        name: &str,
        record: [u8; 16],
        place: (std::path::PathBuf, Limits),
        clock: Arc<dyn Clock>,
    ) -> Result<Self, sw_commands::ProjectError> {
        let (root, limits) = place;
        Self::on_host(name, record, (sw_paths::Folders::under(root), limits), (clock, Arc::new(Threads)))
    }

    /// [Self::on_files] on `folders`, whose projects may lie apart from the data folder.
    ///
    /// # Errors
    ///
    /// When the folder or the file of the untitled project cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_folders(name: &str, record: [u8; 16], folders: sw_paths::Folders, limits: Limits) -> Result<Self, sw_commands::ProjectError> {
        Self::on_host(name, record, (folders, limits), (Arc::new(SystemClock::new()), Arc::new(Threads)))
    }

    /// The session of the person logged in to the system, on a runtime of `threads` workers (PLAT-53), under a
    /// record new to this start, within `limits`: on files under `root` when given, else in memory; with the runtime
    /// its panels' calls run on, as `calls` sets. A project that cannot be made there leaves the session in memory,
    /// with the error; so do limits that make no store, under the default ones. A runtime that does not start with
    /// `threads` workers runs one, with the error.
    ///
    /// # Errors
    ///
    /// When the system starts not even one worker: no call of the window could run.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(unused_variables, reason = "the browser runs the work on its own loop")
    )]
    pub fn for_this_user(
        root: Option<std::path::PathBuf>,
        limits: Limits,
        threads: NonZeroUsize,
        calls: im_promise::Settings,
    ) -> std::io::Result<(Self, im_promise::Runtime, Option<String>)> {
        #[cfg(target_arch = "wasm32")]
        {
            let (session, problem) = Self::for_this_user_running(root, limits, Arc::new(Threads));
            Ok((session, im_promise::Runtime::web(im_promise::Wake::None, calls), problem))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::runtime::SessionRuntime;
            let (runtime, failed) = match SessionRuntime::start(threads) {
                Ok(runtime) => (runtime, None),
                Err(error) => {
                    let text = format!("The session runtime did not start {threads} workers, so it runs one: {error}");
                    (SessionRuntime::start(NonZeroUsize::MIN)?, Some(text))
                }
            };
            let runtime = Arc::new(runtime);
            let (mut session, problem) = Self::for_this_user_running(root, limits, runtime.tasks());
            if let Some(home) = std::env::home_dir() {
                session.commands.agents().offer_hosts_of(home.join(".ssh/config"));
            }
            let calls = im_promise::Runtime::tokio(runtime.handle().clone(), im_promise::Wake::None, calls);
            session.runtime = Some(runtime);
            let problems: Vec<String> = failed.into_iter().chain(problem).collect();
            Ok((session, calls, (!problems.is_empty()).then(|| problems.join(". "))))
        }
    }

    /// The runtime the session's work runs on, `None` for a session on threads of its own.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn runtime(&self) -> Option<&Arc<crate::runtime::SessionRuntime>> {
        self.runtime.as_ref()
    }

    /// [Self::on_files_at] with its background work run by `tasks`, such as a test's that holds a file's read.
    ///
    /// # Errors
    ///
    /// When the folder or the file of the untitled project cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files_running(
        name: &str,
        record: [u8; 16],
        place: (std::path::PathBuf, Limits),
        host: (Arc<dyn Clock>, Arc<dyn Tasks>),
    ) -> Result<Self, sw_commands::ProjectError> {
        let (root, limits) = place;
        Self::on_host(name, record, (sw_paths::Folders::under(root), limits), host)
    }

    /// [Self::on_files] on `clock`, its background work run by `tasks`.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_host(
        name: &str,
        record: [u8; 16],
        (folders, limits): (sw_paths::Folders, Limits),
        (clock, tasks): (Arc<dyn Clock>, Arc<dyn Tasks>),
    ) -> Result<Self, sw_commands::ProjectError> {
        let actors = person(name, clock.as_ref());
        Ok(Self::over(Commands::on_files(Arc::new(actors), clock, tasks, folders, record, limits)?))
    }

    /// The session of the person logged in to the system, under a record new to this start, within `limits`: on
    /// files under `root` when given, else in memory. A project that cannot be made there leaves the session in
    /// memory, with the error; so do limits that make no store, under the default ones.
    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    fn for_this_user_running(root: Option<std::path::PathBuf>, limits: Limits, tasks: Arc<dyn Tasks>) -> (Self, Option<String>) {
        let name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
        let record = fresh_record();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(root) = root {
            let (folders, moved) = project_folders(root);
            return match Self::on_host(&name, record, (folders.clone(), limits), (Arc::new(SystemClock::new()), Arc::clone(&tasks))) {
                Ok(session) => (session, moved),
                Err(error) => {
                    let (session, also) = Self::in_memory(&name, record, limits, tasks);
                    session.commands.use_folders(folders);
                    let text = format!("Projects cannot be saved: {error}: {}", source_of(&error));
                    (session, Some(also.map_or(text.clone(), |also| format!("{text}. {also}"))))
                }
            };
        }
        Self::in_memory(&name, record, limits, tasks)
    }

    /// [Self::within] `limits`, else in memory within the default ones with the error.
    fn in_memory(name: &str, record: [u8; 16], limits: Limits, tasks: Arc<dyn Tasks>) -> (Self, Option<String>) {
        match Self::within_running(name, record, limits, tasks) {
            Ok(session) => (session, None),
            Err(error) => (
                Self::new(name, record),
                Some(format!("The session settings make no session, so it runs on the defaults: {error}")),
            ),
        }
    }

    /// The session over `commands`.
    fn over(commands: Commands) -> Self {
        commands.set_snapshots(&RESOLVER);
        commands.set_known_types(&SNAPSHOTS);
        let served = Arc::new(commands.clone().served());
        Self {
            commands,
            served,
            default_rate: sw_devices::DefaultRate::default(),
            cards: crate::cards::Cards::default(),
            #[cfg(not(target_arch = "wasm32"))]
            runtime: None,
        }
    }

    /// Finds devices through the WireWeaver hub of this user, which need not run yet. A session finds none without.
    /// On Windows the search of the LAN waits for the first `hub.discover`: it is the app's only socket on the network,
    /// and the firewall asks the person about it then, not at start. The sound cards' capture endpoints are listed
    /// beside the hub's devices (DEV-19), as `with_sound` sets up, its serial ports (UART-4), and the demo's pretend dongle while the
    /// person has the demo open (PLAT-10). A Portwright found gets its firmware updates from here on (DEV-4).
    ///
    /// # Errors
    ///
    /// When the threads the port to the hub runs on could not start.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn find_devices(&self) -> std::io::Result<()> {
        // listed alone: a click on Preview or Record opens one
        self.commands.use_cameras();
        use sw_devices::{HubAt, LanStart, WwHub};
        use sw_serial::{SerialPorts, ThisPc};
        let lan = if cfg!(windows) { LanStart::OnDiscover } else { LanStart::AtStart };
        let hub = SerialPorts::new(Arc::new(WwHub::new(HubAt::User(lan))?), ThisPc::default()).follow_plugging()?;
        let hub = self.with_sound(Arc::new(hub));
        self.commands
            .use_hub(Arc::new(sw_devices::DemoPort::new(hub, Arc::new(sw_demo_dongle::DemoPortwright))));
        let updater = sw_portwright_update::PortwrightUpdater::new(env!("CARGO_PKG_VERSION"));
        self.commands.use_firmware_updater(Arc::new(updater));
        Ok(())
    }

    /// Finds no device: a browser page reaches no hub, USB device or sound card. The Devices page lists every source
    /// off, the sound cards with the reason (DEV-19). [Self::reach_device] lists the device the page is about.
    ///
    /// # Errors
    ///
    /// Never: the web's port starts no thread.
    #[cfg(target_arch = "wasm32")]
    pub fn find_devices(&self) -> std::io::Result<()> {
        // listed alone: a click on Preview or Record opens one
        self.commands.use_cameras();
        self.commands.use_hub(self.with_sound(Arc::new(sw_devices::NoDevices)));
        Ok(())
    }

    /// Lists the one device at the WebSocket address `url` in place of any other, its connections on `spawn`: the
    /// device a browser page is about (PLAT-6). It is connected by a command, as every device is.
    ///
    /// Returns the key it is listed under.
    pub fn reach_device(&self, url: &str, spawn: sw_devices::Spawn) -> String {
        let device = sw_devices::PageDevice::new(url, &RESOLVER, spawn);
        let key = device.key().to_owned();
        self.commands.use_hub(self.with_sound(Arc::new(device)));
        key
    }

    /// Has the next recordings of a sound card nobody has set take the rate of `settings`.
    pub fn use_record_settings(&self, settings: sw_settings::RecordSettings) {
        self.default_rate.set(settings.default_rate);
    }

    /// This session with the sound cards of `input` in place of this PC's, such as a test's; before it finds devices.
    #[must_use]
    pub fn with_sound_cards<I>(self, input: Arc<I>) -> Self
    where
        I: eventfull_audio_in::AudioInput<Stream: Send> + Send + Sync + 'static,
        I::Stream: Send + 'static,
    {
        Self { cards: crate::cards::Cards::of(input), ..self }
    }

    /// `hub` with the sound cards beside its devices, as this session remembers them.
    fn with_sound(&self, hub: Arc<dyn sw_devices::HubPort>) -> Arc<dyn sw_devices::HubPort> {
        self.cards.beside(hub, &self.commands, &self.default_rate)
    }

    /// Takes agents over MCP on a socket in `dir` that only this user opens, with the limits of `settings`, until the
    /// host is dropped. Each is an actor of this session behind its gate.
    ///
    /// # Errors
    ///
    /// When the socket cannot be made, or its folder is not this user's.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_agents(&self, settings: sw_settings::McpSettings, dir: &std::path::Path) -> Result<sw_serve::McpHost, sw_serve::HostError> {
        let outside = sw_serve::Outside { net: sw_serve::Net::Tailnet, port: settings.remote_port };
        sw_serve::McpHost::start(sw_mcp::McpFace::new(&self.commands, settings), dir, outside)
    }

    /// The command API as panels call it: every call passes the gate.
    pub fn served(&self) -> &Arc<Served> {
        &self.served
    }

    /// The implementation behind the gate: the actors, the devices, the tapes to read.
    pub fn commands(&self) -> &Commands {
        &self.commands
    }
}

/// The actors with the person `name` at the window, or [PERSON_FALLBACK] for a name that cannot be an actor's.
fn person(name: &str, clock: &dyn Clock) -> Actors {
    Actors::new(name, Settings::default(), clock.now())
        .or_else(|_| Actors::new(PERSON_FALLBACK, Settings::default(), clock.now()))
        .expect("the fallback name is a valid actor name")
}

/// The cause under `error`, for a person to read; empty when it has none.
#[cfg(not(target_arch = "wasm32"))]
fn source_of(error: &dyn std::error::Error) -> String {
    error.source().map(ToString::to_string).unwrap_or_default()
}

/// A record id no other start shares: random bytes of the browser, which an `http://` page has too.
#[cfg(target_arch = "wasm32")]
fn fresh_record() -> [u8; 16] {
    let mut record = [0; 16];
    getrandom::fill(&mut record).expect("a browser with WebAssembly has random bytes");
    record
}

/// A record id no other start shares: the wall clock's nanoseconds, the process id in the last bytes.
#[cfg(not(target_arch = "wasm32"))]
fn fresh_record() -> [u8; 16] {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let mut record = nanos.to_le_bytes();
    for (byte, pid) in record[12..].iter_mut().zip(std::process::id().to_le_bytes()) {
        *byte ^= pid;
    }
    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_core::TypeRefOwned;
    use sw_actors::actor_id;
    use ww_api::ww_version::{FullVersionOwned, WireVersion};

    #[test]
    fn the_person_at_the_window_is_the_sessions_first_actor() {
        let session = Session::new("roman", [1; 16]);
        let actors = session.commands().actors().list();
        assert_eq!(actors.len(), 1);
        assert_eq!(actors[0].id, actor_id("roman"));
    }

    /// The inspector shows a type the file only names by these (PLAT-77): the units, a crate of ww_stdlib the app does
    /// not build with, the app's own items.
    #[test]
    fn the_app_knows_the_units_ww_stdlib_and_its_own_items() {
        let session = Session::new("roman", [1; 16]);
        let decoders = session.commands().item_decoders();
        let known = decoders.known_types();
        assert_eq!(known.host(), "Scopewright");
        let order = |v: &FullVersionOwned| (v.version.major.0, v.version.minor.0, v.version.patch.0);
        let newest = |krate: &str| SNAPSHOTS.versions().filter(|v| v.crate_id == krate).max_by_key(order).expect("embedded");
        // as a file of an earlier version names it; the source may be a wire version past the newest snapshot
        let earlier = Some(WireVersion::new(1, 0));
        for (krate, path, wire) in [
            ("exact_units", "units::Decibel", None),
            ("ww_onewire", "RomId", None),
            ("sw_items", sw_items::act::ACT_PATH, earlier),
            ("sw_net_items", sw_net_items::FRAME_PATH, earlier),
            ("sw_can_items", sw_can_items::CAN_MESSAGE_PATH, earlier),
        ] {
            let ty = TypeRefOwned {
                bundle: Vec::new(),
                krate: newest(krate),
                path: path.to_owned(),
                wire,
            };
            assert!(known.find(&ty).is_ok(), "{krate}::{path}: {:?}", known.find(&ty).err());
        }
    }

    /// Firmware 0.38.1 of a Portwright sends the names of its API's parts alone, so each of them would be a part the app
    /// cannot read (PLAT-77).
    #[test]
    fn the_app_knows_the_api_of_a_portwright_that_leaves_its_definitions_out() {
        let has = |major, minor, patch| {
            let is_it = |v: &FullVersionOwned| (v.version.major.0, v.version.minor.0, v.version.patch.0) == (major, minor, patch);
            SNAPSHOTS.versions().any(|v| v.crate_id == "portwright_api" && is_it(&v))
        };
        assert!(has(0, 12, 3), "0.12.3 is embedded");
    }

    #[test]
    fn a_name_that_cannot_be_an_actors_falls_back() {
        let session = Session::new("", [1; 16]);
        assert_eq!(session.commands().actors().list()[0].id, actor_id(PERSON_FALLBACK));
    }
}

/// The folders of the app under the data folder `root`, its projects in `~/Scopewright` when the person's home is
/// known; what lay in the data folder moves there once (PLAT-46). The second is the notice of that move. What the
/// app removes for the person goes to the system's trash.
#[cfg(not(target_arch = "wasm32"))]
fn project_folders(root: std::path::PathBuf) -> (sw_paths::Folders, Option<String>) {
    let old = sw_paths::Folders::under(root.clone()).with_trash(sw_paths::Trash::System);
    let Some(home) = sw_paths::this_user_folder() else {
        return (old, None);
    };
    let folders = sw_paths::Folders::split(root, home).with_trash(sw_paths::Trash::System);
    let notice = sw_paths::migrate_projects(&old, &folders).notice(folders.home());
    (folders, notice)
}
