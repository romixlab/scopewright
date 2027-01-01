//! The tile before its program runs: the presets, the folder, and the start (AI-26).
//!
//! What the person sets is held once for all pages and the panel that starts agents too: `start/shared.rs`, `start/panel.rs`.
//! The page only draws. What touches the disk or starts a program is a job of `start/native.rs`, off the UI's thread.

use crate::area::{Area, Outcome};
use crate::ended::Past;
use crate::sign::Sign;
use egui::{Ui, vec2};
use std::path::PathBuf;
use sw_agent::{Command, KeptHere, NotFound, Preset, Remote, TileId};
use ve_theme::loading::Spinner;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _, props};

mod cards;
mod folder;
mod looked;
#[cfg(test)]
mod looks;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod panel;
mod pcs;
mod place;
mod remote;
mod shared;
#[cfg(test)]
mod there;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{Begun, starting};
pub(crate) use panel::What;
pub use panel::{StartAsk, StartPanel};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use shared::wanted;
pub(crate) use shared::{Project, project};

/// Why nothing starts in a browser.
const WEB: &str = "Programs run in the installed app only";

/// Why this build starts nothing, as in a browser; a test sets it to see what the web build says.
#[derive(Debug, Clone, Copy)]
struct Build(Option<&'static str>);

impl Default for Build {
    fn default() -> Self {
        Self(cfg!(target_arch = "wasm32").then_some(WEB))
    }
}

/// The height of the terminal under Connect, in rows of its text.
const CONNECT_ROWS: f32 = 8.0;

/// Where a program starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// On this PC.
    Here,
    /// On the other PC that is set to start next.
    There,
    /// Where the tile's last one ran.
    Same,
}

/// What to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choice {
    /// The preset.
    pub(crate) preset: Preset,
    /// It goes on with the conversation the tile had, in place of a new one.
    pub(crate) resumes: bool,
    /// Where.
    pub(crate) place: Place,
}

/// What the person asked for on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Start a program in the tile.
    Start(Choice),
    /// Look for the programs again.
    Look,
    /// Run the command that connects Gemini.
    Connect,
}

/// A tile whose program ran on this PC, with a conversation to go on with.
#[derive(Debug, Clone)]
struct Last {
    tile: TileId,
    /// Its last start.
    kept: KeptHere,
}

/// What this PC has for the page.
#[derive(Default)]
struct Known {
    /// Why programs get the app's own environment in place of the login shell's.
    fallback: Option<String>,
    /// Each agent's program.
    programs: Vec<(Preset, Result<PathBuf, NotFound>)>,
    /// The folder this PC keeps for the project the look was for.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "read by what looks at this PC, which a browser does not")
    )]
    chosen: Option<(Project, PathBuf)>,
    /// The tile's last start on this PC.
    kept: Option<KeptHere>,
    /// Another tile ran the same program in the same folder.
    is_shared: bool,
    /// What went wrong with this PC's file of the tiles.
    trouble: Option<String>,
    /// The command that adds the app to Gemini's servers, or why there is none; `None` without a Gemini.
    connect: Option<Result<Command, &'static str>>,
    /// The hosts the person's settings of ssh name.
    hosts: Vec<String>,
    /// The agents on other PCs started before, the last one last.
    remotes: Vec<Remote>,
    /// The tiles with a conversation to go on with, the one started last first.
    lasts: Vec<Last>,
    /// Why no agent on another PC can start.
    closed: Option<String>,
}

/// The command that connects Gemini, before and while it runs.
#[derive(Default)]
struct Connecting {
    /// The person opened the box with the command.
    is_open: bool,
    /// The person ran it, and its terminal is not there yet.
    is_starting: bool,
    /// Its terminal, once the person ran it: a question Gemini asks is the person's to answer.
    area: Option<Box<dyn Area>>,
}

/// The page with the presets.
#[derive(Default)]
pub(crate) struct StartPage {
    build: Build,
    /// The command line typed for [Preset::Other].
    typed: String,
    /// The folder the program starts in, as the person sees and edits it.
    folder: String,
    /// How that folder came there.
    from: folder::From,
    /// The project the folder was last shown for; `None` for that of a tile with a folder of its own.
    project: Option<Project>,
    /// What is set for all pages.
    picks: shared::Picks,
    /// How the look at the picked PC stands; `None` before it, and for this PC.
    there: Option<looked::Look>,
    /// The part of a PC's name to find it by.
    search: String,
    /// The name of the agent on another PC to forget at the next look at this PC.
    forgets: Option<String>,
    /// The look that runs was asked for by the person: the panels look again after it.
    tells: bool,
    /// What this PC has.
    known: Known,
    /// This PC was looked at: before that `known` says nothing.
    is_known: bool,
    /// What starts now.
    starting: Option<Preset>,
    /// Why the last start failed.
    failed: Option<String>,
    connecting: Connecting,
    #[cfg(not(target_arch = "wasm32"))]
    jobs: native::Jobs,
}

/// Draws a text field for `text` under its `name`; whether the person changed it.
fn field(ui: &mut Ui, text: &mut String, (name, hint, tip): (&str, &str, &str)) -> bool {
    let label = ui.muted_label(name).id;
    let field = ui
        .add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY))
        .labelled_by(label);
    let is_changed = field.changed();
    Tip::new(name).text(tip).show(field);
    is_changed
}

/// Draws the link to the `page` that tells how to install `name`.
fn install_link(ui: &mut Ui, name: &str, page: &str) {
    let label = format!("How to install {name}");
    let link = ui.hyperlink_to(label.as_str(), page);
    Tip::new(label).text(format!("Opens {page} in your browser")).show(link);
}

/// `command` as one line a person reads: a word with anything special in it stands in quotes.
fn line_of(command: &Command) -> String {
    let is_plain = |c: char| c.is_alphanumeric() || "-_./:@=,+\\".contains(c);
    let program = command.program.display().to_string();
    let words = core::iter::once(&program).chain(&command.args);
    let words = words.map(|word| {
        if word.chars().all(is_plain) {
            word.clone()
        } else {
            format!("'{word}'")
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

impl StartPage {
    /// It is drawn in the window of `ctx` from now on.
    pub(crate) fn moved(&mut self, ctx: &egui::Context) {
        if let Some(area) = &mut self.connecting.area {
            area.moved(ctx);
        }
    }

    /// What this PC knows of the conversation the tile had.
    pub(crate) fn past(&self) -> Past<'_> {
        if self.is_known {
            Past::of(self.known.kept.as_ref(), self.known.is_shared)
        } else {
            Past::Unread
        }
    }

    /// The program found for `preset`; `None` for one that is not looked for, and before the look.
    fn found(&self, preset: Preset) -> Option<&Result<PathBuf, NotFound>> {
        self.known.programs.iter().find(|(of, _)| *of == preset).map(|(_, found)| found)
    }

    /// Why `preset` cannot start now.
    pub(crate) fn off(&self, preset: Preset) -> Option<&'static str> {
        if self.build.0.is_some() {
            self.build.0
        } else if self.starting.is_some() {
            Some("The program starts already")
        } else if preset == Preset::Other && self.typed.trim().is_empty() {
            Some("Type a command line below first")
        } else if preset.program().is_some() {
            match self.found(preset) {
                None => Some("The app still looks for its program"),
                Some(Err(_)) => Some("Its program was not found on this PC; the start page tells where the app looked"),
                Some(Ok(_)) => None,
            }
        } else {
            None
        }
    }

    /// Why `preset` cannot start again where the tile's last one ran.
    pub(crate) fn off_again(&self, preset: Preset) -> Option<&str> {
        if self.far().is_some() { self.far_off() } else { self.off(preset) }
    }

    /// Says on the page why nothing started.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn fail(&mut self, why: String) {
        self.failed = Some(why);
    }

    /// Whether the folder is the tile's own: its program ran here before, or this PC was not looked at yet.
    pub(crate) fn has_own_folder(&self) -> bool {
        !self.is_known || self.known.kept.as_ref().and_then(folder::own).is_some()
    }

    /// Draws the page, on the folder set for `project` unless the tile has one of its own; what the person asked for.
    pub(crate) fn ui(&mut self, ui: &mut Ui, project: Option<&Project>) -> Option<Asked> {
        let ctx = ui.ctx().clone();
        let scroll = egui::ScrollArea::vertical().auto_shrink(false);
        let asked = self.on_shared(&ctx, project, |page| scroll.show(ui, |ui| page.page(ui)).inner);
        self.tells |= asked == Some(Asked::Look);
        asked
    }

    fn page(&mut self, ui: &mut Ui) -> Option<Asked> {
        ui.section_header("Start an agent", "A program that runs in this tile and works on this project with you");
        self.notices(ui);
        self.pcs_ui(ui);
        let mut asked = self.rows(ui);
        asked = self.far_ui(ui).or(asked);
        let again = ActionButton::new("Look again", "Looks for the programs once more, such as after you installed one");
        let why = if !self.is_known {
            Some("The app looks for the programs now")
        } else {
            None
        };
        if ui.add(again.disabled_because(self.build.0.or(why))).clicked() {
            asked = Some(Asked::Look);
        }
        #[cfg(not(target_arch = "wasm32"))]
        crate::SkillPanel::on_start_page(ui);
        asked
    }

    /// Draws the folder and the programs of the picked PC.
    fn rows(&mut self, ui: &mut Ui) -> Option<Asked> {
        let mut asked = None;
        if let Some(pc) = self.picks.pc.clone() {
            self.pc_folder_ui(ui);
            for preset in Preset::ALL {
                asked = self.far_row(ui, &pc, preset).or(asked);
            }
            return asked;
        }
        self.folder_ui(ui);
        for preset in Preset::ALL {
            asked = self.row(ui, preset).or(asked);
        }
        self.command_line_ui(ui);
        asked
    }

    /// Draws what the page waits for and what went wrong.
    pub(crate) fn notices(&self, ui: &mut Ui) {
        let waits = match (self.starting, self.is_known) {
            _ if self.build.0.is_some() => None,
            (Some(preset), _) => Some(format!("Starting {}", preset.name())),
            (None, false) => Some("Reading your shell's environment and looking for the programs".to_owned()),
            (None, true) => None,
        };
        if let Some(waits) = waits {
            ui.horizontal(|ui| {
                ui.add(Spinner::small().waiting_for(waits.as_str()));
                ui.muted_label(waits);
            });
        }
        if let Some(failed) = &self.failed {
            props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(why) = &self.known.fallback {
            let text = format!("Programs get the app's own environment, not your login shell's: {why}");
            props::notice(ui, Tone::Warn, text);
        }
        if let Some(trouble) = &self.known.trouble {
            props::notice(ui, Tone::Warn, trouble.as_str());
        }
    }

    /// Draws the command line of [Preset::Other].
    pub(crate) fn command_line_ui(&mut self, ui: &mut Ui) {
        let tip = "The program and its arguments for Command, with quotes around a word with spaces. No shell reads it";
        field(ui, &mut self.typed, ("Command line", "A command and its arguments", tip));
    }

    /// Draws `preset`: its button, its program, and what helps when there is none.
    fn row(&mut self, ui: &mut Ui, preset: Preset) -> Option<Asked> {
        let mut asked = None;
        let start = ActionButton::new(preset.name(), "Starts it in this tile").disabled_because(self.off(preset));
        let found = self.found(preset).cloned();
        ui.horizontal_wrapped(|ui| {
            ui.add(Sign::of(preset, preset.name()));
            if ui.add(start).clicked() {
                asked = Some(Asked::Start(Choice { preset, resumes: false, place: Place::Here }));
            }
            match &found {
                Some(Ok(program)) => {
                    ui.muted_label(program.display().to_string());
                    self.connect_button(ui, preset);
                }
                Some(Err(_)) => {
                    ui.badge("not found", Tone::Warn, "Its program is in none of the folders the app looked in");
                }
                None => {}
            }
        });
        if let Some(Err(missing)) = &found {
            asked = self.missing(ui, preset, missing).or(asked);
        }
        if preset == Preset::Gemini {
            asked = self.connect_ui(ui).or(asked);
        }
        asked
    }

    /// Draws how to install `preset`'s program, where the app looked for it, and a field for its path.
    fn missing(&mut self, ui: &mut Ui, preset: Preset, missing: &NotFound) -> Option<Asked> {
        let name = preset.name();
        let program = preset.program()?;
        if let Some(page) = preset.install_page() {
            install_link(ui, name, page);
        }
        let given = self.picks.given.get(program).map(|path| path.display().to_string()).unwrap_or_default();
        if !given.is_empty() {
            props::notice(ui, Tone::Warn, format!("{given} is no program that may be run"));
        }
        let path = props::TextField::new(&given)
            .id_salt(("sw_agent_ui-path", program))
            .label(format!("Path of {name}"))
            .hint(format!("The file that runs {name}"))
            .tooltip("The program's file, if it lies elsewhere. Enter looks at it")
            .trim()
            .show(ui)
            .committed;
        let header = format!("{} folders searched", missing.searched.len());
        let (header, _) = ve_basics::fold_rest(ui, ("sw_agent_ui-searched", program), header, |ui| {
            for folder in &missing.searched {
                ui.muted_label(folder.display().to_string());
            }
        });
        Tip::new("Folders searched")
            .text("Shows or hides where the app looked for the program")
            .show(header);
        let path = path?;
        if path.is_empty() {
            self.picks.given.remove(program);
        } else {
            self.picks.given.insert(program, path.into());
        }
        Some(Asked::Look)
    }

    /// Draws the button that opens Gemini's box; nothing for another preset.
    fn connect_button(&mut self, ui: &mut Ui, preset: Preset) {
        let does = "Shows the command that lets Gemini use Scopewright, before anything runs. Gemini needs it once";
        let why = self.known.connect.as_ref().and_then(|connect| connect.as_ref().err().copied());
        if preset == Preset::Gemini && ui.add(ActionButton::new("Connect", does).disabled_because(why)).clicked() {
            self.connecting = Connecting { is_open: true, ..Connecting::default() };
        }
    }

    /// Draws the box with the command that connects Gemini, and its terminal once the person ran it.
    fn connect_ui(&mut self, ui: &mut Ui) -> Option<Asked> {
        let command = line_of(self.known.connect.as_ref()?.as_ref().ok()?);
        let Connecting { is_open, is_starting, area } = &mut self.connecting;
        if !*is_open {
            return None;
        }
        let mut asked = None;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label("Adds Scopewright to Gemini's own settings, ~/.gemini/settings.json, for all your projects:");
            ui.monospace(command);
            let outcome: Option<Outcome> = area.as_ref().and_then(|area| area.outcome());
            if let Some(outcome) = &outcome {
                let tone = if outcome.is_good { Tone::Good } else { Tone::Crit };
                props::notice(ui, tone, format!("The command {}", outcome.text));
            }
            ui.horizontal(|ui| {
                let why = if *is_starting {
                    Some("It starts already")
                } else {
                    area.is_some().then_some("It ran already: close this and press Connect to run it again")
                };
                let run = ActionButton::new("Run it", "Runs this command once and shows what it prints");
                if ui.add(run.primary().disabled_because(why)).clicked() {
                    asked = Some(Asked::Connect);
                }
                let close = ActionButton::new("Close", "Hides the command; one that still runs is ended");
                *is_open = !ui.add(close).clicked();
            });
            if let Some(area) = area {
                let height = CONNECT_ROWS * ui.text_style_height(&egui::TextStyle::Monospace);
                let size = vec2(ui.available_width(), height);
                ui.allocate_ui(size, |ui| {
                    // A web address in what Gemini prints stays text: it is copied, not followed.
                    let _link = area.ui(ui, &ve_terminal::NoLinks);
                });
                // Nothing here needs what it reports; taken, so none waits.
                let _reports = area.take_reports();
            }
        });
        if !self.connecting.is_open {
            self.connecting = Connecting::default();
        }
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::{StartPage, line_of};
    use crate::ended::Past;
    use sw_agent::{NotFound, Preset};

    fn known(page: StartPage) -> StartPage {
        StartPage { is_known: true, ..page }
    }

    #[test]
    fn a_shell_starts_before_this_pc_was_looked_at_and_an_agent_waits() {
        let page = StartPage::default();
        assert_eq!(page.off(Preset::Shell), None);
        assert!(page.off(Preset::Claude).expect("not yet").contains("still looks"));
        assert_eq!(page.past(), Past::Unread);
    }

    #[test]
    fn a_command_needs_a_line_and_an_agent_its_program() {
        let mut page = known(StartPage::default());
        assert_eq!(page.off(Preset::Other), Some("Type a command line below first"));
        page.typed = "aider".to_owned();
        assert_eq!(page.off(Preset::Other), None);
        let missing = NotFound { program: "codex".to_owned(), searched: Vec::new() };
        page.known.programs = vec![(Preset::Claude, Ok("/usr/bin/claude".into())), (Preset::Codex, Err(missing))];
        assert_eq!(page.off(Preset::Claude), None);
        assert!(page.off(Preset::Codex).expect("no program").contains("not found"));
    }

    #[test]
    fn nothing_starts_twice() {
        let page = known(StartPage { starting: Some(Preset::Shell), ..StartPage::default() });
        assert!(Preset::ALL.iter().all(|preset| page.off(*preset).is_some()));
    }

    #[test]
    fn the_command_that_connects_gemini_is_shown_whole() {
        let command = sw_agent::connect_gemini("/usr/bin/gemini".as_ref(), "/opt/my apps/scopewright".as_ref());
        let line = line_of(&command);
        assert!(line.starts_with("/usr/bin/gemini mcp add -s user -e "), "{line}");
        assert!(line.ends_with("scopewright '/opt/my apps/scopewright' mcp"), "{line}");
    }
}
