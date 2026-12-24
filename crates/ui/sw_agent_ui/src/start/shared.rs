//! What the person set for the next start, held once for the start pages and the panels of all windows (AI-38).

use super::folder::From;
use super::remote::command_of;
use super::{Choice, Place, StartPage};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use sw_across::Across;
use sw_agent::{Preset, Remote, TileId};
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;

/// Most projects whose folder is held; past it the one set longest ago goes.
const FOLDERS_MAX: usize = 64;

/// Most starts that wait for their tile to be drawn; past it the first goes.
#[cfg(not(target_arch = "wasm32"))]
const WANTS_MAX: usize = 16;

/// A project as the folder of its starts is held for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Project {
    /// Its session.
    pub(super) session: SessionId,
    /// Its file; `None` before the first save, and for the demo.
    pub(super) file: Option<PathBuf>,
    /// The folder of its file, or the one the app keeps projects in: its programs start there unless the person types
    /// another. `None` for an app that keeps none.
    pub(super) folder: Option<PathBuf>,
}

/// The project the window of `commands` shows.
pub(crate) fn project(commands: &Commands) -> Project {
    project_of(commands, commands.focused())
}

/// The project of `session`.
pub(super) fn project_of(commands: &Commands, session: SessionId) -> Project {
    let saved = commands.session_info(session).filter(|_| !commands.is_demo(session));
    let file = saved.and_then(|info| info.path).map(|path| PathBuf::from(path.0.into_inner()));
    // a page's file is a name without a folder
    let folder = file.as_deref().and_then(Path::parent).filter(|folder| !folder.as_os_str().is_empty());
    let folder = folder.map(Path::to_owned).or_else(|| commands.agents().host().projects);
    Project { session, file, folder }
}

/// What is set for every project alike.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Picks {
    /// Where the panel starts an agent: [Place::Here] or [Place::There].
    pub(super) place: Place,
    /// The agent on another PC, as its fields have it.
    pub(super) far: Remote,
    /// The files the person named, by the program's name.
    pub(super) given: BTreeMap<&'static str, PathBuf>,
}

impl Default for Picks {
    fn default() -> Self {
        let far = Remote {
            name: String::new(),
            host: String::new(),
            preset: Preset::Claude,
            command: command_of(Preset::Claude).to_owned(),
            folder: String::new(),
        };
        Self { place: Place::Here, far, given: BTreeMap::new() }
    }
}

/// The one value all windows share.
#[derive(Default)]
struct Shared {
    picks: Picks,
    /// The folder on this PC that the person typed, by project; an empty one is the project's own.
    folders: Vec<(Project, String)>,
    /// The starts asked for outside of their tiles.
    #[cfg(not(target_arch = "wasm32"))]
    wants: Vec<(TileId, Choice)>,
    /// How often this PC's file of the agents changed, for a panel to look again.
    #[cfg(not(target_arch = "wasm32"))]
    changes: u64,
}

impl Shared {
    fn folder(&self, project: &Project) -> Option<&String> {
        self.folders.iter().find(|(of, _)| of == project).map(|(_, folder)| folder)
    }

    fn set_folder(&mut self, project: &Project, folder: &str) {
        self.folders.retain(|(of, _)| of != project);
        if self.folders.len() >= FOLDERS_MAX {
            self.folders.remove(0);
        }
        self.folders.push((project.clone(), folder.to_owned()));
    }
}

/// Asks the tile `tile` to start `choice` once it is drawn, with what is set then.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn want(ctx: &egui::Context, tile: TileId, choice: Choice) {
    Across::of(ctx).change(|shared: &mut Shared| {
        shared.wants.retain(|(of, _)| *of != tile);
        if shared.wants.len() >= WANTS_MAX {
            shared.wants.remove(0);
        }
        shared.wants.push((tile, choice));
    });
}

/// A browser starts no program, and its panel asks for none.
#[cfg(target_arch = "wasm32")]
pub(super) fn want(_ctx: &egui::Context, _tile: TileId, _choice: Choice) {}

/// The start asked for in `tile`, which is drawn now; given once.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn wanted(ctx: &egui::Context, tile: TileId) -> Option<Choice> {
    Across::of(ctx).show(ctx, |shared: &mut Shared| {
        let at = shared.wants.iter().position(|(of, _)| *of == tile)?;
        Some(shared.wants.remove(at).1)
    })
}

/// How often this PC's file of the agents changed, for the window of `ctx`, which is drawn again at the next change.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn changes(ctx: &egui::Context) -> u64 {
    Across::of(ctx).show(ctx, |shared: &mut Shared| shared.changes)
}

/// This PC's file of the agents changed.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn changed(ctx: &egui::Context) {
    Across::of(ctx).change(|shared: &mut Shared| shared.changes = shared.changes.wrapping_add(1));
}

/// Holds `folder`, which this PC keeps for `project`, unless one was typed since.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn offer_folder(ctx: &egui::Context, project: &Project, folder: &Path) {
    let across = Across::of(ctx);
    if across.with(|shared: &mut Shared| shared.folder(project).is_none()) {
        across.change(|shared: &mut Shared| shared.set_folder(project, &folder.display().to_string()));
    }
}

/// Fills in `remote`, which a tile ran last, while no window has another PC in its fields.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn offer_far(ctx: &egui::Context, remote: &Remote) {
    let across = Across::of(ctx);
    if across.with(|shared: &mut Shared| shared.picks.far.host.trim().is_empty()) {
        across.change(|shared: &mut Shared| shared.picks.far = remote.clone());
    }
}

impl StartPage {
    /// Takes over what is set; the folder too for a page of `project`, and not for that of a tile with a folder of its own.
    pub(crate) fn pull(&mut self, ctx: &egui::Context, project: Option<&Project>) {
        Across::of(ctx).show(ctx, |shared: &mut Shared| {
            self.picks.clone_from(&shared.picks);
            self.project = project.cloned();
            let Some(project) = project else { return };
            let own = project.folder.as_ref().map(|folder| folder.display().to_string());
            (self.folder, self.from) = match shared.folder(project) {
                Some(typed) => (typed.clone(), From::Person),
                None => (own.unwrap_or_default(), From::Project),
            };
        });
    }

    /// Runs `draw` on what is set, and holds for all windows what the person changed there; `project` as in [Self::pull].
    pub(crate) fn on_shared<R>(&mut self, ctx: &egui::Context, project: Option<&Project>, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.pull(ctx, project);
        let (picks, folder) = (self.picks.clone(), self.folder.clone());
        let answer = draw(self);
        let project = project.filter(|_| self.folder != folder);
        if project.is_some() || self.picks != picks {
            Across::of(ctx).change(|shared: &mut Shared| {
                shared.picks.clone_from(&self.picks);
                if let Some(project) = project {
                    shared.set_folder(project, &self.folder);
                }
            });
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::{Project, StartPage};
    use sw_across::Across;
    use sw_api::sw_api_types::SessionId;

    const BENCH: Project = Project { session: SessionId(1), file: None, folder: None };
    const OTHER: Project = Project { session: SessionId(2), ..BENCH };

    /// The folder a new page of `project` shows.
    fn shown(ctx: &egui::Context, project: &Project) -> String {
        let mut page = StartPage::default();
        page.pull(ctx, Some(project));
        page.folder
    }

    #[test]
    fn what_one_page_sets_the_pages_of_the_project_show_in_every_window() {
        let across = Across::default();
        let (one, other) = (egui::Context::default(), egui::Context::default());
        let _joined = (across.join(&one), across.join(&other));
        let mut page = StartPage::default();
        page.on_shared(&one, Some(&BENCH), |page| {
            page.folder = "/work".to_owned();
            page.picks.far.host = "build".to_owned();
        });
        assert_eq!(shown(&other, &BENCH), "/work");
        assert_eq!(shown(&other, &OTHER), "", "another project has its own folder");
        let mut there = StartPage::default();
        there.pull(&other, Some(&OTHER));
        assert_eq!(there.picks.far.host, "build", "a PC is no project's");
    }

    #[test]
    fn a_project_saved_since_shows_its_new_folder_and_a_typed_one_stays() {
        let ctx = egui::Context::default();
        let project = |folder: &str| Project { folder: Some(folder.into()), ..BENCH };
        assert_eq!(shown(&ctx, &project("/projects")), "/projects");
        assert_eq!(shown(&ctx, &project("/bench")), "/bench", "nothing holds the first one as if it was typed");
        super::offer_folder(&ctx, &project("/bench"), "/work".as_ref());
        assert_eq!(shown(&ctx, &project("/bench")), "/work");
        StartPage::default().on_shared(&ctx, Some(&project("/bench")), |page| page.folder.clear());
        super::offer_folder(&ctx, &project("/bench"), "/work".as_ref());
        assert_eq!(shown(&ctx, &project("/bench")), "", "emptied by the person");
    }

    #[test]
    fn a_tile_with_a_folder_of_its_own_neither_takes_nor_gives_one() {
        let ctx = egui::Context::default();
        StartPage::default().on_shared(&ctx, Some(&BENCH), |page| page.folder = "/work".to_owned());
        let mut own = StartPage { folder: "/own".to_owned(), ..StartPage::default() };
        own.on_shared(&ctx, None, |page| page.folder.push_str("/deeper"));
        assert_eq!((own.folder.as_str(), shown(&ctx, &BENCH).as_str()), ("/own/deeper", "/work"));
    }
}
