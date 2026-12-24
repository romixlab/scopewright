//! The left panel that starts an agent in a tile (AI-38): a button per program, the last conversation, where it runs, its
//! folder, and the way to the start page. It draws a [StartPage] of its own in short, and starts nothing itself: the tile it
//! asks for does.

use super::remote::{command_of, line_of};
use super::shared::{self, Project};
use super::{Choice, Last, Place, StartPage, field};
use crate::widget::{AgentWidget, is_start_page, tile_of};
use egui::{ComboBox, Ui};
use sw_agent::{KeptHere, Preset, Remote, TileId};
use sw_commands::Commands;
use sw_panels::Api;
use ve_theme::{ActionButton, Tip, UiExt as _};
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
    /// What the last look was for: the project, and the state of this PC's file.
    #[cfg(not(target_arch = "wasm32"))]
    looked: Option<(Project, u64)>,
    /// The frame it was drawn in last.
    #[cfg(not(target_arch = "wasm32"))]
    drawn: u64,
}

impl StartPanel {
    /// The panel of the window whose connection is `commands`, its work done through `api`.
    pub fn new(commands: Commands, api: Api) -> Self {
        Self {
            commands,
            api,
            page: StartPage::default(),
            #[cfg(not(target_arch = "wasm32"))]
            looked: None,
            #[cfg(not(target_arch = "wasm32"))]
            drawn: 0,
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
        let page = &mut self.page;
        page.on_shared(&ctx, Some(&project), |page| scroll.show(ui, |ui| page.panel(ui, last.as_ref())).inner)
    }

    /// Looks at this PC once the panel opens, shows another project, or this PC's file changed; takes in what was found.
    #[cfg(not(target_arch = "wasm32"))]
    fn look(&mut self, ctx: &egui::Context, project: &Project) {
        let frame = ctx.cumulative_frame_nr();
        let is_opened = frame > self.drawn.saturating_add(1);
        self.drawn = frame;
        let changes = shared::changes(ctx);
        let is_same = |(of, seen): &(Project, u64)| of == project && *seen == changes;
        if is_opened || !self.looked.as_ref().is_some_and(is_same) {
            if self.looked.as_ref().is_some_and(|(of, _)| of != project) {
                self.page.folder.clear();
            }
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
    fn last(&self, (session, _): &Project) -> Option<&Last> {
        let agents = self.commands.agents();
        let running = agents.seats();
        let is_free = |last: &&Last| {
            running.iter().all(|seat| seat.tile != last.tile) && agents.session_of(last.tile).is_none_or(|of| of == *session)
        };
        self.page.known.lasts.iter().find(is_free)
    }
}

/// `kept` in a few words: "Claude in scopewright".
fn words(kept: &KeptHere) -> String {
    let name = kept.preset.map_or("", Preset::name);
    match (&kept.remote, &kept.folder) {
        (Some(remote), _) => format!("{name} on {}", remote.short_host()),
        (None, Some(folder)) => {
            let folder = folder.file_name().map_or_else(|| folder.display(), |name| std::path::Path::new(name).display());
            format!("{name} in {folder}")
        }
        (None, None) => name.to_owned(),
    }
}

/// `kept` with its whole folder.
fn whole(kept: &KeptHere) -> String {
    let folder = || kept.folder.as_ref().map(|folder| format!("It runs in {}", folder.display()));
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
    /// Draws the panel, with the `last` start to go on with.
    fn panel(&mut self, ui: &mut Ui, last: Option<&Last>) -> Option<StartAsk> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            for preset in PRESETS {
                let start = ActionButton::new(preset.name(), "Opens a tile and starts it there");
                if ui.add(start.disabled_because(self.off_picked(preset))).clicked() {
                    asked = self.start(preset);
                }
            }
        });
        asked = self.last_ui(ui, last).or(asked);
        let gap = ve_theme::Tokens::of_ui(ui).space.m;
        ui.add_space(gap);
        self.place_ui(ui);
        if self.picks.place == Place::Here {
            self.folder_ui(ui);
        } else {
            self.far_folder_ui(ui);
        }
        ui.add_space(gap);
        let all = ActionButton::new(
            "All settings",
            "Opens the start page in a tile: where each program lies, a command of your own, and agents on other PCs",
        );
        if ui.add(all).clicked() {
            asked = Some(StartAsk(What::Settings));
        }
        self.notices(ui);
        asked
    }

    /// Why nothing goes on with `last`.
    fn off_last(&self, last: Option<&Last>) -> Option<&str> {
        match (last, last.and_then(|last| last.kept.preset)) {
            _ if self.build.0.is_some() => self.build.0,
            (Some(Last { kept: KeptHere { remote: Some(_), .. }, .. }), _) => self.far_off(),
            (Some(_), Some(preset)) => self.off(preset),
            _ if !self.is_known => Some("The app still looks at this PC"),
            _ => Some("No agent that ended on this PC has a conversation to go on with"),
        }
    }

    /// Why the PC cannot be picked, with this number of `others` known.
    fn off_place(&self, others: usize) -> Option<&'static str> {
        let is_alone = self.picks.place == Place::Here && others == 0;
        let none = "No agent was started on another PC yet: All settings has the fields for one";
        self.build.0.or(is_alone.then_some(none))
    }

    /// Draws the button that goes on with `last`, and what that is.
    fn last_ui(&self, ui: &mut Ui, last: Option<&Last>) -> Option<StartAsk> {
        let does = "Opens the tile it ran in and goes on with its conversation";
        let is_clicked = ui
            .add(ActionButton::new("Go on with the last one", does).disabled_because(self.off_last(last)))
            .clicked();
        let text = last.map_or_else(|| "No last one".to_owned(), |last| words(&last.kept));
        let about = last.map_or_else(|| "The agent started last on this PC shows here once it ended".to_owned(), |last| whole(&last.kept));
        let muted = ve_theme::Tokens::of_ui(ui).colors.text_muted;
        let line = ui.add(egui::Label::new(egui::RichText::new(text).color(muted)).truncate());
        Tip::new("The last one").text(about).show(line);
        let choice = Choice { preset: last?.kept.preset?, resumes: true, place: Place::Same };
        is_clicked.then_some(StartAsk(What::Start(last?.tile, choice)))
    }

    /// Why `preset` cannot start where the panel starts agents.
    fn off_picked(&self, preset: Preset) -> Option<&str> {
        if self.picks.place == Place::Here {
            return self.off(preset);
        }
        if !matches!(preset, Preset::Claude | Preset::Codex) && self.build.0.is_none() {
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

    /// Draws where an agent runs: this PC, or one where an agent was started before.
    fn place_ui(&mut self, ui: &mut Ui) {
        const HERE: &str = "This PC";
        let mut known: Vec<&Remote> = Vec::new();
        for remote in self.known.remotes.iter().rev() {
            if known.iter().all(|other| other.host != remote.host) {
                known.push(remote);
            }
        }
        let is_here = self.picks.place == Place::Here;
        let off = self.off_place(known.len());
        let label = ui.muted_label("Runs on").id;
        let picks = &mut self.picks;
        let shown = if is_here { HERE } else { picks.far.host.trim() }.to_owned();
        let width = ui.available_width();
        let choice = ui.add_enabled_ui(off.is_none(), |ui| {
            let choice = ComboBox::from_id_salt("sw_agent_ui-place").selected_text(shown).width(width).truncate();
            choice.show_ui(ui, |ui| {
                if ui.selectable_label(is_here, HERE).clicked() {
                    picks.place = Place::Here;
                }
                for remote in known {
                    let is_it = !is_here && picks.far.host == remote.host;
                    if ui.selectable_label(is_it, remote.host.trim()).clicked() && !is_it {
                        picks.far = remote.clone();
                        picks.place = Place::There;
                    }
                }
            })
        });
        let choice = choice.inner.response.labelled_by(label);
        Tip::new("Runs on")
            .text("The PC the agent runs on: this one, or one where you started an agent before. It works on this project either way")
            .off_because(off)
            .show(choice);
    }

    /// Draws the folder on the other PC.
    pub(super) fn far_folder_ui(&mut self, ui: &mut Ui) {
        let tip = "The folder on that PC the command starts in; ~ is your home folder there";
        field(ui, &mut self.picks.far.folder, ("Folder there", "Your home folder there", tip));
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, StartPage, words};
    use crate::start::{Build, WEB};
    use sw_agent::{KeptHere, Preset, Remote};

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
    fn a_program_that_is_missing_says_so_and_so_does_a_panel_without_a_last_one() {
        let mut page = StartPage { is_known: true, ..StartPage::default() };
        let missing = sw_agent::NotFound { program: "codex".to_owned(), searched: Vec::new() };
        page.known.programs = vec![(Preset::Claude, Ok("/usr/bin/claude".into())), (Preset::Codex, Err(missing))];
        assert_eq!(page.off_picked(Preset::Claude), None);
        assert!(page.off_picked(Preset::Codex).expect("no program").contains("not found"));
        assert!(page.off_last(None).expect("none").contains("No agent that ended"));
        assert!(page.off_place(0).expect("no other PC").contains("All settings"));
        assert_eq!(page.off_place(1), None);
    }

    #[test]
    fn in_a_browser_every_start_says_that_programs_run_in_the_installed_app() {
        let mut page = StartPage { build: Build(Some(WEB)), ..StartPage::default() };
        for place in [Place::Here, Place::There] {
            page.picks.place = place;
            assert!(super::PRESETS.iter().all(|preset| page.off_picked(*preset) == Some(WEB)), "{place:?}");
        }
        assert_eq!((page.off_last(None), page.off_place(1)), (Some(WEB), Some(WEB)));
    }

    #[test]
    fn the_last_one_is_named_by_its_folder_or_its_pc() {
        let here = KeptHere {
            preset: Some(Preset::Claude),
            folder: Some("/home/ann/bench".into()),
            ..KeptHere::default()
        };
        assert_eq!(words(&here), "Claude in bench");
        let there = KeptHere {
            remote: Some(on("ann@build.example.org", Preset::Claude, "claude")),
            ..here
        };
        assert_eq!(words(&there), "Claude on build");
    }
}
