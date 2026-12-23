//! The tile before its program runs: the presets, the folder, and the start (AI-26).

use egui::Ui;
use sw_agent::{Conversation, Preset, TileId};
use sw_commands::Commands;
use ve_theme::{Tone, UiExt as _};

/// Why no preset can be used on the web.
#[cfg(target_arch = "wasm32")]
const WEB: &str = "Programs run in the installed app only";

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
                let is_ready = preset != Preset::Other || !self.typed.trim().is_empty();
                #[cfg(target_arch = "wasm32")]
                let is_ready = is_ready && false;
                let button = ui.add_enabled(is_ready, egui::Button::new(preset.name()));
                #[cfg(target_arch = "wasm32")]
                let button = button.on_disabled_hover_text(WEB);
                if button.clicked() {
                    chosen = Some(Choice::new(preset));
                }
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

/// Starts `choice` in `tile` for the project `commands` shows; `typed` is the command line of [Preset::Other].
///
/// # Errors
///
/// Why it did not start, in words for the tile.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn begin(commands: &Commands, (tile, choice): (TileId, &Choice), typed: &str, ctx: &egui::Context) -> Result<Begun, String> {
    use sw_agent::{Launch, Seat, ShellEnv, Token};
    let agents = commands.agents();
    // TODO(AI-26): `ShellEnv::ask` once per app, off the UI's thread, with a notice of its fallback; the folder of the
    // project's file, else the last one used; the conversation's id kept on this PC.
    let env = ShellEnv::of_app(None);
    let words = match choice.preset {
        Preset::Other => sw_agent::split(typed).map_err(|error| error.to_string())?,
        Preset::Shell => vec![env.variables.get("SHELL").cloned().unwrap_or_else(|| "/bin/sh".to_owned())],
        Preset::Claude | Preset::Codex | Preset::Gemini => choice.preset.program().into_iter().map(str::to_owned).collect(),
    };
    let (first, rest) = words.split_first().ok_or("no program is named")?;
    let program = if first.contains(['/', '\\']) {
        first.into()
    } else {
        let path = env.variables.get("PATH").map(std::ffi::OsString::from);
        sw_agent::find(first, path.as_deref(), None).map_err(|error| error.to_string())?
    };
    let app = std::env::current_exe().map_err(|error| format!("the app's own program is not known: {error}"))?;
    let token = Token::random().map_err(|error| format!("the system gives no random number: {error}"))?;
    let conversation = choice.resumed.clone().unwrap_or(Conversation::New(String::new()));
    let command = sw_agent::command(&Launch {
        preset: choice.preset,
        program: &program,
        typed: rest,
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
