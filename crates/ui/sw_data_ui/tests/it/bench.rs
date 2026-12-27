//! The list over the real command API behind its gate, headless.

use egui::vec2;
use egui_kittest::Harness;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _};
use sw_commands::{Commands, Limits, SettledTasks};
use sw_data_ui::{Api, DataPanel};
use sw_session_host::{Clock, Tasks, Threads};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A session clock that never moves.
struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// The command API of a new session of the person "roman", on a runtime that runs when it is settled.
pub(crate) fn api() -> (Api, Manual) {
    api_on(Arc::new(Threads))
}

/// [api], its session's work on `tasks`.
pub(crate) fn api_on(tasks: Arc<dyn Tasks>) -> (Api, Manual) {
    let commands = commands(tasks);
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    (commands.caller().promises(runtime), manual)
}

/// The commands of a new session of the person "roman", whose work runs on `tasks`.
pub(crate) fn commands(tasks: Arc<dyn Tasks>) -> Commands {
    let clock: Arc<dyn Clock> = Arc::new(StillClock);
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    Commands::new(Arc::new(actors), clock, tasks, [7; 16])
}

/// [api_on] over a project saved in `folder`, on a disk that is never full; the commands can say another room.
pub(crate) fn api_in(folder: &std::path::Path, tasks: Arc<dyn Tasks>) -> (Api, Manual, Commands) {
    let clock: Arc<dyn Clock> = Arc::new(StillClock);
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    let folders = sw_paths::Folders::under(folder.to_owned());
    let commands = Commands::on_files(Arc::new(actors), clock, tasks, folders, [7; 16], Limits::default());
    let commands = commands.expect("the folder takes a project");
    // never the free room of the disk these tests run on
    commands.answer_disk_left(ww_si::Count::new(u64::MAX));
    let file = folder.join("bench.wwt").to_str().expect("a scratch path is text").to_owned();
    let file = ProjectPathOwned(MaxLen::new(file).expect("a scratch path is short"));
    let person = commands.caller();
    block_on(async { person.session().project().save_as(&person.cx(), file).await }).expect("it is saved");
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    (commands.caller().promises(runtime), manual, commands)
}

/// The width and height of the page beside the rail of a small window.
pub(crate) const PAGE: egui::Vec2 = vec2(1050.0, 640.0);

/// The page of a new session, settled.
pub(crate) fn panel() -> Harness<'static, DataPanel> {
    settled(PAGE, DataPanel::new)
}

/// The page that `make` makes over a new session, of `size`, settled: each frame waits for the work it started, so no count
/// of frames decides a test.
pub(crate) fn settled(size: egui::Vec2, make: impl FnOnce(Api) -> DataPanel) -> Harness<'static, DataPanel> {
    let tasks = Arc::new(SettledTasks::new());
    let (api, manual) = api_on(tasks.clone());
    let mut h = sw_ui_testkit::settled_with(size, (manual, tasks), DataPanel::ui, make(api));
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}
