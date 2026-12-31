//! The bench: a session without a window over made-up devices and data, served on a socket of its own.

use crate::looker::Looker;
use crate::scene::{self, Devices};
use crate::{Failed, files};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::sw_api_types::{PictureAboutOwned, TileNumber, cut_list, cut_text};
use sw_api::sw_layouts_api::TileSize;
use sw_api::sw_picture_api::{PictureOwned, PictureSize};
use sw_api_types::AnswerOwned;
use sw_commands::{Commands, Desk, DeskKey, FakePhotographer, FakeReportDesk, HandsOn, Limits, Served, TileHere, TileSeen, TilesTold};
use sw_layouts::tiles::{Node, TileWindow, Tiles, WindowNumber};
use sw_mcp::McpFace;
use sw_script_rhai::Rhai;
use sw_serve::{McpHost, Net, Outside};
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::{BurstsSettings, McpSettings, ScriptsSettings};
use tokio::runtime::Runtime;
use wire_weaver::CallContext;
use ww_si::{Bytes, Count, Percent};

/// How often the person looks for something to allow.
const LOOKS_EVERY: Duration = Duration::from_millis(100);

/// The views of the app; the guide's topic `views` names each.
const KINDS: [&str; 27] = [
    "agent",
    "can-bus",
    "chart",
    "data-entry",
    "data-recipe",
    "data-series",
    "data-step",
    "device-api",
    "device-firmware",
    "device-log",
    "event-histogram",
    "event-table",
    "gpio-bank",
    "packets",
    "portwright-info",
    "portwright-inputs",
    "portwright-meter",
    "portwright-pd",
    "portwright-pins",
    "portwright-power",
    "portwright-settings",
    "script",
    "spectrum-view",
    "start-page",
    "terminal",
    "uart-terminal",
    "xy-view",
];

/// The API snapshots the app embeds: a filter reads the fields of a CAN frame by them.
static SNAPSHOTS: ww_snapshots::Set = ww_api::snapshot_set!(siblings_of = "ww_gpio");
/// Finds them for a track's items.
static RESOLVER: LazyLock<ww_snapshots::Resolver> = LazyLock::new(|| ww_snapshots::Resolver::new().with_set(&SNAPSHOTS));

/// A running session with three recordings, two devices that send, a person who allows what asks, and a socket.
///
/// Nothing of it lies outside its folder. Dropping it ends it.
pub struct Bench {
    /// The commands of the session.
    pub commands: Commands,
    /// The devices plugged in.
    pub devices: Devices,
    /// The bench's own client.
    pub looker: Looker,
    host: Option<McpHost>,
    sockets: PathBuf,
    /// Where the app keeps projects.
    projects: PathBuf,
}

impl Bench {
    /// Makes one on `runtime`, its own files under `own` and those of the job in `given`; the recordings take a step every
    /// `step`.
    ///
    /// # Errors
    ///
    /// When a part of it does not start.
    pub fn new(runtime: &Runtime, (own, given): (&Path, &Path), step: Duration) -> Result<Self, Failed> {
        files::write(given)?;
        let commands = session(own)?;
        let served = Arc::new(commands.clone().served());
        runtime.spawn(allowing(served));
        let face = McpFace::new(&commands, McpSettings::default());
        let (looker, devices) = runtime.block_on(async {
            let looker = Looker::connect(face.clone()).await?;
            scene::recorded(&commands, &looker, step).await?;
            Ok::<_, Failed>((looker, Devices::plug(&commands)?))
        })?;
        runtime.spawn(scene::live(devices.clone()));
        let sockets = own.join("sockets");
        let host = McpHost::start(face, &sockets, Outside { net: Net::Loopback, port: 0 }).map_err(Failed::at("no socket"))?;
        Ok(Self {
            commands,
            devices,
            looker,
            host: Some(host),
            sockets,
            projects: folders(own).projects(),
        })
    }

    /// The folder of its socket, for [crate::relay].
    pub fn sockets(&self) -> &Path {
        &self.sockets
    }

    /// Saves the project and copies it to `file`.
    ///
    /// # Errors
    ///
    /// When it is not saved, or was before.
    pub async fn save(&self, file: &Path) -> Result<(), Failed> {
        self.looker.call("session.project.save_as", json!({ "path": "bench.wwt" })).await?;
        let copied = std::fs::copy(self.projects.join("bench.wwt"), file);
        copied.map(|_bytes| ()).map_err(Failed::at("the project was not copied"))
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        if let Some(host) = self.host.take() {
            host.close();
        }
    }
}

/// The folders of the app, under `own`.
fn folders(own: &Path) -> sw_paths::Folders {
    sw_paths::Folders::under(own.join("app"))
}

/// The session, its files under `own`.
fn session(own: &Path) -> Result<Commands, Failed> {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("person", Settings::default(), clock.now()).map_err(Failed::at("no person"))?;
    let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders(own), [7; 16], Limits::default())
        .map_err(Failed::at("no project"))?;
    commands.set_snapshots(&RESOLVER);
    commands.set_known_types(&SNAPSHOTS);
    commands.use_importer(sw_data::import::Importer::in_place());
    commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    commands.set_widget_kinds(KINDS.map(str::to_owned));
    commands.use_report_desk(FakeReportDesk::new());
    let left_out = commands.use_bursts_presets(&BurstsSettings::default());
    if !left_out.is_empty() {
        return Err(Failed::new("the app's own presets are refused"));
    }
    shown(&commands);
    Ok(commands)
}

/// Lets the session show one tile, the timeline.
fn shown(commands: &Commands) {
    let project = commands.focused();
    let timeline = TileNumber(1);
    let seen = TileSeen {
        tile: timeline,
        project: Some(project),
        title: "Timeline".to_owned(),
        terminal: None,
        is_shown: true,
    };
    let blank = PictureOwned {
        size: PictureSize {
            width: 1,
            height: 1,
            scale: Percent::new(100),
            length: Bytes::new(0),
        },
        about: PictureAboutOwned {
            title: cut_text("Timeline"),
            widgets: cut_list([]),
            widgets_left_out: Count::new(0),
            timelines: cut_list([]),
            blanked: cut_list([]),
        },
        png: cut_list([]),
    };
    commands.use_photographer(FakePhotographer::new(vec![seen.clone()], blank));
    let windows = vec![TileWindow {
        root: Some(Node::one(timeline)),
        ..TileWindow::empty(WindowNumber::MAIN)
    }];
    let desk = Desk {
        key: DeskKey { session: project, page: "timeline".to_owned() },
        is_shown: true,
        tiles: Tiles { windows },
        hands: HandsOn::default(),
    };
    let tile = TileHere {
        seen,
        widget: None,
        size: Some(TileSize { width: 1_280, height: 800 }),
    };
    let _app = commands.use_fake_tiler(TilesTold { tiles: vec![tile], desks: vec![desk] });
}

/// The person at the bench: allows each act that asks, once.
async fn allowing(served: Arc<Served>) {
    let person = CallContext::local();
    loop {
        tokio::time::sleep(LOOKS_EVERY).await;
        let filter = ApprovalFilter { actor: None, pending: true };
        let Ok(pending) = served.actors().approvals(&person, filter).await else {
            continue;
        };
        for approval in pending.into_inner() {
            // one that ended meanwhile needs no answer
            let _answered = served.actors().answer(&person, approval.id, AnswerOwned::Once).await;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_guide_names_each_view_of_the_bench() {
        let views = sw_api::guide::topic("views").expect("a topic").text;
        for kind in super::KINDS {
            assert!(views.contains(&format!("`{kind}`")), "{kind}");
        }
    }
}
