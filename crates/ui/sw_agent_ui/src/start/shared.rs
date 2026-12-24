//! What the person set for the next start, held once for the start pages and the panels of all windows (AI-38).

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

/// A project as the folder of its starts is held for: its session, and the folder of its file.
pub(super) type Project = (SessionId, Option<PathBuf>);

/// The project the window of `commands` shows.
pub(crate) fn project(commands: &Commands) -> Project {
    let session = commands.focused();
    (session, folder_of(commands, session))
}

/// The folder of the project of `session`; `None` for a project without a file.
pub(super) fn folder_of(commands: &Commands, session: SessionId) -> Option<PathBuf> {
    let file = commands.session_info(session)?.path?;
    PathBuf::from(file.0.into_inner()).parent().map(Path::to_owned)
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
    /// The folder on this PC, by project.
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
            let Some(project) = project else { return };
            match shared.folder(project) {
                Some(folder) => self.folder.clone_from(folder),
                // the first that knows the project's folder sets it for all
                None if !self.folder.trim().is_empty() => shared.set_folder(project, &self.folder),
                None => {}
            }
        });
    }

    /// Runs `draw` on what is set, and holds for all windows what the person changed there; `project` as in [Self::pull].
    pub(super) fn on_shared<R>(&mut self, ctx: &egui::Context, project: Option<&Project>, draw: impl FnOnce(&mut Self) -> R) -> R {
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

    const BENCH: Project = (SessionId(1), None);
    const OTHER: Project = (SessionId(2), None);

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
    fn a_tile_with_a_folder_of_its_own_neither_takes_nor_gives_one() {
        let ctx = egui::Context::default();
        StartPage::default().on_shared(&ctx, Some(&BENCH), |page| page.folder = "/work".to_owned());
        let mut own = StartPage { folder: "/own".to_owned(), ..StartPage::default() };
        own.on_shared(&ctx, None, |page| page.folder.push_str("/deeper"));
        assert_eq!((own.folder.as_str(), shown(&ctx, &BENCH).as_str()), ("/own/deeper", "/work"));
    }
}
