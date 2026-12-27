//! What the person set for the next start, held once for the start pages and the panels of all windows (AI-38).

use super::folder::From;
#[cfg(not(target_arch = "wasm32"))]
use super::looked::Look;
use super::looked::Looks;
use super::{Choice, StartPage};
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

/// Another PC that the cards start programs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pc {
    /// It as `ssh` takes it: a name of its settings, or `user@host`.
    pub(super) host: String,
    /// The folder there; empty for the home folder.
    pub(super) folder: String,
}

impl Pc {
    /// Its name in the name of an agent: `build-1` of `ann@build-1.example.org`.
    pub(super) fn short(&self) -> String {
        sw_agent::short_host(&self.host)
    }
}

/// What is set for every project alike.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Picks {
    /// The PC the cards start programs on; `None` for this one. The app starts with this one.
    pub(super) pc: Option<Pc>,
    /// The agent on another PC that starts next, as the fields of the form have it.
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
            command: Remote::own_command(Preset::Claude).to_owned(),
            folder: String::new(),
        };
        Self { pc: None, far, given: BTreeMap::new() }
    }
}

/// The one value all windows share.
#[derive(Default)]
struct Shared {
    picks: Picks,
    /// What the app found on other PCs.
    looks: Looks,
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

/// Notes that a look at the PC `host` begins, for all windows; whether it may ([Looks::begin]).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn begin_look(ctx: &egui::Context, host: &str) -> bool {
    let across = Across::of(ctx);
    // asked in each frame: only one that begins wakes the windows
    across.with(|shared: &mut Shared| shared.looks.begin(host)) && across.change(|_: &mut Shared| true)
}

/// The look at the PC `host` is over and found `look`.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn end_look(across: &Across, host: &str, look: Look) {
    across.change(|shared: &mut Shared| shared.looks.keep(host, look));
}

/// Lets the PC `host` be looked at once more.
pub(super) fn look_again(ctx: &egui::Context, host: &str) {
    Across::of(ctx).change(|shared: &mut Shared| shared.looks.forget(host));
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
            self.there = self.picks.pc.as_ref().and_then(|pc| shared.looks.of(&pc.host)).cloned();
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
    use super::super::looked::Look;
    use super::{Pc, Project, StartPage};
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
    fn what_a_look_found_shows_in_every_window_until_the_person_looks_again() {
        let across = Across::default();
        let (one, other) = (egui::Context::default(), egui::Context::default());
        let _joined = (across.join(&one), across.join(&other));
        let there = |ctx: &egui::Context| {
            let mut page = StartPage::default();
            page.pull(ctx, None);
            page.there
        };
        StartPage::default().on_shared(&one, None, |page| {
            page.picks.pc = Some(Pc { host: "build".to_owned(), folder: String::new() });
        });
        assert_eq!(there(&other), None);
        assert!(super::begin_look(&one, "build") && !super::begin_look(&other, "build"));
        assert_eq!(there(&other), Some(Look::Runs));
        super::end_look(&across, "build", Look::Asks);
        assert_eq!(there(&one), Some(Look::Asks));
        super::look_again(&other, "build");
        assert_eq!(there(&one), None);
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
