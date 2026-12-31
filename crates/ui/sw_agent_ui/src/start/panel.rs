//! The left panel that starts an agent in a tile (AI-38): the PC it runs on, a card for the last conversation, a tile per
//! program, a line with the folder and the PC, and the way to the start page. It draws a [StartPage] of its own in short, and
//! starts nothing itself: the tile it asks for does.

use super::cards::{self, GoOn, State, Tile};
use super::remote::line_of;
#[cfg(not(target_arch = "wasm32"))]
use super::shared::Project;
use super::shared::{self, Pc};
use super::{Choice, Last, Place, StartPage};
use egui::{Align, Layout, Ui};
use sw_agent::{KeptHere, Preset, TileId};
use sw_commands::Commands;
use sw_panels::Api;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tokens, UiExt as _};

/// The programs the panel starts; the start page also has a typed command.
const PRESETS: [Preset; 4] = [Preset::Claude, Preset::Codex, Preset::Gemini, Preset::Shell];

/// What the person asked for in the panel. The window opens the tile for it: [Self::is] tells one that is open, and
/// [Self::widget] makes a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartAsk(pub(crate) What);

/// The kinds of tile the panel asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    /// A program in this tile.
    Start(TileId, Choice),
    /// The start page.
    Settings,
    /// The terminal tile, on its list of serial ports and the shell (UART-5).
    Terminal,
}

impl StartAsk {
    /// Lets the tile start its program once it is drawn, in whichever window of the app that `ctx` draws one of.
    pub fn send(&self, ctx: &egui::Context) {
        match self.0 {
            What::Start(tile, choice) => shared::want(ctx, tile, choice),
            What::Terminal => sw_panels::TerminalAsk::list().send(ctx),
            What::Settings => {}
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
        let last = self.last().cloned();
        let ctx = ui.ctx().clone();
        let scroll = egui::ScrollArea::vertical().auto_shrink(false);
        #[cfg(not(target_arch = "wasm32"))]
        let starts = super::native::starts();
        #[cfg(target_arch = "wasm32")]
        let starts: [Preset; 0] = [];
        let now = Now { last: last.as_ref(), starts: &starts };
        let (page, is_open) = (&mut self.page, &mut self.is_place_open);
        let asked = page.on_shared(&ctx, Some(&project), |page| scroll.show(ui, |ui| page.panel(ui, &now, is_open)).inner);
        #[cfg(not(target_arch = "wasm32"))]
        page.look_there((&self.commands, &self.api, &ctx));
        asked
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

    /// The last start with a conversation to go on with that neither runs nor has its text in a tile.
    fn last(&self) -> Option<&Last> {
        let agents = self.commands.agents();
        let is_free = |last: &&Last| agents.phase(last.tile).is_none();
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

sw_panels::inventory::submit!(sw_panels::ShellTile { spawn: new_shell });

/// A tile whose shell starts on this PC once it is drawn, for the terminal tile's list (UART-5).
fn new_shell(ctx: &egui::Context) -> Result<Box<dyn ve_widget::Widget>, String> {
    let ask = StartAsk(What::Start(new_tile()?, Choice { preset: Preset::Shell, resumes: false, place: Place::Here }));
    ask.send(ctx);
    Ok(ask.widget())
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
        self.pcs_ui(ui);
        ui.add_space(gap);
        let mut asked = self.last_ui(ui, now.last);
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.muted_label("Start a new one");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let does = "Opens the start page in a tile: where each program lies, a command of your own, and agents on other PCs";
                if ui.add(ActionButton::icon(ph::GEAR_SIX, "All settings", does)).clicked() {
                    asked = Some(StartAsk(What::Settings));
                }
                let does = "Opens a terminal: pick a serial port of this PC or of a device, or a shell";
                let missing = sw_panels::widget_kind(sw_panels::TERMINAL).is_none();
                let terminal = ActionButton::new("Terminal", does).disabled_because(missing.then_some("This build has no terminal tile"));
                if ui.add(terminal).clicked() {
                    asked = Some(StartAsk(What::Terminal));
                }
            });
        });
        let pc = self.picks.pc.as_ref().map(Pc::short);
        let tile = |preset| Tile {
            preset,
            state: self.state(preset, now.starts),
            pc: pc.as_deref(),
            off: self.off_picked(preset),
            does: self.does(preset),
        };
        let clicked = cards::tiles(ui, &PRESETS.map(tile));
        if let Some(preset) = clicked {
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
        match (&self.picks.pc, preset.install_page()) {
            _ if self.build.0.is_some() => State::Plain,
            _ if starts.contains(&preset) => State::Starting,
            (Some(pc), _) => self.state_there(pc, preset),
            (None, Some(page)) if is_missing => State::Missing(page),
            (None, _) => State::Plain,
        }
    }

    /// What a click on the tile of `preset` does.
    fn does(&self, preset: Preset) -> String {
        match &self.picks.pc {
            Some(pc) => self.does_there(pc, preset),
            None => format!("Opens a tile and starts it there, in {}", self.whole_place()),
        }
    }

    /// Why `preset` cannot start where the panel starts agents.
    fn off_picked(&self, preset: Preset) -> Option<&str> {
        if self.build.0.is_some() {
            return self.build.0;
        }
        if let Some(pc) = &self.picks.pc {
            return self.off_there(pc, preset);
        }
        let missing = "Its program was not found on this PC. Get it tells how to install it; All settings tells where the app looked";
        self.off(preset).map(|off| if self.state(preset, &[]) == State::Plain { off } else { missing })
    }

    /// Asks for `preset` in a new tile, where the panel starts agents.
    fn start(&mut self, preset: Preset) -> Option<StartAsk> {
        let place = self.place();
        if let Some(pc) = &self.picks.pc {
            self.picks.far = self.far_of(pc, preset);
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

#[cfg(test)]
mod tests {
    use super::{Last, Pc, Place, Preset, StartPage, State, place_of, whole};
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

    fn build() -> Pc {
        Pc { host: "build".to_owned(), folder: "~/new".to_owned() }
    }

    #[test]
    fn a_click_starts_the_program_on_the_picked_pc() {
        let mut page = StartPage { is_known: true, ..StartPage::default() };
        page.picks.pc = Some(build());
        for preset in super::PRESETS {
            let asked = page.start(preset).expect("a tile for it");
            assert!(matches!(asked.0, super::What::Start(_, choice) if choice.preset == preset && choice.place == Place::There));
            let far = &page.picks.far;
            assert_eq!((far.host.as_str(), far.preset, far.folder.as_str()), ("build", preset, "~/new"));
        }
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
        page.picks.pc = Some(build());
        assert_eq!(page.state(Preset::Codex, &[]), State::There, "what is missing here may be there");
        assert_eq!(page.state(Preset::Shell, &[]), State::There);
        assert_eq!(page.off_picked(Preset::Codex), None);
    }

    #[test]
    fn in_a_browser_every_start_says_that_programs_run_in_the_installed_app() {
        let mut page = StartPage { build: Build(Some(WEB)), ..StartPage::default() };
        for pc in [None, Some(build())] {
            page.picks.pc = pc;
            assert!(super::PRESETS.iter().all(|preset| page.off_picked(*preset) == Some(WEB)), "{:?}", page.place());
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
