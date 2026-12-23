//! The approval strip (AI-29): the call the tile's agent waits on, above its terminal and never over it.

use egui::Ui;
use std::sync::Arc;
use sw_actors_ui::Waiting;
use sw_commands::Commands;
use sw_panels::Api;
use ve_theme::{Tone, UiExt as _};

/// How long the buttons sleep after a call appears, in seconds of egui's time: a click meant for the terminal answers
/// nothing.
pub(crate) const SLEEP_SECS: f64 = 0.5;

/// The calls one tile's agent waits on.
pub(crate) struct Strip {
    waiting: Waiting,
    api: Api,
}

impl Strip {
    /// Watches the calls of the session of `commands`; answers go through `api`, as the person.
    pub(crate) fn new(commands: &Commands, api: Api, ctx: &egui::Context) -> Self {
        let now = commands.clone();
        let waiting = Waiting::new(Arc::clone(commands.actors()), Arc::new(move || now.now()), ctx);
        Self { waiting, api }
    }

    /// Draws the oldest call the agent `name` waits on and how many wait behind it; nothing while none waits. It takes no
    /// key: the keyboard stays with the program.
    pub(crate) fn ui(&mut self, ui: &mut Ui, name: &str) {
        // The app's shell says the notices.
        let _said_by_the_shell = self.waiting.poll(ui.ctx());
        let calls: Vec<_> = self.waiting.of(name).collect();
        let Some(call) = calls.last() else { return };
        // TODO(AI-29): the command in words, its effects and its device; Approve once, Grant for this session and Refuse,
        // asleep for SLEEP_SECS, through `sw_actors_ui::answer`; the calls behind it under a fold.
        let _ = (&self.api, SLEEP_SECS);
        ui.horizontal_wrapped(|ui| {
            ui.badge(
                "waiting for you",
                Tone::Warn,
                "The agent's call waits until you answer it, or it expires and is refused",
            );
            ui.monospace(call.path.as_str());
            ui.muted_label("Answer it in the Agents panel");
        });
    }
}
