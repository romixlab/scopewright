//! The list over the real command API behind its gate, headless.

use egui::vec2;
use egui_kittest::Harness;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::SessionTime;
use sw_commands::Commands;
use sw_data_ui::{Api, DataPanel};
use sw_session_host::{Clock, Tasks, Threads};
use ve_basics::calls::im_promise::{Manual, Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::call::BoxFuture;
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

/// The width and height of the page beside the rail of a small window.
pub(crate) const PAGE: egui::Vec2 = vec2(1050.0, 640.0);

/// The page of a new session, settled.
pub(crate) fn panel() -> Harness<'static, DataPanel> {
    settled(PAGE, DataPanel::new)
}

/// The page that `make` makes over a new session, of `size`, settled.
pub(crate) fn settled(size: egui::Vec2, make: impl FnOnce(Api) -> DataPanel) -> Harness<'static, DataPanel> {
    let (api, manual) = api();
    let mut h = sw_ui_testkit::settled(size, manual, DataPanel::ui, make(api));
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}
