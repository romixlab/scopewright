//! A PC made up, whose helper writes a capture made up, and an app on it.

use eventfull_module_host::{Grants, PersonsAct, Relay};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sw_actors::Actors;
use sw_api::Scopewright as _;
use sw_api::sw_traffic_api::{Traffic as _, TrafficErrorOwned, TrafficSourcesOwned, TrafficSpecOwned, TrafficStartedOwned};
use sw_commands::{Commands, Limits};
use sw_os_traffic::{CardName, Found, Link, Request, Source, State, Way};
use sw_panel_testkit::Bench;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::ExportsSettings;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Secs;

/// The opener that the module asks for.
const OPENS: &str = sw_os_traffic::OPENER;
/// The packets the kernel lost before the last one of [capture].
pub(crate) const LOST: u64 = 5;
/// The packets of [capture].
pub(crate) const PACKETS: usize = 4;
/// As good as never: a test that waits this long has failed.
const NEVER: Duration = Duration::from_secs(60);
/// Time between two looks at a state.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// Writes the capture, then ends with its input, as the helper does.
const CAPTURES: &str = r#"cat "$0"; cat > /dev/null"#;
/// Ends as `pkexec` does where nobody gives the password.
const DISMISSED: &str = "exit 126";

/// A PC with a network card, one that is off and one that nothing reads.
pub(crate) struct MadePc {
    way: Way,
    script: &'static str,
    file: PathBuf,
    /// The arguments of each start.
    asked: Mutex<Vec<Vec<String>>>,
}

impl MadePc {
    /// What the helper was asked for at each start.
    pub(crate) fn asked(&self) -> Vec<Vec<String>> {
        self.asked.lock().expect("no test panics with it").clone()
    }
}

impl sw_traffic::Pc for MadePc {
    fn sources(&self) -> Vec<Found> {
        let card = |name: &str, link, state| Found {
            source: Source::Card(CardName::new(name).expect("a name")),
            name: name.to_owned(),
            about: "Network card".to_owned(),
            link,
            state,
        };
        vec![
            card("eth0", Some(Link::ETHERNET), State::Up),
            card("eth1", Some(Link::ETHERNET), State::Down),
            card("odd0", None, State::Up),
        ]
    }

    fn way(&self) -> Way {
        self.way
    }

    fn command(&self, request: &Request) -> Option<(PathBuf, Vec<String>)> {
        self.asked.lock().expect("no test panics with it").push(request.to_args());
        self.way.command(request)?;
        let args = ["-c", self.script, self.file.to_str().expect("text")];
        Some(("/bin/sh".into(), args.map(str::to_owned).to_vec()))
    }
}

/// An app on a [MadePc].
pub(crate) struct App {
    pub(crate) bench: Bench,
    pub(crate) pc: Arc<MadePc>,
    /// The capture that the helper writes.
    pub(crate) file: PathBuf,
    _root: tempfile::TempDir,
}

/// How the module program stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Module {
    /// The person allowed it, and the traffic too.
    Allowed,
    /// The person allowed it without the traffic.
    WithoutTraffic,
}

impl App {
    /// An app whose helper gets its rights by asking.
    pub(crate) fn new() -> Self {
        Self::of(Way::Asks, CAPTURES, Module::Allowed)
    }

    /// An app whose person does not enter the password.
    pub(crate) fn dismissed() -> Self {
        Self::of(Way::Asks, DISMISSED, Module::Allowed)
    }

    pub(crate) fn of(way: Way, script: &'static str, module: Module) -> Self {
        // not hidden, as the search for programs passes hidden folders by
        let root = tempfile::Builder::new().prefix("sw-traffic-").tempdir().expect("a scratch folder");
        let bench = Bench { commands: on_files(root.path()), ..Bench::start() };
        // a slow PC is no fault of the program
        let answer_max = Secs::new(3600);
        bench.commands.use_export_settings(&ExportsSettings { answer_max, ..ExportsSettings::default() });
        let folder = root.path().join("modules").join("traffic");
        std::fs::create_dir_all(&folder).expect("a folder of the scratch folder");
        let program = folder.join("traffic");
        std::fs::copy(env!("CARGO_BIN_EXE_sw_test_traffic"), &program).expect("the program installed");
        let shaped = std::process::Command::new(&program).arg("--shape").status().expect("it runs");
        assert!(shaped.success(), "the program writes its shape file");
        let relay = env!("CARGO_BIN_EXE_sw_traffic_relay");
        bench.commands.use_export_programs(Relay { program: relay.into(), command: "relay".into() });
        let programs = Arc::clone(bench.commands.module_programs());
        until("the program is found", || !programs.programs().programs.is_empty());
        let row = programs.programs().programs[0].clone();
        let mut grants = Grants { unprotected: true, ..Grants::default() };
        if module == Module::Allowed {
            grants.openers.insert(OPENS.to_owned());
        }
        programs.allow(PersonsAct::by_the_person(), row, grants);
        let file = root.path().join("made.pcapng");
        std::fs::write(&file, capture()).expect("written");
        let pc = Arc::new(MadePc { way, script, file: file.clone(), asked: Mutex::default() });
        bench.commands.use_traffic_of(Arc::clone(&pc) as Arc<dyn sw_traffic::Pc>);
        if module == Module::Allowed {
            let app = Self { bench, pc, file, _root: root };
            until("the program is in use", || !app.sources().programs.is_empty());
            return app;
        }
        Self { bench, pc, file, _root: root }
    }

    /// What the person sees of the traffic.
    pub(crate) fn sources(&self) -> TrafficSourcesOwned {
        let served = self.bench.commands.clone().served();
        block_on(served.traffic().sources(&CallContext::local())).expect("listed")
    }

    /// The person starts what `spec` asks for.
    pub(crate) fn record(&self, spec: TrafficSpecOwned) -> Result<TrafficStartedOwned, CallError<TrafficErrorOwned>> {
        let served = self.bench.commands.clone().served();
        block_on(served.traffic().record(&CallContext::local(), spec))
    }
}

/// An app with its projects and modules in `root`: one without files looks for no programs.
fn on_files(root: &Path) -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("person", sw_actors::Settings::default(), clock.now()).expect("the person joins");
    let folders = sw_paths::Folders::under(root.to_owned());
    let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [1; 16], Limits::default());
    let commands = commands.expect("an untitled project");
    // no worker lies beside a test
    commands.use_importer(sw_data::import::Importer::in_place());
    commands
}

/// The capture of the sources with these ids.
pub(crate) fn spec(ids: &[&str]) -> TrafficSpecOwned {
    let ids = ids.iter().map(|id| MaxLen::new((*id).to_owned()).expect("short")).collect();
    TrafficSpecOwned {
        sources: MaxLen::new(ids).expect("few"),
        others: false,
        program: None,
        settings: None,
    }
}

/// Waits until `done`; `what` names the wait in the panic.
pub(crate) fn until(what: &str, done: impl Fn() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < NEVER, "waited for this: {what}");
        std::thread::sleep(LOOK_EVERY);
    }
}

/// A pcapng of [PACKETS] datagrams on one card, 1 ms apart from now on, with [LOST] others before the last one.
fn capture() -> Vec<u8> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_micros();
    let now = u64::try_from(now).expect("before the year 500000");
    // the section, of an unknown length, then an Ethernet card that keeps all
    let mut file = block(0x0a0d_0d0a, &[&0x1a2b_3c4d_u32.to_le_bytes()[..], &[1, 0, 0, 0], &[0xff; 8]].concat());
    file.extend(block(1, &[1, 0, 0, 0, 0, 0, 0, 0]));
    for nth in 0..PACKETS {
        let frame = datagram(&vec![b'x'; nth + 1]);
        let at = now + 1_000 * nth as u64;
        let len = frame.len() as u32;
        let head = [0, (at >> 32) as u32, at as u32, len, len];
        let mut body: Vec<u8> = head.iter().flat_map(|value| value.to_le_bytes()).collect();
        body.extend(&frame);
        body.resize(body.len().next_multiple_of(4), 0);
        if nth + 1 == PACKETS {
            // the option of the packets lost since the one before, then the end of the options
            body.extend([4, 0, 8, 0]);
            body.extend(LOST.to_le_bytes());
            body.extend([0; 4]);
        }
        file.extend(block(6, &body));
    }
    file
}

/// A block of a pcapng.
fn block(kind: u32, body: &[u8]) -> Vec<u8> {
    let total = (body.len() as u32 + 12).to_le_bytes();
    [&kind.to_le_bytes()[..], &total, body, &total].concat()
}

/// The Ethernet frame of a datagram that says `data`, between two addresses for documentation.
fn datagram(data: &[u8]) -> Vec<u8> {
    let len = data.len() as u8;
    let mut frame = vec![
        2,
        0,
        0,
        0,
        0,
        2,
        2,
        0,
        0,
        0,
        0,
        1,
        8,
        0,
        0x45,
        0,
        0,
        28 + len,
        0,
        0,
        0,
        0,
        64,
        17,
        0,
        0,
    ];
    frame.extend([192, 0, 2, 1, 192, 0, 2, 2, 0x13, 0x88, 0, 53, 0, 8 + len, 0, 0]);
    frame.extend(data);
    frame
}
