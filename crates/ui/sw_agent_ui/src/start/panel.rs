//! The left panel that starts an agent in a tile (AI-38): a card for the last conversation, a tile per program, a line with the
//! folder and the PC, and the way to the start page. It draws a [StartPage] of its own in short, and starts nothing itself: the tile it
//! asks for does.

use super::cards::{self, GoOn, State, Tile};
use super::remote::{command_of, line_of};
use super::shared::{self, Project};
use super::{Choice, Last, Place, StartPage};
use crate::widget::{AgentWidget, is_start_page, tile_of};
use egui::{Align, Layout, Ui};
use sw_agent::{KeptHere, Preset, Remote, TileId};
use sw_commands::Commands;
use sw_panels::Api;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tokens, UiExt as _};
use ve_widget::Widget;

/// The programs the panel starts; the start page also has a typed command.
const PRESETS: [Preset; 4] = [Preset::Claude, Preset::Codex, Preset::Gemini, Preset::Shell];

/// What the person asked for in the panel. The window opens the tile for it: [Self::is] tells one that is open, and
/// [Self::widget] makes a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartAsk(What);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    /// A program in this tile.
    Start(TileId, Choice),
    /// The start page.
    Settings,
}

impl StartAsk {
    /// Whether `widget` is the tile asked for.
    pub fn is(&self, widget: &dyn Widget) -> bool {
        match self.0 {
            What::Start(tile, _) => tile_of(widget) == Some(tile),
            What::Settings => is_start_page(widget),
        }
    }

    /// A new tile for it.
    pub fn widget(&self) -> Box<dyn Widget> {
        match self.0 {
            What::Start(tile, _) => Box::new(AgentWidget::of(tile)),
            What::Settings => Box::<AgentWidget>::default(),
        }
    }

    /// Lets the tile start its program once it is drawn, in whichever window of the app that `ctx` draws one of.
    pub fn send(&self, ctx: &egui::Context) {
        if let What::Start(tile, choice) = self.0 {
            shared::want(ctx, tile, choice);
        }
    }
}

/// The panel.
pub struct StartPanel {
    commands: Commands,
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a browser looks for no program"))]
    api: Api,
    page: StartPage,
    /// The person has the fields of the folder and the PC open.
    is_place_open: bool,
    /// What the last look was for: the project, and the state of this PC's file.
    #[cfg(not(target_arch = "wasm32"))]
    looked: Option<(Project, u64)>,
    /// The frame it was drawn in last.
    #[cfg(not(target_arch = "wasm32"))]
    drawn: u64,
    /// The window had the keyboard then.
    #[cfg(not(target_arch = "wasm32"))]
    was_focused: bool,
}

/// What the panel shows of the moment.
#[derive(Default)]
pub(super) struct Now<'a> {
    /// The start to go on with.
    pub(super) last: Option<&'a Last>,
    /// The programs that start now in the project.
    pub(super) starts: &'a [Preset],
}

impl StartPanel {
    /// The panel of the window whose connection is `commands`, its work done through `api`.
    pub fn new(commands: Commands, api: Api) -> Self {
        Self {
            commands,
            api,
            page: StartPage::default(),
            is_place_open: false,
            #[cfg(not(target_arch = "wasm32"))]
            looked: None,
            #[cfg(not(target_arch = "wasm32"))]
            drawn: 0,
            #[cfg(not(target_arch = "wasm32"))]
            was_focused: false,
        }
    }

    /// Draws the panel; what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) -> Option<StartAsk> {
        let project = shared::project(&self.commands);
        #[cfg(not(target_arch = "wasm32"))]
        self.look(ui.ctx(), &project);
        let last = self.last(&project).cloned();
        let ctx = ui.ctx().clone();
        let scroll = egui::ScrollArea::vertical().auto_shrink(false);
        #[cfg(not(target_arch = "wasm32"))]
        let starts = super::native::starts(project.session);
        #[cfg(target_arch = "wasm32")]
        let starts: [Preset; 0] = [];
        let now = Now { last: last.as_ref(), starts: &starts };
        let (page, is_open) = (&mut self.page, &mut self.is_place_open);
        page.on_shared(&ctx, Some(&project), |page| scroll.show(ui, |ui| page.panel(ui, &now, is_open)).inner)
    }

    /// Looks at this PC once the panel opens, shows another project, or this PC's file changed, and as the person comes back
    /// to the window, who may have installed a program that is missing; takes in what was found.
    #[cfg(not(target_arch = "wasm32"))]
    fn look(&mut self, ctx: &egui::Context, project: &Project) {
        let frame = ctx.cumulative_frame_nr();
        let is_opened = frame > self.drawn.saturating_add(1);
        self.drawn = frame;
        let changes = shared::changes(ctx);
        let is_same = |(of, seen): &(Project, u64)| of == project && *seen == changes;
        let is_focused = ctx.input(|input| input.focused);
        let is_back = is_focused && !core::mem::replace(&mut self.was_focused, is_focused);
        let is_missing = |page: &StartPage| page.known.programs.iter().any(|(_, found)| found.is_err());
        if is_opened || (is_back && is_missing(&self.page)) || !self.looked.as_ref().is_some_and(is_same) {
            // what it knew holds until the answer comes: no button goes off meanwhile
            let was_known = self.page.is_known;
            self.page.look((&self.commands, &self.api), None);
            self.page.is_known = was_known;
            self.looked = Some((project.clone(), changes));
        }
        // the panel starts nothing itself, so no program comes of it
        let _none = self.page.poll(ctx);
    }

    /// The last start with a conversation to go on with that neither runs nor has its text in a tile of another project.
    fn last(&self, project: &Project) -> Option<&Last> {
        let agents = self.commands.agents();
        let running = agents.seats();
        let is_free = |last: &&Last| {
            running.iter().all(|seat| seat.tile != last.tile) && agents.session_of(last.tile).is_none_or(|of| of == project.session)
        };
        self.page.known.lasts.iter().find(is_free)
    }
}

/// Where `kept` ran, short: its folder's name, or "on build".
fn place_of(kept: &KeptHere) -> String {
    match (&kept.remote, &kept.folder) {
        (Some(remote), _) => format!("on {}", remote.short_host()),
        (None, Some(folder)) => {
            let name = folder.file_name().map_or(folder.as_path(), std::path::Path::new);
            name.display().to_string()
        }
        (None, None) => String::new(),
    }
}

/// `kept` with its whole folder.
fn whole(kept: &KeptHere) -> String {
    let folder = || Some(format!("{} in {}", kept.preset?.name(), kept.folder.as_ref()?.display()));
    kept.remote.as_ref().map(line_of).or_else(folder).unwrap_or_default()
}

/// A tile for a new program.
#[cfg(not(target_arch = "wasm32"))]
fn new_tile() -> Result<TileId, String> {
    TileId::random().map_err(|error| format!("The system gives no random number: {error}"))
}

/// A browser starts no program, so it has no tile for one.
#[cfg(target_arch = "wasm32")]
fn new_tile() -> Result<TileId, String> {
    Err(super::WEB.to_owned())
}

impl StartPage {
    /// Draws the panel as things stand `now`; `is_open` tells whether the fields of the folder and the PC are open.
    pub(super) fn panel(&mut self, ui: &mut Ui, now: &Now<'_>, is_open: &mut bool) -> Option<StartAsk> {
        let gap = Tokens::of_ui(ui).space.m;
        let mut asked = self.last_ui(ui, now.last);
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.muted_label("Start a new one");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let does = "Opens the start page in a tile: where each program lies, a command of your own, and agents on other PCs";
                if ui.add(ActionButton::icon(ph::GEAR_SIX, "All settings", does)).clicked() {
                    asked = Some(StartAsk(What::Settings));
                }
            });
        });
        let does = format!("Opens a tile and starts it there, in {}", self.whole_place());
        let tile = |preset| Tile {
            preset,
            state: self.state(preset, now.starts),
            off: self.off_picked(preset),
            does: &does,
        };
        if let Some(preset) = cards::tiles(ui, &PRESETS.map(tile)) {
            asked = self.start(preset);
        }
        ui.add_space(gap);
        self.place_ui(ui, is_open);
        self.notices(ui);
        asked
    }

    /// Why nothing goes on with `last`.
    fn off_last(&self, last: &Last) -> Option<&str> {
        if last.kept.remote.is_some() {
            return self.far_off();
        }
        self.build.0.or_else(|| self.off(last.kept.preset?))
    }

    /// Draws the card that goes on with `last`, or what will stand there.
    fn last_ui(&self, ui: &mut Ui, last: Option<&Last>) -> Option<StartAsk> {
        let Some((last, preset)) = last.and_then(|last| Some((last, last.kept.preset?))) else {
            ui.muted_label("The agent used last shows here once it ended.");
            return None;
        };
        let card = GoOn {
            preset,
            place: &place_of(&last.kept),
            whole: &whole(&last.kept),
            off: self.off_last(last),
        };
        let choice = Choice { preset, resumes: true, place: Place::Same };
        card.ui(ui).then_some(StartAsk(What::Start(last.tile, choice)))
    }

    /// What the tile of `preset` says, while a program of each of `starts` starts.
    fn state(&self, preset: Preset, starts: &[Preset]) -> State {
        let is_missing = matches!(self.found(preset), Some(Err(_)));
        match (self.picks.place, preset.install_page()) {
            _ if self.build.0.is_some() => State::Plain,
            _ if starts.contains(&preset) => State::Starting,
            (Place::There, _) if runs_there(preset) => State::There,
            (Place::There, _) => State::HereOnly,
            (Place::Here | Place::Same, Some(page)) if is_missing => State::Missing(page),
            (Place::Here | Place::Same, _) => State::Plain,
        }
    }

    /// Why `preset` cannot start where the panel starts agents.
    fn off_picked(&self, preset: Preset) -> Option<&str> {
        if self.build.0.is_some() {
            return self.build.0;
        }
        if self.picks.place == Place::Here {
            let missing = "Its program was not found on this PC. Get it tells how to install it; All settings tells where the app looked";
            return self.off(preset).map(|off| if self.state(preset, &[]) == State::Plain { off } else { missing });
        }
        if !runs_there(preset) {
            return Some("On another PC the app starts Claude, Codex, or a command you type under All settings");
        }
        self.far_off().or_else(|| self.far_of(preset).check().err().map(sw_agent::RemoteError::text))
    }

    /// `preset` on the picked PC: as it was started there last, else by its own command, in the folder set.
    fn far_of(&self, preset: Preset) -> Remote {
        let draft = &self.picks.far;
        let is_it = |remote: &&Remote| remote.preset == preset && remote.host == draft.host;
        let new = || Remote {
            name: String::new(),
            preset,
            command: command_of(preset).to_owned(),
            ..draft.clone()
        };
        let known = || self.known.remotes.iter().rev().find(is_it).cloned();
        let remote = Some(draft).filter(is_it).cloned().or_else(known).unwrap_or_else(new);
        Remote { folder: draft.folder.clone(), ..remote }
    }

    /// Asks for `preset` in a new tile, where the panel starts agents.
    fn start(&mut self, preset: Preset) -> Option<StartAsk> {
        let place = self.picks.place;
        if place == Place::There {
            self.picks.far = self.far_of(preset);
        }
        match new_tile() {
            Ok(tile) => Some(StartAsk(What::Start(tile, Choice { preset, resumes: false, place }))),
            Err(why) => {
                self.failed = Some(why);
                None
            }
        }
    }
}

/// Whether the panel starts `preset` on another PC.
const fn runs_there(preset: Preset) -> bool {
    matches!(preset, Preset::Claude | Preset::Codex)
}

#[cfg(test)]
mod tests {
    use super::{Last, Place, Preset, StartPage, State, place_of, whole};
    use crate::start::{Build, WEB};
    use sw_agent::{KeptHere, Remote, TileId};

    fn on(host: &str, preset: Preset, command: &str) -> Remote {
        Remote {
            name: format!("{command} on {host}"),
            host: host.to_owned(),
            preset,
            command: command.to_owned(),
            folder: "~/old".to_owned(),
        }
    }

    #[test]
    fn an_agent_starts_on_the_picked_pc_as_it_did_before_in_the_folder_set() {
        let mut page = StartPage { is_known: true, ..StartPage::default() };
        page.known.remotes = vec![on("build", Preset::Codex, "~/bin/codex"), on("lab", Preset::Codex, "codex")];
        page.picks.place = Place::There;
        page.picks.far = Remote {
            folder: "~/new".to_owned(),
            ..on("build", Preset::Other, "aider")
        };
        let codex = page.far_of(Preset::Codex);
        assert_eq!((codex.command.as_str(), codex.folder.as_str()), ("~/bin/codex", "~/new"));
        let claude = page.far_of(Preset::Claude);
        assert_eq!((claude.host.as_str(), claude.command.as_str(), claude.name.as_str()), ("build", "claude", ""));
        assert_eq!(page.off_picked(Preset::Codex), None);
        assert!(page.off_picked(Preset::Shell).expect("no shell there").contains("All settings"));
    }

    #[test]
    fn a_program_that_is_missing_says_how_to_get_it_and_one_that_starts_says_so() {
        let mut page = StartPage { is_known: true, ..StartPage::default() };
        let missing = sw_agent::NotFound { program: "codex".to_owned(), searched: Vec::new() };
        page.known.programs = vec![(Preset::Claude, Ok("/usr/bin/claude".into())), (Preset::Codex, Err(missing))];
        assert_eq!(page.off_picked(Preset::Claude), None);
        assert!(page.off_picked(Preset::Codex).expect("no program").contains("Get it"));
        assert!(matches!(page.state(Preset::Codex, &[]), State::Missing(page) if page.starts_with("https://")));
        assert_eq!(page.state(Preset::Claude, &[]), State::Plain);
        assert_eq!(page.state(Preset::Claude, &[Preset::Claude]), State::Starting);
        page.picks.place = Place::There;
        assert_eq!(page.state(Preset::Codex, &[]), State::There, "what is missing here may be there");
        assert_eq!(page.state(Preset::Shell, &[]), State::HereOnly);
    }

    #[test]
    fn in_a_browser_every_start_says_that_programs_run_in_the_installed_app() {
        let mut page = StartPage { build: Build(Some(WEB)), ..StartPage::default() };
        for place in [Place::Here, Place::There] {
            page.picks.place = place;
            assert!(super::PRESETS.iter().all(|preset| page.off_picked(*preset) == Some(WEB)), "{place:?}");
        }
        let kept = KeptHere { preset: Some(Preset::Claude), ..KeptHere::default() };
        assert_eq!(page.off_last(&Last { tile: TileId(1), kept }), Some(WEB));
    }

    #[test]
    fn the_last_one_is_named_by_its_folder_or_its_pc() {
        let here = KeptHere {
            preset: Some(Preset::Claude),
            folder: Some("/home/ann/bench".into()),
            ..KeptHere::default()
        };
        assert_eq!((place_of(&here), whole(&here)), ("bench".to_owned(), "Claude in /home/ann/bench".to_owned()));
        let there = KeptHere {
            remote: Some(on("ann@build.example.org", Preset::Claude, "claude")),
            ..here
        };
        assert_eq!(place_of(&there), "on build");
    }
}
