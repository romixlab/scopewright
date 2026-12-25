//! The top bar's Edit menu: the lasso (AI-34), Agents, which shows the Agents panel in a floating window, and Settings,
//! which opens the shell's Settings window as File, Settings does.
//!
//! While calls wait for the person, the bottom bar names how many; a click there opens the Agents window. Each has a
//! message there too, whose Answer opens the window at that call.

use egui::Ui;
use std::borrow::Cow;
use sw_actors_ui::{AGENTS_TITLE, AgentsPanel};
use sw_api::sw_api_types::ApprovalId;
use ve_app::Shell;
use ve_app::ve_shell;
use ve_basics::actions::{Action, Source};
use ve_dash::Item;
use ve_theme::Tone;
use ve_theme::window::{WINDOW_HEADER_H, Window};
use ww_si::Count;
use ww_si::units::Entry;

/// *Edit → Agents*: the Agents panel in a floating window.
pub(crate) const AGENTS: &str = "edit.agents";

/// *Edit → Lasso for an agent*: the person draws around what they ask about (AI-34).
pub(crate) const LASSO: &str = "edit.lasso";

/// *Edit → Settings…*: the shell's Settings window.
pub(crate) const SETTINGS: &str = "edit.settings";

/// The bottom bar's entry of the calls that wait, while any does.
pub(crate) const WAITING: &str = "agents.waiting";

/// The bottom bar's entry of the made tracks that are being written, while any is.
const WRITING: &str = "tracks.writing";

/// What the id of a message's action starts with that opens the Agents window at a call: its approval follows.
const ANSWER: &str = "agents.answer.";

/// The id of the action that opens the Agents window at `call`.
pub(crate) fn answer_id(call: ApprovalId) -> String {
    format!("{ANSWER}{}", call.0)
}

/// The call the action `id` of a message opens the Agents window at; `None` for any other action.
fn answers(id: &str) -> Option<ApprovalId> {
    id.strip_prefix(ANSWER)?.parse().ok().map(ApprovalId)
}

/// Where the Agents window first opens, points: below the top bar, so the Edit menu that closes it stays in reach.
const AGENTS_POS: egui::Pos2 = egui::pos2(64.0, 48.0);

/// The room the largest Agents window leaves in the OS window, points: the edges beside it, the bars above and below.
const AGENTS_ROOM: egui::Vec2 = egui::vec2(32.0, 88.0);

/// The calls that wait for the person this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Waits {
    /// How many calls wait.
    pub(crate) count: Count<Entry, u32>,
    /// Whether their entry is lit; it blinks after a call starts to wait.
    pub(crate) lit: bool,
}

/// The Edit menu's actions.
pub(crate) fn actions() -> [Action; 3] {
    [
        Action::new(LASSO, "Lasso for an agent")
            .group("Edit")
            .order(5)
            .icon("lasso")
            .keys(&["Ctrl+Shift+L"])
            .help(
                "Draw around anything in any window: its picture and what lies under it go to an agent as a link on its \
                 prompt, and you type the question. Esc cancels",
            ),
        Action::new(AGENTS, AGENTS_TITLE)
            .group("Edit")
            .order(10)
            .icon("robot")
            .toggle()
            .help("The agents and tools connected to the session, the calls that wait for your answer, the stop"),
        Action::new(SETTINGS, "Settings…")
            .group("Edit")
            .order(20)
            .icon("gear-six")
            .toggle()
            .help("The app's settings, as File, Settings opens them"),
    ]
}

/// The Agents window of one OS window, and whether it is open; transient, closed at each start.
pub(crate) struct AgentsWindow {
    panel: AgentsPanel,
    open: bool,
}

impl AgentsWindow {
    /// The window over `panel`, closed.
    pub(crate) const fn new(panel: AgentsPanel) -> Self {
        Self { panel, open: false }
    }

    /// Opens the window.
    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Opens the window at the call that the action `id` of a message is about; nothing for any other action.
    pub(crate) fn open_at(&mut self, id: &str) {
        if let Some(call) = answers(id) {
            self.panel.seek(call);
            self.open = true;
        }
    }

    /// Ticks the Edit menu's entries: Agents while its window is open, Settings while the shell's is.
    pub(crate) fn check(&self, shell: &mut Shell) {
        let settings = shell.chrome().settings_open();
        let actions = shell.actions_mut();
        actions.set_checked(AGENTS, self.open);
        actions.set_checked(SETTINGS, settings);
    }

    /// Follows the Edit menu's action `id`; whether it was one. Settings runs the shell's own action, so both menus
    /// open and close the same window.
    ///
    /// # Errors
    ///
    /// The shell's refusal to run its Settings action, as its text.
    pub(crate) fn fire(&mut self, id: &str, shell: &mut Shell) -> Result<bool, String> {
        match id {
            AGENTS => self.open ^= true,
            SETTINGS => {
                shell
                    .actions_mut()
                    .trigger(ve_shell::SETTINGS, Source::Menu)
                    .map_err(|refused| refused.to_string())?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Draws the window while it is open, as large as its content and at most the OS window; its id is kept apart from
    /// other OS windows' by `scope`.
    pub(crate) fn show(&mut self, ctx: &egui::Context, scope: Option<&str>) {
        if !self.open {
            return;
        }
        let panel = &mut self.panel;
        let chrome = ctx.global_style().spacing.window_margin.sum() + egui::vec2(0.0, WINDOW_HEADER_H);
        let max = ctx.content_rect().size() - chrome - AGENTS_ROOM;
        Window::new(AGENTS_TITLE)
            .id(ve_shell::scoped_id(egui::Id::new("sw.agents_window"), scope))
            .open(&mut self.open)
            .collapsible(true)
            .resizable(false)
            .default_pos(AGENTS_POS)
            .show(ctx, |ui: &mut Ui| panel.fitted_ui(ui, max));
    }
}

/// The bottom bar's entry of the calls in `waits`, while any waits: a click opens the Agents window.
pub(crate) fn waiting_item(waits: Waits) -> Option<Item> {
    let label: Cow<'_, str> = match waits.count.get() {
        0 => return None,
        1 => "1 call waits".into(),
        n => format!("{n} calls wait").into(),
    };
    let tone = if waits.lit { Tone::Warn } else { Tone::Accent };
    Some(
        Item::button(WAITING, label)
            .tone(tone)
            .hover("Calls of agents that wait for your answer; click to open the Agents window and answer them"),
    )
}

/// The bottom bar's entry of `writers`, the names of those who fill tracks they made, while any does: such a run
/// moves neither the record light nor the playhead, so the bar tells of it.
pub(crate) fn writing_item(writers: &[String]) -> Option<Item> {
    let label = match writers {
        [] => return None,
        [one] => format!("{one} writes tracks"),
        more => format!("{} scripts write tracks", more.len()),
    };
    let hover = format!(
        "Tracks being filled by a script or an agent, not recorded from a device: {}. They end when it finishes them or stops",
        writers.join(", ")
    );
    Some(Item::text(label).id(WRITING).hover(hover))
}
