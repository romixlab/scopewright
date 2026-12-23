//! The tile before its program runs: the presets, the folder, and the start (AI-26).

use egui::Ui;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use sw_agent::{Conversation, Preset};
#[cfg(not(target_arch = "wasm32"))]
use sw_agent::{Launch, Seat, ShellEnv, TileId, Token};
#[cfg(not(target_arch = "wasm32"))]
use sw_commands::Commands;
use ve_theme::{Tip, Tone, UiExt as _};

/// Why `preset` cannot start now; `typed` is the command line of [Preset::Other].
const fn off(preset: Preset, typed: &str) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some("Programs run in the installed app only")
    } else if matches!(preset, Preset::Other) && typed.trim_ascii().is_empty() {
        Some("Type a command line below first")
    } else {
        None
    }
}

/// What to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    /// The preset.
    pub(crate) preset: Preset,
    /// The conversation it goes on with; `None` for a new one.
    pub(crate) resumed: Option<Conversation>,
}

impl Choice {
    /// `preset` with a new conversation.
    pub(crate) const fn new(preset: Preset) -> Self {
        Self { preset, resumed: None }
    }
}

/// The page with the presets.
#[derive(Debug, Default)]
pub(crate) struct StartPage {
    /// The command line typed for [Preset::Other].
    pub(crate) typed: String,
    /// Why the last start failed.
    pub(crate) failed: Option<String>,
}

impl StartPage {
    /// Draws the presets; the one the person chose.
    pub(crate) fn ui(&mut self, ui: &mut Ui) -> Option<Choice> {
        let mut chosen = None;
        ui.section_header("Start an agent", "A program that runs in this tile and works on this project with you");
        // TODO(AI-26): each preset's program found or not, with the folders searched, its install page and a field for its
        // path; the working folder; Gemini's Connect button with the command it runs.
        ui.horizontal_wrapped(|ui| {
            for preset in Preset::ALL {
                let why = off(preset, &self.typed);
                let button = ui.add_enabled(why.is_none(), egui::Button::new(preset.name()));
                if button.clicked() {
                    chosen = Some(Choice::new(preset));
                }
                Tip::new(preset.name()).text("Starts it in this tile").off_because(why).show(button);
            }
        });
        let field = egui::TextEdit::singleline(&mut self.typed).hint_text("A command and its arguments");
        let field = ui.add(field);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Command line"));
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        chosen
    }
}

/// A program that began.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Begun {
    /// Who runs in the tile: its name may have got a number.
    pub(crate) seat: sw_agent::Seat,
    /// The tile's hold on the program.
    pub(crate) shown: sw_agent::Shown,
    /// The program.
    pub(crate) running: std::sync::Arc<crate::running::Running>,
}

/// The program of `preset` on this PC and the arguments typed for it; `typed` is the command line of [Preset::Other].
#[cfg(not(target_arch = "wasm32"))]
fn program(preset: Preset, typed: &str, env: &ShellEnv) -> Result<(PathBuf, Vec<String>), String> {
    let mut words = match preset {
        Preset::Other => sw_agent::split(typed).map_err(|error| error.to_string())?,
        Preset::Shell => vec![env.variables.get("SHELL").cloned().unwrap_or_else(|| "/bin/sh".to_owned())],
        Preset::Claude | Preset::Codex | Preset::Gemini => preset.program().into_iter().map(str::to_owned).collect(),
    }
    .into_iter();
    let first = words.next().ok_or("no program is named")?;
    if first.contains(['/', '\\']) {
        return Ok((first.into(), words.collect()));
    }
    let path = env.variables.get("PATH").map(std::ffi::OsString::from);
    let found = sw_agent::find(&first, path.as_deref(), None).map_err(|error| error.to_string())?;
    Ok((found, words.collect()))
}

/// Starts `choice` in `tile` for the project `commands` shows; `typed` is the command line of [Preset::Other].
///
/// # Errors
///
/// Why it did not start, in words for the tile.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn begin(commands: &Commands, (tile, choice): (TileId, &Choice), typed: &str, ctx: &egui::Context) -> Result<Begun, String> {
    let agents = commands.agents();
    // TODO(AI-26): `ShellEnv::ask` once per app, off the UI's thread, with a notice of its fallback; the folder of the
    // project's file, else the last one used; the conversation's id kept on this PC.
    let env = ShellEnv::of_app(None);
    let (program, typed) = program(choice.preset, typed, &env)?;
    let app = std::env::current_exe().map_err(|error| format!("the app's own program is not known: {error}"))?;
    let token = Token::random().map_err(|error| format!("the system gives no random number: {error}"))?;
    let conversation = choice.resumed.clone().unwrap_or(Conversation::New(String::new()));
    let command = sw_agent::command(&Launch {
        preset: choice.preset,
        program: &program,
        typed: &typed,
        app: &app,
        window: agents.host().window,
        token: &token,
        conversation: &conversation,
    });
    let seat = Seat {
        tile,
        session: commands.focused(),
        name: choice.preset.name().to_owned(),
        preset: choice.preset,
    };
    let shown = agents.sit(seat, token).map_err(|error| error.to_string())?;
    let running = crate::running::Running::start(command, (env.variables, None), ctx).map_err(|error| error.to_string())?;
    agents.started(tile, running.clone());
    let (_, seat, _) = agents.show(tile).ok_or("the project closed")?;
    Ok(Begun { seat, shown, running })
}
