//! What the tests of the tiles share: a session, paths and tables.

use egui::vec2;
use eventfull_core::{ProducerOwned, RunRecordOwned};
use eventfull_dataset::TableSource;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, SessionTime};
use sw_commands::Commands;
use sw_plot_ui::OpenTable;
use sw_session_host::{Clock, Tasks};
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;
use ww_version::{FullVersionOwned, VersionOwned};

/// The width and height of the page beside the rail of a small window.
pub(crate) const PAGE: egui::Vec2 = vec2(1050.0, 640.0);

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

/// The commands of a new session of the person "roman", whose work runs on `tasks`.
pub(crate) fn commands(tasks: Arc<dyn Tasks>) -> Commands {
    let clock: Arc<dyn Clock> = Arc::new(StillClock);
    let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
    Commands::new(Arc::new(actors), clock, tasks, [7; 16])
}

/// The path `path` of the project.
pub(crate) fn at(path: &str) -> DataRefOwned {
    let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
    DataRefOwned { place: DataPlaceOwned::Project, path }
}

/// `source` open as `data/<name>`.
pub(crate) fn table(name: &str, source: impl TableSource + 'static) -> OpenTable {
    OpenTable::new(at(&format!("data/{name}")), Arc::new(source))
}

/// The record of the run that writes a table.
pub(crate) fn record() -> RunRecordOwned {
    RunRecordOwned {
        producer: ProducerOwned {
            id: "test".into(),
            version: FullVersionOwned::new("sw_step_ui".into(), VersionOwned::new(0, 1, 0)),
            git_sha: String::new(),
        },
        settings: None,
        inputs: Vec::new(),
        covers: None,
        covers_parts: Vec::new(),
        application: None,
        aliases: Vec::new(),
    }
}
