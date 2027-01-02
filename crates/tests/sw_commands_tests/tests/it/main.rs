//! The command API through its gate, against a fake Portwright: the worked example of command-api.md section 7 and
//! the ways a held call ends.

mod adc;
mod agents;
mod analyses;
mod analyses_added;
mod asked;
mod asking;
mod bank_samples;
mod big;
mod boards;
mod burst_groups;
mod bursts;
mod camera;
mod camera_asks;
mod camera_records;
mod can;
mod can_health;
mod can_logs;
mod can_project;
mod can_timers;
mod capture_files;
mod capture_texts;
mod chained;
mod changes;
mod chart_tiles;
mod charts;
mod clocks;
mod closed;
mod compare;
mod computed;
mod cuts;
mod data;
mod data_derive;
mod data_files;
mod data_import;
mod data_importers;
mod data_places;
mod data_settings;
mod data_shown;
mod data_steps;
mod data_tables;
mod decoders;
mod decoders_kept;
mod defined;
mod delays;
mod demo;
mod demo_arm;
mod demo_tour;
mod derived;
mod device_fields;
mod edits;
mod ended;
mod entries;
mod entries_armed;
mod entries_bench;
mod entries_checks;
mod entries_checks_lanes;
mod entries_on_item;
mod entries_stretch;
mod export_modules;
mod exports;
mod exports_spectrogram;
mod exports_tables;
mod fields;
mod files;
mod filter;
mod finding;
mod firmware;
mod freeing;
mod heat_map;
mod held;
mod held_levels;
mod hub;
mod i2c;
mod i2c_lines;
mod import;
mod import_undo;
mod imported_banks;
mod joining;
mod keep_full_disk;
mod keep_rules;
mod kept_grants;
mod lane_filters;
mod lane_list;
mod lane_sounds;
mod lanes;
mod lanes_arranged;
mod lasting_links;
mod layout_text;
mod layouts;
mod leaving;
mod level_forms;
mod library;
mod logic;
mod logic_stream;
mod looks;
mod made;
mod marks;
mod mcap_files;
mod memory;
mod module_entries;
mod moved;
mod moves;
mod newcomer;
mod newer;
mod observed;
mod ogg;
mod old_scripts;
mod onto;
mod orientations;
mod own_types;
mod packet_lane;
mod packets;
mod page_files;
mod panel_lanes;
mod pictures;
mod pictures_svg;
mod pose_ghosts;
mod pose_shown;
mod poses;
mod poses_files;
mod poses_find;
mod project;
mod quitting;
mod rate;
mod read_only;
mod readings;
mod reads;
mod recompute;
mod reconnect;
mod record;
mod recorded_before;
mod recover;
mod refused;
mod rename;
mod reports;
mod resume;
mod robot_pictures;
mod samples;
mod save_span;
mod saved_levels;
mod saving;
mod script_decoders;
mod script_ends;
mod scripted;
mod scripts;
#[cfg(unix)]
mod serial;
mod session;
mod sessions;
mod share;
mod similar;
mod simulation_files;
mod slot_sources;
mod slots;
mod sound;
mod sound_card;
mod sound_files;
mod sources;
mod span;
mod spectrogram;
mod spi_send;
mod spi_watch;
mod spilling;
mod split;
mod strays;
mod tabs;
mod tags;
mod tapes;
mod threads;
mod threads_area;
mod tiles;
mod tour;
mod tree;
mod uart;
mod uart_lines;
mod unasked;
mod undo_history;
mod undo_kinds;
mod undo_saved;
mod updates;
mod vcd_files;
mod videos;
mod view;
mod visible_folder;
mod wait_item;
mod watch;
mod windows;
mod ww_hub;
mod xy;

use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Actors, Connection, Joining, Settings, actor_id};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{ActViewOwned, ActorId, ActorKind, ApprovalOwned, Face, OutcomeOwned, SessionTime, TapeRun, TimeRange};
use sw_commands::{Commands, Limits, Served, Tick};
use sw_fake_device::{FakePortwright, THRESHOLD_MAX, vbus_cycle_args, vbus_cycle_path};
use sw_session_api::{JobId, JobStateOwned, Jobs as _, OpenedFile, Session as _, Tapes as _};
use sw_session_host::{Clock, Tasks};
use tokio::time::Instant;
use wire_weaver::by_path::{PathOp, encode};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_self::{ApiBundleOwned, ApiLevelLocationOwned, Effects};
use ww_si::{Millis, Nanos};

/// The session clock on tokio's clock, which the tests pause.
struct TokioClock {
    zero: Instant,
    /// Session time 0 in UTC.
    wall_zero: Tick,
    /// The test's runtime: a script sleeps on a thread of its own, which has none.
    test: Option<tokio::runtime::Handle>,
}

/// When a bench's session starts in UTC: 2026-12-17 00:00.
const WALL_ZERO: Tick = Tick(1_797_465_600_000_000_000);

impl Clock for TokioClock {
    fn now(&self) -> SessionTime {
        let nanos = i64::try_from(self.zero.elapsed().as_nanos()).expect("a test runs for less than 292 years");
        SessionTime::new(Nanos::new(nanos))
    }

    fn wall_zero(&self) -> Tick {
        self.wall_zero
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        let nanos = u64::try_from(at.raw()).unwrap_or(0);
        let _test = self.test.as_ref().map(tokio::runtime::Handle::enter);
        Box::pin(tokio::time::sleep_until(self.zero + Duration::from_nanos(nanos)))
    }
}

/// Background work on the test's runtime, so it goes on only while the test waits.
struct TokioTasks;

impl Tasks for TokioTasks {
    fn spawn(&self, _name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        tokio::spawn(work);
        Ok(())
    }
    fn blocking(&self, _name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        // run at once: the test decides the order. On a thread, as in the app: a task of tokio that never yields gets
        // nothing more from a pipe once its budget is used up
        let test = tokio::runtime::Handle::current();
        let run = move || {
            let _clock = test.enter();
            work();
        };
        if let Err(panic) = std::thread::spawn(run).join() {
            std::panic::resume_unwind(panic);
        }
        Ok(())
    }
}

/// The bytes free on the disk of a bench: 1 TiB, more than any setting keeps free.
const DISK_FREE: u64 = 1 << 40;

/// The connection of agent `claude-code#1`.
const AGENT: Connection = Connection(1);

/// The person at the app, agent `claude-code#1` on [AGENT] and a fake Portwright under role `pw0`.
struct Bench {
    commands: Commands,
    served: Arc<Served>,
    device: Arc<FakePortwright>,
    index: u32,
    /// The WireWeaver hub, in memory, with no device plugged in.
    hub: Arc<sw_devices::FakeHub>,
    /// The app's folders, a scratch folder.
    root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::numbered([7; 16])
    }

    /// The agent makes the project in front its default, once the one it began in closed.
    async fn agent_to_front(&self) {
        let front = self.commands.focused();
        self.served.session().attach(&Self::agent(), front).await.expect("it is open");
    }

    /// [Self::new] in a process of `record`, which the ids of the session's runs hash.
    fn numbered(record: [u8; 16]) -> Self {
        Self::made(|actors, clock, root| {
            let commands = Commands::new(actors, clock, Arc::new(TokioTasks), record);
            commands.use_folders(sw_paths::Folders::under(root.to_owned()));
            commands
        })
    }

    /// The bench with its session on files under its scratch folder.
    fn on_files() -> Self {
        Self::on_files_at([7; 16], WALL_ZERO)
    }

    /// [Self::on_files] in a process of `record` whose session time 0 is `wall_zero` in UTC.
    fn on_files_at(record: [u8; 16], wall_zero: Tick) -> Self {
        Self::on_files_of(record, wall_zero, Limits::default())
    }

    /// [Self::on_files] within `limits`.
    fn on_files_within(limits: Limits) -> Self {
        Self::on_files_of([7; 16], WALL_ZERO, limits)
    }

    /// [Self::on_files_at] within `limits`.
    fn on_files_of(record: [u8; 16], wall_zero: Tick, limits: Limits) -> Self {
        Self::on_files_with(record, wall_zero, limits, Arc::new(TokioTasks))
    }

    /// [Self::on_files] with its background work run by `tasks`.
    fn on_files_on(tasks: Arc<dyn Tasks>) -> Self {
        Self::on_files_with([7; 16], WALL_ZERO, Limits::default(), tasks)
    }

    /// [Self::on_files_of] with its background work run by `tasks`.
    fn on_files_with(record: [u8; 16], wall_zero: Tick, limits: Limits, tasks: Arc<dyn Tasks>) -> Self {
        Self::made_at(wall_zero, |actors, clock, root| {
            let folders = sw_paths::Folders::under(root.to_owned());
            Commands::on_files(actors, clock, tasks, folders, record, limits).expect("an untitled project")
        })
    }

    /// A new start on the files `root` already holds, as after a quit or a crash (PLAT-20).
    fn on_files_again(root: tempfile::TempDir, record: [u8; 16], wall_zero: Tick, limits: Limits) -> Self {
        Self::made_on(root, wall_zero, |actors, clock, root| {
            let folders = sw_paths::Folders::under(root.to_owned());
            Commands::on_files(actors, clock, Arc::new(TokioTasks), folders, record, limits).expect("an untitled project")
        })
    }

    /// The bench without a disk for its sessions, as on the web, within `limits`.
    fn in_memory_within(limits: Limits) -> Self {
        Self::made(|actors, clock, _root| Commands::within(actors, clock, Arc::new(TokioTasks), [7; 16], limits).expect("a store in RAM"))
    }

    /// The bench on the commands `make` gives over the actors, the clock and the app's folder.
    fn made(make: impl FnOnce(Arc<Actors>, Arc<TokioClock>, &std::path::Path) -> Commands) -> Self {
        Self::made_at(WALL_ZERO, make)
    }

    /// [Self::made] on a clock whose session time 0 is `wall_zero` in UTC.
    fn made_at(wall_zero: Tick, make: impl FnOnce(Arc<Actors>, Arc<TokioClock>, &std::path::Path) -> Commands) -> Self {
        let root = visible_folder::visible();
        Self::made_on(root, wall_zero, make)
    }

    /// [Self::made_at] on `root`, a scratch folder of its own or one kept from an earlier bench.
    fn made_on(
        root: tempfile::TempDir,
        wall_zero: Tick,
        make: impl FnOnce(Arc<Actors>, Arc<TokioClock>, &std::path::Path) -> Commands,
    ) -> Self {
        let clock = Arc::new(TokioClock {
            zero: Instant::now(),
            wall_zero,
            test: tokio::runtime::Handle::try_current().ok(),
        });
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let joining = Joining {
            name: "claude-code",
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: None,
        };
        actors.join(AGENT, &joining, clock.now()).expect("the agent joins");
        let commands = make(Arc::new(actors), clock, root.path());
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        commands.set_widget_kinds(["terminal".to_owned()]);
        // its projects lie on a disk with room, as does what is taken out, whatever the disk of the test has
        commands.use_disk(|_folder| Ok(DISK_FREE));
        commands.use_drives(|_folder| Ok(DISK_FREE));
        let device = Arc::new(FakePortwright::new());
        let index = commands.mount("pw0", device.clone()).expect("pw0 is a role");
        let hub = Arc::new(sw_devices::FakeHub::new());
        commands.use_hub(hub.clone());
        let served = Arc::new(commands.clone().served());
        Self { commands, served, device, index, hub, root }
    }

    fn person() -> CallContext {
        CallContext::local()
    }

    fn agent() -> CallContext {
        CallContext::local().with_connection(ConnectionId(AGENT.0))
    }

    fn person_id() -> ActorId {
        actor_id("roman")
    }

    fn agent_id() -> ActorId {
        actor_id("claude-code#1")
    }

    /// The agent's `devices.pw0.plug.vbus_cycle(500 ms)`, running on its own task.
    fn agent_cycles(&self) -> tokio::task::JoinHandle<Result<Vec<u8>, Error>> {
        let served = self.served.clone();
        let index = self.index;
        tokio::spawn(async move {
            let cx = Self::agent();
            let slot = served.devices(&cx, index).await?;
            let args = vbus_cycle_args(Millis::new(500)).expect("the arguments serialize");
            slot.call(&cx, &vbus_cycle_path(), args).await
        })
    }

    /// The approvals still pending, once the agent's call asked for one.
    async fn pending(&self) -> Vec<ApprovalOwned> {
        let filter = ApprovalFilter { actor: None, pending: true };
        for _ in 0..100 {
            let pending = self.served.actors().approvals(&Self::person(), filter.clone()).await.expect("readable");
            if !pending.is_empty() {
                return pending.into_inner();
            }
            tokio::task::yield_now().await;
        }
        panic!("no approval was asked for");
    }

    /// Answers the next approval asked for: once.
    async fn approve_next(&self) {
        let approval = self.pending().await.remove(0);
        let answer = sw_api_types::AnswerOwned::Once;
        self.served.actors().answer(&Self::person(), approval.id, answer).await.expect("the person answers");
    }

    /// Lets job `job` run on the test's runtime until it ends; how it ended.
    async fn ended(&self, job: JobId) -> JobStateOwned {
        let session = self.served.session();
        for _ in 0..100 {
            tokio::task::yield_now().await;
            let info = session.jobs().one(&Self::person(), job).await.expect("the job is listed");
            if info.state != JobStateOwned::Running {
                return info.state;
            }
        }
        panic!("job {job:?} still runs");
    }

    /// Lets the job that reads `opened` run until it is done; the tape and run the file went to.
    async fn read(&self, opened: OpenedFile) -> TapeRun {
        assert_eq!(self.ended(opened.job).await, JobStateOwned::Done, "the file is read");
        let tapes = self.served.session().tapes().list(&Self::person()).await.expect("the tapes");
        let tape = tapes.iter().find(|tape| tape.runs.iter().any(|run| run.run == opened.run));
        TapeRun { tape: tape.expect("the run joined a tape").tape, run: opened.run }
    }

    /// Every act on the Who track.
    async fn acts(&self) -> Vec<ActViewOwned> {
        let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
        let acts = self.served.actors().acts(&Self::person(), all, None, 200).await.expect("readable");
        acts.into_inner()
    }
}

/// command-api.md section 7: the agent asks, the policy asks, the person approves, the device cycles on the
/// person's authority and the act names both.
#[tokio::test(start_paused = true)]
async fn an_approved_cycle_runs_for_the_approver_and_names_both() {
    let bench = Bench::new();
    let call = bench.agent_cycles();
    let pending = bench.pending().await;
    let [approval] = pending.as_slice() else {
        panic!("one approval: {pending:?}")
    };
    assert_eq!(approval.actor, Bench::agent_id());
    assert_eq!(approval.path.as_str(), "devices.pw0.plug.vbus_cycle");
    assert!(approval.args.contains("500"), "the arguments show: {:?}", approval.args);

    let answer = sw_api_types::AnswerOwned::Once;
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, answer)
        .await
        .expect("the person answers");
    let reply = call.await.expect("the task ends");
    assert!(reply.is_ok(), "the cycle runs: {reply:?}");

    let cycles = bench.device.cycles();
    let [cycle] = cycles.as_slice() else {
        panic!("one cycle: {cycles:?}")
    };
    assert_eq!(cycle.principal.map(|p| p.0), Some(Bench::person_id().0), "it ran on the person's authority");

    let acts = bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!(act.actor, Bench::agent_id());
    assert_eq!(act.approver, Some(Bench::person_id()));
    assert_eq!(act.via, sw_api_types::Authority::Approval(approval.id));
    assert_eq!(act.role.as_ref().map(|r| r.0.as_str()), Some("pw0"));
    assert_eq!(act.path.as_str(), "devices.pw0.plug.vbus_cycle");
    assert_eq!(act.outcome, OutcomeOwned::Ok);
    assert_eq!(bench.commands.unrecorded(), 0);
}

/// The person's own cycle runs at once, on the policy, and is an act of theirs.
#[tokio::test(start_paused = true)]
async fn the_persons_cycle_runs_on_the_policy() {
    let bench = Bench::new();
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");

    let acts = bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!(act.actor, Bench::person_id());
    assert_eq!(act.approver, None);
    assert_eq!(act.via, sw_api_types::Authority::Policy);
}

/// An act is a span on its actor's lane of the tape's run in the store, the actor named there.
#[tokio::test(start_paused = true)]
async fn an_act_is_a_span_on_its_actors_lane_in_the_store() {
    let bench = Bench::new();
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(200)).expect("the arguments serialize");
    slot.call(&cx, &vbus_cycle_path(), args).await.expect("the cycle runs");

    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store reads");
    let tracks: Vec<_> = snapshot.runs.values().flat_map(|run| run.tracks.values()).collect();
    let [track] = tracks.as_slice() else {
        panic!("one Who lane: {}", tracks.len())
    };
    let read = track.items(None, store.cache()).expect("the lane reads");
    let [item] = read.items.as_slice() else {
        panic!("one act: {}", read.items.len())
    };
    let acts = bench.acts().await;
    assert_eq!((item.start, item.end), (acts[0].span.start.raw(), acts[0].span.end.raw()), "the span is the act's");
    let state = store.project().state();
    let named: Vec<_> = state.actors.values().map(|actor| (actor.name.as_str(), actor.kind)).collect();
    assert_eq!(named, [("roman", ActorKind::Person)]);
}

/// A read of the device is no act and asks nobody.
#[tokio::test(start_paused = true)]
async fn an_agents_read_runs_and_leaves_no_act() {
    let bench = Bench::new();
    let cx = Bench::agent();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    slot.read(&cx, &sw_fake_device::vbus_path()).await.expect("the agent reads");
    assert!(bench.acts().await.is_empty());
}

/// Makes the threshold of a bank in the fake's `model` one that actuates, which an agent's write asks the person for.
fn threshold_actuates(model: &mut ApiBundleOwned) {
    let level = model.traits.iter_mut().find_map(|level| match level {
        ApiLevelLocationOwned::InLine { level, .. } if level.trait_name == "BankApi" => Some(level),
        _ => None,
    });
    let threshold = level.expect("the banks").items.iter_mut().find(|item| item.ident == "threshold");
    let threshold = threshold.expect("a bank's threshold");
    threshold.meta.as_mut().expect("its effects").effects = Effects::ACTUATE;
}

/// A write that actuates and that the device refuses with its own error is an act that failed, for that reason.
#[tokio::test(start_paused = true)]
async fn a_refused_write_is_an_act_that_failed() {
    let bench = Bench::new();
    let cx = Bench::person();
    let device = Arc::new(FakePortwright::with_model(threshold_actuates));
    let index = bench.commands.mount("pw1", device.clone()).expect("pw1 is a role");
    let slot = bench.served.devices(&cx, index).await.expect("pw1 is there");
    for threshold in [THRESHOLD_MAX + 1, THRESHOLD_MAX] {
        // bank[0].threshold
        let write = PathOp::Write(encode(&threshold).expect("a u16"));
        slot.request(&cx, &[1, 0, 1], write).await.expect("the device answers");
    }

    assert_eq!(device.bank_threshold(0), Some(THRESHOLD_MAX));
    let outcomes: Vec<_> = bench.acts().await.into_iter().map(|act| act.outcome).collect();
    let refused = OutcomeOwned::Failed {
        error: MaxLen::new("FakeError::OverThreshold".to_owned()).expect("short"),
    };
    assert_eq!(outcomes, [refused, OutcomeOwned::Ok]);
}
