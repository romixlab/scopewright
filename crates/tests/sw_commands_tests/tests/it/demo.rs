//! `session.demo` (PLAT-60): the start page's demo opened as an untitled project, each scene a tape written whole, the
//! loop's analyses run as the caller's jobs, and the PWM outputs in the XY view; the empty session the caller left
//! closes.

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::rate::SNAPSHOTS;
use crate::record::{record, sources};
use std::sync::{Arc, Mutex, OnceLock};
use sw_api::Scopewright as _;
use sw_api_types::{SessionId, WidgetSourceOwned};
use sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
use sw_devices_api::Hub as _;
use sw_fake_device::FakePortwright;
use sw_layouts_api::Layouts as _;
use sw_session_api::{DemoKind, JobStateOwned, Jobs as _, Project as _, Session as _, Tapes as _};

#[tokio::test(start_paused = true)]
async fn the_demo_opens_every_scene_as_a_tape_with_its_analyses() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    bench.commands.set_widget_kinds([sw_jobs::xy::XY_VIEW.to_owned()]);
    let session = bench.served.session();
    let person = Bench::person();
    let left = session.current(&person).await.expect("readable").id;

    let id = session.demo(&person, None).await.expect("the demo opens");
    assert_ne!(id, left, "a new session");
    assert_eq!(session.current(&person).await.expect("readable").id, id, "the caller is bound to it");
    let open: Vec<_> = session.list(&person).await.expect("readable").iter().map(|info| info.id).collect();
    assert_eq!(open, [id], "the empty session left closed");

    let tapes = session.tapes().list(&person).await.expect("readable");
    let names: Vec<_> = tapes.iter().map(|tape| tape.name.as_str().to_owned()).collect();
    assert_eq!(names, sw_demo::Take::ALL.map(|take| take.name().to_owned()), "a tape a scene, in the loop's order");
    let runs: Vec<_> = tapes.iter().map(|tape| tape.runs.as_slice()).collect();
    assert!(runs.iter().all(|runs| runs.len() == 1), "one run a tape: {runs:?}");
    assert!(
        runs.windows(2).all(|pair| pair[0][0].end.is_some_and(|end| end.raw() < pair[1][0].start.raw())),
        "the scenes ended, one after another"
    );

    let jobs = session.jobs().list(&person).await.expect("readable").into_inner();
    for job in &jobs {
        assert_eq!(ended(&bench, job.id).await, JobStateOwned::Done, "{job:?}");
    }
    let analyses = analysed(&session, &person).await;
    assert_eq!(analyses.spectrograms.len(), 1, "the sound's spectrogram");
    assert_eq!(analyses.filters.len(), sw_demo::can_filters().len(), "every filter lane");
    assert_eq!(analyses.heat_maps.len(), 1, "the frames per identifier");
    assert!(
        analyses.heat_maps[0].settings.low_end_on_top,
        "the lowest identifiers on top, as the word's top row"
    );
    assert!(analyses.filters.iter().all(|filter| filter.events.get() > 0), "each lane holds a part of the word");

    let widgets = bench.served.layouts().widgets(&person).await.expect("readable").into_inner();
    let xy = widgets
        .iter()
        .find(|widget| widget.kind.as_str() == sw_jobs::xy::XY_VIEW)
        .expect("the XY view open");
    assert!(matches!(xy.source, Some(WidgetSourceOwned::Pair(_))), "on the filtered outputs: {xy:?}");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// Background work that notes which session is in front once the demo's scenes are written.
#[derive(Default)]
struct Watching {
    commands: OnceLock<sw_commands::Commands>,
    in_front: Mutex<Vec<SessionId>>,
}

impl sw_session_host::Tasks for Watching {
    fn spawn(&self, name: &str, work: wire_weaver::call::BoxFuture<'static, ()>) -> std::io::Result<()> {
        crate::TokioTasks.spawn(name, work)
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        crate::TokioTasks.blocking(name, work)?;
        if name == sw_commands::DEMO_TASK {
            let commands = self.commands.get().expect("the bench is made");
            self.in_front.lock().expect("not poisoned").push(commands.focused());
        }
        Ok(())
    }
}

/// The person moves to the demo once its scenes are written, so its first frame has them all (PLAT-60).
#[tokio::test(start_paused = true)]
async fn the_demo_comes_to_the_front_with_every_scene_written() {
    let tasks = Arc::new(Watching::default());
    let bench = Bench::on_files_on(tasks.clone());
    bench.commands.set_snapshots(&SNAPSHOTS);
    assert!(tasks.commands.set(bench.commands.clone()).is_ok(), "set once");
    let left = bench.commands.focused();
    let demo = bench.served.session().demo(&Bench::person(), None).await.expect("the demo opens");
    assert_eq!(
        *tasks.in_front.lock().expect("not poisoned"),
        [left],
        "the scenes are written behind the empty session"
    );
    assert_eq!(bench.commands.focused(), demo);
}

/// A process that draws no XY view, such as a command line, opens the demo without one.
#[tokio::test(start_paused = true)]
async fn a_process_without_the_xy_view_opens_the_demo_without_it() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let person = Bench::person();
    bench.served.session().demo(&person, None).await.expect("the demo opens");
    let tapes = bench.served.session().tapes().list(&person).await.expect("readable");
    assert_eq!(tapes.len(), sw_demo::Take::ALL.len(), "every scene");
    let widgets = bench.served.layouts().widgets(&person).await.expect("readable").into_inner();
    assert!(widgets.iter().all(|widget| widget.kind.as_str() != sw_jobs::xy::XY_VIEW), "{widgets:?}");
}

/// The demo's project closed leaves an untitled one in its place, its name gone with it.
#[tokio::test(start_paused = true)]
async fn the_demo_closed_leaves_an_untitled_project() {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    let person = Bench::person();
    let session = bench.served.session();
    session.demo(&person, None).await.expect("the demo opens");
    session.project().discard_and_close(&person).await.expect("closed");
    let names: Vec<_> = session
        .list(&person)
        .await
        .expect("readable")
        .iter()
        .map(|info| info.name.as_str().to_owned())
        .collect();
    assert_eq!(names, [sw_commands::UNTITLED], "no name of the demo's left");
    assert_eq!(bench.commands.session_name(), sw_commands::UNTITLED, "nor in the window's title");
}

/// A bench whose devices' port has the demo's dongle, as the app's has, beside a real one.
fn with_dongle() -> Bench {
    let bench = Bench::new();
    bench.commands.set_snapshots(&SNAPSHOTS);
    bench.hub.plug("portwright", "PW", Arc::new(FakePortwright::new()));
    let maker = Arc::new(sw_demo_dongle::DemoPortwright);
    bench.commands.use_hub(Arc::new(sw_devices::DemoPort::new(bench.hub.clone(), maker)));
    bench
}

/// The products `hub.devices` lists.
async fn products(bench: &Bench) -> Vec<String> {
    let devices = bench.served.hub().devices(&Bench::person()).await.expect("readable");
    devices.iter().map(|device| device.product.as_str().to_owned()).collect()
}

/// The paths of the sources the demo's dongle has.
async fn listed(bench: &Bench) -> Vec<String> {
    let all = crate::sources::sources(bench).await;
    let of_demo = all.iter().filter(|source| source.source.role.0.as_str() == "demo0");
    of_demo.map(|source| source.source.path.as_str().to_owned()).collect()
}

/// The roles of the bench, each with whether a device is bound to it.
async fn roles(bench: &Bench) -> Vec<(String, bool)> {
    let roles = bench.served.hub().roles(&Bench::person()).await.expect("readable");
    roles.iter().map(|role| (role.role.0.as_str().to_owned(), role.device.is_some())).collect()
}

#[tokio::test(start_paused = true)]
async fn the_persons_demo_has_a_dongle_that_goes_with_it() {
    let bench = with_dongle();
    let person = Bench::person();
    assert_eq!(products(&bench).await, ["portwright"], "none before the click");

    bench.served.session().demo(&person, None).await.expect("the demo opens");
    bench.agent_to_front().await;
    assert_eq!(products(&bench).await, [sw_demo_dongle::PRODUCT, "portwright"]);
    assert!(
        roles(&bench).await.contains(&("demo0".to_owned(), true)),
        "a role of its own, never a real dongle's"
    );
    let has = listed(&bench).await;
    assert!(has.contains(&"meter.reading".to_owned()), "connected: {has:?}");

    bench.served.session().project().discard_and_close(&person).await.expect("closes");
    bench.agent_to_front().await;
    assert_eq!(products(&bench).await, ["portwright"]);
    assert!(roles(&bench).await.iter().all(|(role, _)| role != "demo0"), "its role went with it");
    assert_eq!(listed(&bench).await, Vec::<String>::new(), "its sources too");
}

/// The dongle's thread answers in real time, so this clock is not paused.
#[tokio::test]
async fn the_dongle_records_as_time_passes() {
    let bench = with_dongle();
    bench.served.session().demo(&Bench::person(), None).await.expect("the demo opens");
    let spec = RecordSpecOwned {
        sources: Some(sources("demo0", &["meter.reading"])),
        onto: RecordOntoOwned::Gathering,
    };
    let at = record(&bench, spec).await.expect("records");
    let captures = bench.commands.captures();
    let store = captures.store();
    let several = async {
        loop {
            let snapshot = store.snapshot().expect("the store is readable");
            let track = snapshot.runs.get(&at.run).and_then(|run| run.tracks.values().next());
            let read = track.map(|track| track.items(None, store.cache()).expect("the track reads"));
            let mut items: Vec<_> = read.into_iter().flat_map(|read| read.items).map(|item| item.payload).collect();
            items.dedup();
            if items.len() > 2 {
                return;
            }
            tokio::task::yield_now().await;
        }
    };
    let filled = tokio::time::timeout(std::time::Duration::from_secs(10), several).await;
    filled.expect("the current changes with the session's clock");
}

#[tokio::test(start_paused = true)]
async fn two_demos_share_the_dongle_until_the_last_closes() {
    let bench = with_dongle();
    let person = Bench::person();
    let session = bench.served.session();
    session.demo(&person, None).await.expect("the first opens");
    session.demo(&person, None).await.expect("the second opens");
    assert_eq!(products(&bench).await.len(), 2, "one dongle for both");
    session.project().discard_and_close(&person).await.expect("closes");
    assert_eq!(products(&bench).await.len(), 2, "the other demo still has it");
    session.project().discard_and_close(&person).await.expect("closes");
    assert_eq!(products(&bench).await, ["portwright"]);
}

#[tokio::test(start_paused = true)]
async fn an_agents_demo_has_no_dongle() {
    let bench = with_dongle();
    bench.served.session().demo(&Bench::agent(), None).await.expect("the demo opens");
    assert_eq!(products(&bench).await, ["portwright"]);
}

/// The robot demo has recorded data alone (PLAT-87).
#[tokio::test(start_paused = true)]
async fn the_robot_demo_has_no_dongle() {
    let bench = with_dongle();
    let which = Some(DemoKind::RobotArm);
    bench.served.session().demo(&Bench::person(), which).await.expect("the demo opens");
    assert_eq!(products(&bench).await, ["portwright"]);
}

#[tokio::test(start_paused = true)]
async fn quitting_ends_the_dongle() {
    let bench = with_dongle();
    bench.served.session().demo(&Bench::person(), None).await.expect("the demo opens");
    bench.commands.quit();
    assert_eq!(products(&bench).await, ["portwright"]);
}
