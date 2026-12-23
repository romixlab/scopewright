//! The agent tile as a widget: opened with `layouts.open_widget("agent")` or from the menus.
//!
//! The project keeps where the tile is, its preset and its name, never a command line ([KeptTile]). A tile of a project
//! opened again shows a stopped program with Resume; nothing starts without a click.

use crate::area::{Area, Outcome};
use crate::ended::{self, After};
use crate::links::{self, ProjectLinks};
use crate::start::{Choice, StartPage};
use crate::strip::Strip;
use crate::title::{Title, Told};
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_agent::{Conversation, KeptTile, Phase, Seat, Shown, TileId};
use sw_commands::Commands;
use sw_panels::{Api, WidgetKind};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The widget's kind in a layout.
pub const AGENT: &str = "agent";

/// The tab's title before a program was chosen.
const TITLE: &str = "Agent";

/// The menu's entry.
pub const AGENT_INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "",
    tags: &["agent", "terminal", "claude", "codex", "gemini", "shell"],
    spawn_fn: || Box::new(AgentWidget::default()),
};
inventory::submit!(AGENT_INFO);

inventory::submit!(WidgetKind {
    kind: AGENT,
    about: "An agent's program or a shell in a terminal, connected to this project; the person starts it with a click",
    traits: &[],
    spawn: |_source| Box::new(AgentWidget::default()),
});

/// The tile `widget` is; `None` for another widget, and for an agent tile never shown.
pub fn tile_of(widget: &dyn Widget) -> Option<TileId> {
    // The trait gives no way back to the type; what is saved of the tile names it.
    if widget.typetag_name() != "AgentWidget" {
        return None;
    }
    let kept = serde_json::to_value(widget).ok()?;
    kept.get("tile").and_then(serde_json::Value::as_u64).map(TileId)
}

/// The program in the tile.
struct Live {
    area: Box<dyn Area>,
    seat: Seat,
    /// It takes the keyboard once it is drawn: a program the person just started.
    takes_keys: bool,
    /// Dropped with the tile: the program ends once no tile shows it.
    _shown: Shown,
}

/// The tile.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentWidget {
    #[serde(flatten)]
    kept: KeptTile,
    #[serde(skip)]
    ready: Option<Ready>,
}

/// A window on a thread of its own takes its tiles along; the web has one thread and its promises stay on it.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<AgentWidget>();
};

/// What a tile has once the app gave it the session.
struct Ready {
    commands: Commands,
    api: Api,
    ctx: egui::Context,
    page: StartPage,
    strip: Strip,
    title: Title,
    live: Option<Live>,
}

impl Ready {
    /// Draws the running program of the tile under its strip; what the person chose once it ended.
    fn run(&mut self, ui: &mut Ui) -> Option<After> {
        let live = self.live.as_mut()?;
        self.strip.ui(ui, &live.seat.name);
        let outcome = live.area.outcome();
        let after = outcome.as_ref().and_then(|outcome| ended::ui(ui, live.seat.preset, Some(outcome)));
        let room = ui.available_rect_before_wrap();
        let links = ProjectLinks { commands: &self.commands, session: live.seat.session };
        if let Some(used) = live.area.ui(ui, &links) {
            links::follow(ui.ctx(), &self.api, &used);
        }
        if std::mem::take(&mut live.takes_keys) {
            live.area.focus(ui.ctx());
        }
        if let Err(why) = crate::ask::take_drop(ui, room, (&self.commands, live.seat.tile)) {
            self.page.failed = Some(why);
        }
        after
    }

    /// Starts `choice` in `tile`; its name.
    #[cfg(not(target_arch = "wasm32"))]
    fn begin(&mut self, tile: TileId, choice: &Choice) -> Option<String> {
        self.live = None;
        self.title = Title::default();
        match crate::start::begin(&self.commands, (tile, choice), &self.page.typed, &self.ctx) {
            Ok(begun) => {
                let area = crate::running::TerminalArea::new(begun.running, tile, &self.ctx);
                let name = begun.seat.name.clone();
                self.page.failed = None;
                self.live = Some(Live {
                    takes_keys: true,
                    area: Box::new(area),
                    seat: begun.seat,
                    _shown: begun.shown,
                });
                Some(name)
            }
            Err(why) => {
                self.page.failed = Some(why);
                None
            }
        }
    }
}

impl AgentWidget {
    /// Shows the program that runs for this tile, left by the tile of another page or window.
    #[cfg(not(target_arch = "wasm32"))]
    fn take_over(&mut self) {
        let Some((ready, tile)) = self.ready.as_mut().zip(self.kept.tile) else {
            return;
        };
        let Some((shown, seat, program)) = ready.commands.agents().show(tile) else {
            return;
        };
        let Some(running) = crate::running::Running::of(program) else {
            return;
        };
        let area = crate::running::TerminalArea::new(running, tile, &ready.ctx);
        ready.live = Some(Live { takes_keys: false, area: Box::new(area), seat, _shown: shown });
    }

    /// Starts `choice`, which the person clicked.
    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, choice: &Choice) {
        let Some(ready) = &mut self.ready else { return };
        let tile = match self.kept.tile.map_or_else(TileId::random, Ok) {
            Ok(tile) => tile,
            Err(error) => {
                ready.page.failed = Some(format!("the system gives no random number: {error}"));
                return;
            }
        };
        self.kept.tile = Some(tile);
        if let Some(name) = ready.begin(tile, choice) {
            self.kept.preset = Some(choice.preset);
            self.kept.name = name;
        }
    }

    /// A browser starts no program, and offers none.
    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, _choice: &Choice) {}

    /// Does what the person chose under a program that ended.
    fn go_on(&mut self, after: After) {
        let Some(preset) = self.kept.preset else { return };
        match after {
            After::Again => self.start(&Choice::new(preset)),
            // TODO(AI-25): the conversation this PC kept of the tile.
            After::Resume => self.start(&Choice { preset, resumed: Some(Conversation::Resume(None)) }),
            After::Presets => {
                self.kept.preset = None;
                if let Some(ready) = &mut self.ready {
                    ready.live = None;
                }
            }
        }
    }
}

#[typetag::serde]
impl Widget for AgentWidget {
    fn init(&mut self, cx: &Context) {
        let given = sw_panels::commands(cx).zip(sw_panels::api(cx)).zip(sw_panels::egui_context(cx));
        self.ready = given.map(|((commands, api), ctx)| Ready {
            strip: Strip::new(&commands, api.clone(), &ctx),
            commands,
            api,
            ctx,
            page: StartPage::default(),
            title: Title::default(),
            live: None,
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.take_over();
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let name = if self.kept.name.is_empty() { TITLE } else { &self.kept.name };
        self.ready.as_ref().map_or_else(|| name.to_owned(), |ready| ready.title.text(name)).into()
    }

    fn logic(&mut self, _cx: &Context) {
        let Some(ready) = &mut self.ready else { return };
        let Some(live) = &mut ready.live else { return };
        for report in live.area.take_reports() {
            if let Told::Clipboard(text) = ready.title.take(report) {
                // TODO(AI-25): a toast that names the agent.
                ready.ctx.copy_text(text);
            }
        }
        if let Some(phase) = ready.title.phase() {
            ready.commands.agents().set_phase(live.seat.tile, phase);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::show(self.ready.as_mut(), ui, |_, _| ());
        let Some(ready) = &mut self.ready else { return };
        if ready.live.is_some() {
            if let Some(after) = ready.run(ui) {
                self.go_on(after);
            }
            return;
        }
        let stopped: Option<&Outcome> = None;
        if let Some(after) = self.kept.preset.and_then(|preset| ended::ui(ui, preset, stopped)) {
            return self.go_on(after);
        }
        if let Some(choice) = ready.page.ui(ui) {
            self.start(&choice);
        }
    }

    fn is_closeable(&self) -> bool {
        // TODO(AI-25): one question for every working agent of the tile, project, window or app that closes, in place of
        // the frame's own "stays open".
        let phase = self.ready.as_ref().and_then(|ready| ready.title.phase());
        phase != Some(Phase::Working)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "An agent's program or a shell in this tile. An agent works on the project of the tile with the commands \
                    you allow it."
                .to_owned(),
            ..FrameSpec::default()
        }
    }
}
