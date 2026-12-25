//! The session and its three devices.

use eventfull_audio_in::{FakeEndpoint, FakeInput, FakePace, UMC202HD_ID};
use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::Instant;
use sw_actors::{Actors, Settings};
use sw_api::Caller;
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned, SourceRefOwned, TapeRun};
use sw_api::sw_capture_api::{CaptureState, RecordOntoOwned, RecordSpecOwned, StoppedTapeOwned};
use sw_api::sw_session_api::SourceInfoOwned;
use sw_commands::{Commands, Limits, SettledTasks};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_fake_device::{FakeMeter, FakePortwright};
use sw_session_host::{Clock as _, SystemClock};
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Count, Millis};

/// The role of the sound card, a fake UMC202HD. Its input is the source `samples`.
pub const SOUND: &str = "audio0";
/// The role of the power meter, a fake Portwright: its plug's current is the source `plug.current`.
pub const POWER: &str = "power0";
/// The role of the bus, a fake Portwright: its first UART is the source `uart[0].rx`.
pub const BUS: &str = "bus0";

/// Longest [Bench::until] waits for work of the session's own threads.
pub const WAIT_MAX: Millis<u32> = Millis::new(60_000);

/// How often [Bench::until] looks again.
const LOOK_EVERY: Millis<u32> = Millis::new(2);

/// The source at `path` of the device of `role`.
///
/// # Panics
///
/// When a name is longer than the API takes.
pub fn source(role: &str, path: &str) -> SourceRefOwned {
    SourceRefOwned {
        role: self::role(role),
        path: MaxLen::new(path.to_owned()).expect("a short path"),
    }
}

fn role(role: &str) -> RoleOwned {
    RoleOwned(MaxLen::new(role.to_owned()).expect("a short role"))
}

/// The clock, the person and the background work of a new session.
fn started() -> (Arc<SystemClock>, Arc<Actors>, Arc<SettledTasks>) {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    (clock, Arc::new(actors), Arc::new(SettledTasks::new()))
}

/// The person's session with a sound card, a power meter and a bus.
pub struct Bench {
    /// The command API behind its gate, as the person at the window calls it.
    pub api: Caller,
    /// The session's process, for what no command tells.
    pub commands: Commands,
    /// The session's background work, which a harness waits for in each frame.
    pub tasks: Arc<SettledTasks>,
    /// The fake sound system: unplugs the card, plugs it in, lets another program use it.
    pub sound: Arc<FakeInput>,
    /// The device whose plug measures a current.
    pub power: Arc<FakePortwright>,
    /// The device whose UARTs and I2C buses a test feeds.
    pub bus: Arc<FakePortwright>,
    _root: tempfile::TempDir,
}

impl Default for Bench {
    fn default() -> Self {
        Self::new()
    }
}

impl Bench {
    /// The session with all three devices connected, nothing heard and nothing recorded.
    pub fn new() -> Self {
        Self::with_card(FakeEndpoint::umc202hd())
    }

    /// [Self::new] with `card` as the sound card: one another program uses, or one whose stream breaks at a block.
    ///
    /// # Panics
    ///
    /// When the session refuses to start or to connect the card: the test cannot go on.
    pub fn with_card(card: FakeEndpoint) -> Self {
        let (clock, actors, tasks) = started();
        let commands = Commands::new(actors, clock, tasks.clone(), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        Self::connected(card, commands, tasks, root)
    }

    /// [Self::with_card] whose project is on a disk with `free` left.
    ///
    /// # Panics
    ///
    /// When the session refuses to start or to connect the card: the test cannot go on.
    pub fn on_disk_with(card: FakeEndpoint, free: Count<Byte, u64>) -> Self {
        let (clock, actors, tasks) = started();
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = sw_paths::Folders::under(root.path().to_owned());
        let commands = Commands::on_files(actors, clock, tasks.clone(), folders, [1; 16], Limits::default());
        let commands = commands.expect("the scratch folder takes a project");
        commands.answer_disk_left(free);
        Self::connected(card, commands, tasks, root)
    }

    /// The bench of `commands` with its three devices connected.
    fn connected(card: FakeEndpoint, commands: Commands, tasks: Arc<SettledTasks>, root: tempfile::TempDir) -> Self {
        let sound = Arc::new(FakeInput::new(card.paced(FakePace::Stepped)));
        commands.use_hub(Arc::new(SoundPort::new(Arc::new(FakeHub::new()), sound.clone())));
        let (power, bus) = (Arc::new(FakePortwright::new()), Arc::new(FakePortwright::new()));
        commands.mount(POWER, power.clone()).expect("a role of its own");
        commands.mount(BUS, bus.clone()).expect("a role of its own");

        let api = commands.caller();
        let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
        block_on(api.hub().bind(&api.cx(), role(SOUND), key)).expect("the card is found");
        block_on(api.hub().connect(&api.cx(), role(SOUND))).expect("the card connects");
        Self { api, commands, tasks, sound, power, bus, _root: root }
    }

    /// Connects a meter under `role`: two rails it measures, and its supply and limits, which are settings and states.
    ///
    /// # Panics
    ///
    /// When the role is taken.
    pub fn connect_meter(&self, role: &str) {
        self.commands.mount(role, Arc::new(FakeMeter::new())).expect("a role of its own");
    }

    /// Lets the sound card deliver its next `blocks` blocks of 10 ms, to whoever has its stream open.
    pub fn release(&self, blocks: u64) {
        self.sound.release(UMC202HD_ID, blocks);
    }

    /// The session's sources, as `session.sources.list` tells them.
    ///
    /// # Panics
    ///
    /// When the session refuses.
    pub fn sources(&self) -> Vec<SourceInfoOwned> {
        let session = self.api.session();
        block_on(session.sources().list(&self.api.cx())).expect("the sources are listed").into_inner()
    }

    /// Records `sources` onto the gathering tape, as the panel's Record does.
    ///
    /// # Panics
    ///
    /// When the session refuses.
    pub fn record(&self, sources: Vec<SourceRefOwned>) -> TapeRun {
        let sources = Some(MaxLen::new(sources).expect("few sources"));
        let spec = RecordSpecOwned { sources, onto: RecordOntoOwned::Gathering };
        block_on(self.api.capture().record(&self.api.cx(), spec)).expect("records")
    }

    /// Stops every source.
    ///
    /// # Panics
    ///
    /// When the session refuses.
    pub fn stop(&self) -> StoppedTapeOwned {
        block_on(self.api.capture().stop(&self.api.cx(), None)).expect("stops")
    }

    /// Whether a tape records.
    ///
    /// # Panics
    ///
    /// When the session refuses.
    pub fn state(&self) -> CaptureState {
        block_on(self.api.capture().state(&self.api.cx())).expect("the state reads")
    }

    /// Waits until `done`: what the session's own threads do comes beside the test.
    ///
    /// # Panics
    ///
    /// When it does not come within [WAIT_MAX]; `what` names it.
    pub fn until(&self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < WAIT_MAX.into(), "{what}: not within {WAIT_MAX}");
            std::thread::sleep(LOOK_EVERY.into());
        }
    }
}
