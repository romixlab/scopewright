//! The top bar's Edit menu beside its drawing tools (`sw_areas_ui::tools`): Agents, which shows the Agents panel in a
//! floating window, and Settings, which opens the shell's Settings window as File, Settings does. And Help's bug report.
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

/// *Edit → Settings…*: the shell's Settings window.
pub(crate) const SETTINGS: &str = "edit.settings";

/// *Help → Report a bug…*: the window of a bug report (PLAT-80).
pub(crate) const REPORT: &str = "help.report";

/// The bottom bar's entry of the calls that wait, while any does.
pub(crate) const WAITING: &str = "agents.waiting";

/// What the entry of the calls that wait says on hover.
const WAITING_HELP: &str = "Calls of agents that wait for your answer; click to open the Agents window and answer them";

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

/// What the id of a message's action starts with that takes the message of a call that is over away: its approval follows.
const CLEAR: &str = "agents.clear.";

/// The id of the action that takes the message of `call` away.
pub(crate) fn clear_id(call: ApprovalId) -> String {
    format!("{CLEAR}{}", call.0)
}

/// The call whose message the action `id` takes away; `None` for any other action.
pub(crate) fn clears(id: &str) -> Option<ApprovalId> {
    id.strip_prefix(CLEAR)?.parse().ok().map(ApprovalId)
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
    /// Whether the last call ended a moment ago: the entry keeps its place, so a late click opens no other window.
    pub(crate) over: bool,
}

impl Waits {
    /// The calls of `waiting` in this frame of the window of `ctx`.
    pub(crate) fn of(waiting: &sw_actors_ui::Waiting, ctx: &egui::Context) -> Self {
        Self {
            count: waiting.count(),
            lit: waiting.is_lit(ctx),
            over: waiting.is_over(ctx),
        }
    }
}

/// The Edit menu's actions.
pub(crate) fn actions() -> [Action; 3] {
    [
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
        Action::new(REPORT, "Report a bug…")
            .group("Help")
            .order(90)
            .icon("bug")
            .help("Say what went wrong. You see everything that is in the report, and nothing leaves until you press a button there"),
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
            .id(ve_shell::scoped_id(egui::Id::unique("sw.agents_window"), scope))
            .open(&mut self.open)
            .collapsible(true)
            .resizable(false)
            .default_pos(AGENTS_POS)
            .show(ctx, |ui: &mut Ui| panel.fitted_ui(ui, max));
    }
}

/// The bottom bar's entry of the calls in `waits`, while any waits and a moment longer: a click opens the Agents window.
pub(crate) fn waiting_item(waits: Waits) -> Option<Item> {
    let label: Cow<'_, str> = match waits.count.get() {
        0 if waits.over => "0 calls wait".into(),
        0 => return None,
        1 => "1 call waits".into(),
        n => format!("{n} calls wait").into(),
    };
    let (tone, hover) = match (waits.count.get(), waits.lit) {
        (0, _) => (Tone::Neutral, "No call waits for your answer any more; click to open the Agents window"),
        (_, true) => (Tone::Warn, WAITING_HELP),
        (_, false) => (Tone::Accent, WAITING_HELP),
    };
    Some(Item::button(WAITING, label).tone(tone).hover(hover))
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
