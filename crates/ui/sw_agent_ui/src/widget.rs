//! The agent tile as a widget: opened with `layouts.open_widget("agent")` or from the menus.
//!
//! The project keeps where the tile is, its preset and its name, never a command line ([KeptTile]). A tile of a project
//! opened again shows a stopped program with Resume; nothing starts without a click.

use crate::area::Area;
use crate::ended::{self, After, Stopped};
use crate::foot::Foot;
use crate::linked::{Line, Linked};
use crate::links::{self, ProjectLinks};
use crate::sign::Sign;
use crate::start::{Asked, Choice, Place, Project, StartPage};
use crate::strip::Strip;
use crate::title::{Title, Told, copied};
use egui::{Event, Id, Rect, Ui, UiBuilder, WidgetText};
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use sw_agent::Program;
use sw_agent::{KeptTile, Phase, Seat, Shown, TileId};
use sw_api::sw_actors_api::ApprovalFilter;
#[cfg(not(target_arch = "wasm32"))]
use sw_api::sw_api_types::SessionId;
use sw_api::sw_api_types::WidgetRefOwned;
use sw_commands::Commands;
#[cfg(not(target_arch = "wasm32"))]
use sw_commands::Holding;
use sw_panels::{Api, WidgetKind};
#[cfg(not(target_arch = "wasm32"))]
use ve_widget::Owner;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};
use ww_api::prelude::MaxLen;

/// The widget's kind in a layout.
pub const AGENT: &str = "agent";

/// The tab's title before a program was chosen.
const TITLE: &str = "Agent";

/// How often a tile looks for the program that the tile it was built from starts.
#[cfg(not(target_arch = "wasm32"))]
const AWAIT_EVERY: ww_si::Millis<u32> = ww_si::Millis::new(50);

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

/// Whether `widget` is an agent tile that shows the programs to start.
pub(crate) fn is_start_page(widget: &dyn Widget) -> bool {
    let kept = || serde_json::to_value(widget).ok();
    widget.typetag_name() == "AgentWidget" && kept().is_some_and(|kept| kept.get("preset").is_none_or(serde_json::Value::is_null))
}

/// The program in the tile.
struct Live {
    area: Box<dyn Area>,
    seat: Seat,
    /// It takes the keyboard once it is drawn: a program the person just started.
    takes_keys: bool,
    /// The last frame drew it: a tile behind another tab is not.
    is_drawn: bool,
    /// Found before the tile knew its project: nothing of it shows until the tile is drawn in the program's project.
    is_found: bool,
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
    /// The window the tile is in.
    home: sw_panels::Home,
    ctx: egui::Context,
    page: StartPage,
    strip: Strip,
    linked: Linked,
    foot: Foot,
    title: Title,
    live: Option<Live>,
    /// The project the tile was last drawn in: its own. A tile is made before its window shows its project.
    #[cfg(not(target_arch = "wasm32"))]
    placed: Option<Holding>,
    /// The state of the session's calls the title was last told of.
    calls_seen: Option<u64>,
}

impl AgentWidget {
    /// The sign of the program that runs in the tile, or ran in it last; `None` for the start page.
    fn sign(&self) -> Option<Sign> {
        let live = self.ready.as_ref().and_then(|ready| ready.live.as_ref());
        let preset = live.map(|live| live.seat.preset).or(self.kept.preset)?;
        let name = live.map_or(self.kept.name.as_str(), |live| live.seat.name.as_str());
        Some(Sign::of(preset, name))
    }
}

/// Draws the card of the program in `live` once it ended; what the person chose on it.
fn ended_card(page: &StartPage, live: &Live, ui: &mut Ui) -> Option<After> {
    let outcome = live.area.outcome()?;
    let (name, preset) = (live.seat.name.as_str(), live.seat.preset);
    let (past, off) = (page.past(), page.off_again(preset));
    let after = ended::ui(ui, Stopped { name, preset, outcome: Some(&outcome), past, off });
    page.notices(ui);
    after
}

/// Whether the person types into what is drawn in `room`: it has the keyboard, and a key or a text came.
fn is_typed_in(ctx: &egui::Context, room: Rect) -> bool {
    let is_key = |event: &Event| matches!(event, Event::Text(_) | Event::Paste(_) | Event::Key { pressed: true, .. });
    let focused = ctx.memory(|memory| memory.focused()).and_then(|id| ctx.read_response(id));
    focused.is_some_and(|response| room.contains(response.rect.center())) && ctx.input(|input| input.events.iter().any(is_key))
}

/// Whether a call of the actor `name` waits for the person.
fn is_held(commands: &Commands, name: &str) -> bool {
    let actors = commands.actors();
    let actor = actors.list().into_iter().find(|actor| actor.name.as_str() == name);
    actor.is_some_and(|actor| {
        let its = ApprovalFilter { actor: Some(actor.id), pending: true };
        !actors.approvals(its, commands.now()).is_empty()
    })
}

impl Ready {
    /// Draws the program of the tile, under it what waits for the person; what the person chose once it ended.
    fn run(&mut self, ui: &mut Ui) -> Option<After> {
        let live = self.live.as_mut()?;
        live.is_drawn = true;
        let name = live.seat.name.as_str();
        // All of the tile takes a drop, the row under the terminal and the card of an ended program too.
        let whole = ui.available_rect_before_wrap();
        let after = ended_card(&self.page, live, ui);
        let (waits, is_cut_off) = (self.strip.wants(ui.ctx(), name), self.linked.wants());
        let mut is_ended = false;
        let left = ui.available_rect_before_wrap();
        let room = self.foot.show(ui, left, waits || is_cut_off, |ui| {
            self.strip.ui(ui, name);
            is_ended = is_cut_off && self.linked.ui(ui, name);
        });
        if is_ended {
            self.commands.agents().end(live.seat.tile);
        }
        if is_typed_in(ui.ctx(), room) {
            self.title.typed();
        }
        let links = ProjectLinks {
            ctx: &self.ctx,
            commands: &self.commands,
            session: live.seat.session,
        };
        let used = ui.scope_builder(UiBuilder::new().max_rect(room), |ui| live.area.ui(ui, &links)).inner;
        if let Some(used) = used {
            links::follow(&links, &self.api, &used);
        }
        if std::mem::take(&mut live.takes_keys) {
            live.area.focus(ui.ctx());
        }
        let is_given = sw_panels::carry::takes_keys(ui.ctx(), live.seat.tile);
        if crate::ask::take_drop(ui, whole, (&self.commands, live.seat.tile)) || is_given {
            live.area.focus(ui.ctx());
        }
        after
    }

    /// How the program of the tile is connected; `None` while none shows, and where there is nothing to say.
    fn line(&self) -> Option<&Line> {
        self.live.as_ref().and_then(|_| self.linked.line())
    }

    /// The project whose folder the page shows; `None` for a tile with a folder of its own.
    fn folder_project(&self, kept: &KeptTile) -> Option<Project> {
        let is_own = kept.tile.is_some() && self.page.has_own_folder();
        (!is_own).then(|| crate::start::project(&self.commands))
    }

    /// Draws a tile whose program does not run since its project was opened; what the person chose.
    fn stopped(&mut self, ui: &mut Ui, kept: &KeptTile) -> Option<After> {
        let preset = kept.preset?;
        let name = if kept.name.is_empty() { preset.name() } else { &kept.name };
        let far = self.page.far().cloned();
        let name = far.as_ref().map_or_else(|| name.to_owned(), |far| format!("{name}@{}", far.short_host()));
        let (past, off) = (self.page.past(), self.page.off_again(preset));
        let after = ended::ui(ui, Stopped { name: &name, preset, outcome: None, past, off });
        self.page.notices(ui);
        if let Some(far) = far {
            StartPage::far_line(ui, &far);
            return after;
        }
        let project = self.folder_project(kept);
        self.page.on_shared(&self.ctx, project.as_ref(), |page| {
            page.folder_ui(ui);
            if preset == sw_agent::Preset::Other {
                page.command_line_ui(ui);
            }
        });
        after
    }

    /// Takes in what the program said, how it ended, and whether one of its calls waits.
    fn listen(&mut self) {
        // One on a page not drawn yet hears its program too: a close asks by its phase. Once the tile of the program's own
        // project shows it as well, that one alone does.
        let agents = self.commands.agents();
        let hears = |live: &&mut Live| !live.is_found || agents.is_shown_once(live.seat.tile);
        let Some(live) = self.live.as_mut().filter(hears) else { return };
        self.linked.look(&self.ctx, &self.commands, &live.seat);
        if !std::mem::take(&mut live.is_drawn) {
            live.area.hidden();
        }
        let name = live.seat.name.as_str();
        for report in live.area.take_reports() {
            if let Told::Clipboard(text) = self.title.take(report) {
                let why = copied(&text, live.seat.host.as_deref());
                self.ctx.copy_text(text);
                sw_panels::notice::raise(&self.ctx, format!("{name} copied text"), why);
            }
        }
        let calls = self.commands.actors().waiting_generation();
        // One that waits is asked about each time: it also ends by expiring.
        if self.calls_seen.replace(calls) != Some(calls) || self.title.is_held() {
            self.title.hold(is_held(&self.commands, name), self.commands.now());
        }
        if let Some(outcome) = live.area.outcome() {
            self.title.end(&outcome);
        }
        let made = self.commands.agents().calls(live.seat.tile);
        if let Some(wait) = self.title.calls(made, self.commands.now()) {
            self.ctx.request_repaint_after(wait);
        }
        self.commands.agents().set_phase(live.seat.tile, self.title.phase());
    }

    /// Shows the program `found` for the tile, left by the tile of another page or window; whether there is one.
    #[cfg(not(target_arch = "wasm32"))]
    fn take_over(&mut self, found: Option<(Shown, Seat, Arc<dyn Program>)>) -> bool {
        let Some((shown, seat, program)) = found else { return false };
        let Some(running) = crate::running::Running::of(program) else {
            return false;
        };
        let agents = self.commands.agents();
        let phase = agents.phase(seat.tile).unwrap_or_default();
        self.title = Title::resumed(phase, agents.calls(seat.tile));
        self.calls_seen = None;
        let area = crate::running::TerminalArea::new(running, seat.tile.0, &self.ctx);
        self.live = Some(Live {
            takes_keys: false,
            is_drawn: true,
            is_found: true,
            area: Box::new(area),
            seat,
            _shown: shown,
        });
        true
    }

    /// Shows the program of `tile` once the tile is drawn in a project (`is_new`), or once the start it waits for is over.
    #[cfg(not(target_arch = "wasm32"))]
    fn join(&mut self, (tile, session): (TileId, SessionId), is_new: bool) {
        // Asked first: a start that ends right after it left its program in the table.
        let starts = crate::start::starting(tile, session);
        if let Some(preset) = starts.filter(|_| is_new) {
            self.page.await_start(preset);
        }
        if !is_new && !self.page.awaits() {
            return;
        }
        let found = self.commands.agents().show(tile, session);
        if self.take_over(found) {
            self.page.awaited(None);
        } else if self.page.awaits() && starts.is_none() {
            self.page.awaited(Some("The program did not start. Start it again to see why".to_owned()));
        } else if self.page.awaits() {
            self.ctx.request_repaint_after(AWAIT_EVERY.into());
        }
    }

    /// Shows `begun` in place of what the tile showed.
    #[cfg(not(target_arch = "wasm32"))]
    fn show(&mut self, begun: crate::start::Begun) {
        let area = crate::running::TerminalArea::new(begun.running, begun.seat.tile.0, &self.ctx);
        self.title = Title::default();
        self.calls_seen = None;
        self.live = Some(Live {
            takes_keys: true,
            is_drawn: true,
            is_found: false,
            area: Box::new(area),
            seat: begun.seat,
            _shown: begun.shown,
        });
    }
}

impl AgentWidget {
    /// The tile of the number `tile`.
    pub(crate) fn of(tile: TileId) -> Self {
        let kept = KeptTile { tile: Some(tile), ..KeptTile::default() };
        Self { kept, ready: None }
    }

    /// Starts what the panel asked for in this tile, unless its program runs.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_wanted(&mut self, ctx: &egui::Context) {
        let Some(choice) = self.kept.tile.and_then(|tile| crate::start::wanted(ctx, tile)) else {
            return;
        };
        let Some(ready) = &mut self.ready else { return };
        if ready.live.as_ref().is_some_and(|live| live.area.outcome().is_none()) {
            return;
        }
        if choice.place != Place::Same {
            let project = crate::start::project(&ready.commands);
            ready.page.pull(ctx, Some(&project));
        }
        self.act(Asked::Start(choice));
    }

    /// Takes in the project the tile is drawn in, which nothing tells it before: what this PC has for it there, and its
    /// program, also one that a tile it was built from still starts.
    #[cfg(not(target_arch = "wasm32"))]
    fn place(&mut self) {
        let Some(ready) = &mut self.ready else { return };
        let session = ready.commands.focused();
        let is_new = ready.placed.as_ref().is_none_or(|placed| placed.session != session);
        if is_new {
            let captures = ready.commands.captures_of(session);
            ready.placed = captures.map(|captures| Holding { session, captures });
        }
        // The program of another project whose tile has the same number.
        if is_new && ready.live.take_if(|live| live.is_found && live.seat.session != session).is_some() {
            ready.title = Title::default();
        }
        if ready.live.is_none()
            && let Some(tile) = self.kept.tile
        {
            ready.join((tile, session), is_new);
        }
        if let Some(live) = ready.live.as_mut().filter(|live| live.is_found) {
            live.is_found = false;
            self.kept.preset = Some(live.seat.preset);
            self.kept.name = live.seat.kept_name();
        }
        if is_new {
            self.act(Asked::Look);
        }
    }

    /// Does what the person `asked` for with a click.
    #[cfg(not(target_arch = "wasm32"))]
    fn act(&mut self, asked: Asked) {
        let Some(ready) = &mut self.ready else { return };
        let app = (&ready.commands, &ready.api, &ready.ctx);
        match asked {
            Asked::Look => ready.page.look((&ready.commands, &ready.api), self.kept.tile),
            Asked::Connect => ready.page.connect(app),
            Asked::Start(choice) => {
                let runs_in = self.kept.tile.and_then(|tile| ready.commands.agents().session_of(tile));
                let is_copy = runs_in.is_some_and(|session| session != ready.commands.focused());
                if is_copy && choice.resumes {
                    let why = "This tile is a copy: its conversation is open in another project. Start again begins a new one";
                    ready.page.fail(why.to_owned());
                    return;
                }
                match self.kept.tile.filter(|_| !is_copy).map_or_else(TileId::random, Ok) {
                    Ok(tile) => {
                        self.kept.tile = Some(tile);
                        ready.page.begin(app, (tile, choice));
                    }
                    Err(error) => ready.page.fail(format!("The system gives no random number: {error}")),
                }
            }
        }
    }

    /// A browser starts no program, and offers none.
    #[cfg(target_arch = "wasm32")]
    fn act(&mut self, _asked: Asked) {}

    /// Does what the person chose under a program that does not run.
    fn go_on(&mut self, after: After) {
        let resumes = match after {
            After::Again => false,
            After::Resume => true,
            After::Presets => {
                self.kept.preset = None;
                self.kept.name.clear();
                if let Some(ready) = &mut self.ready {
                    ready.live = None;
                    ready.title = Title::default();
                }
                return;
            }
        };
        if let Some(preset) = self.kept.preset {
            self.act(Asked::Start(Choice { preset, resumes, place: Place::Same }));
        }
    }
}

#[typetag::serde]
impl Widget for AgentWidget {
    fn init(&mut self, cx: &Context) {
        let home = sw_panels::Home::of(cx);
        let given = sw_panels::commands(cx).zip(sw_panels::api(cx, &home)).zip(home.ctx());
        self.ready = given.map(|((commands, api), ctx)| Ready {
            strip: Strip::new(&commands, api.clone(), &ctx),
            commands,
            api,
            home,
            ctx,
            page: StartPage::default(),
            linked: Linked::default(),
            foot: Foot::default(),
            title: Title::default(),
            live: None,
            #[cfg(not(target_arch = "wasm32"))]
            placed: None,
            calls_seen: None,
        });
        // A page behind the one in front is not drawn yet, and its program would end meanwhile.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((ready, tile)) = self.ready.as_mut().zip(self.kept.tile) {
            let left = ready.commands.agents().show_left(tile);
            ready.take_over(left);
        }
    }

    /// The program and its screen go on; what was drawn and timed in the last window goes.
    fn moved(&mut self, ctx: &egui::Context) {
        let Some(ready) = &mut self.ready else { return };
        ready.home.moved(ctx);
        ready.ctx = ctx.clone();
        ready.page.moved(ctx);
        if let Some(live) = &mut ready.live {
            live.area.moved(ctx);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let name = if self.kept.name.is_empty() { TITLE } else { &self.kept.name };
        let Some(ready) = &self.ready else { return name.into() };
        // One on another PC is shown with its PC, which the project does not keep.
        let shown = ready.live.as_ref().map(|live| live.seat.name.as_str());
        ready.title.text(shown.unwrap_or(name), ready.line()).into()
    }

    fn logic(&mut self, _cx: &Context) {
        let Some(ready) = &mut self.ready else { return };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(begun) = ready.page.poll(&ready.ctx) {
            self.kept.preset = Some(begun.seat.preset);
            self.kept.name = begun.seat.kept_name();
            ready.show(begun);
        }
        ready.listen();
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Agent(tile_of(self)));
        sw_panels::show(self.ready.as_mut(), ui, |_, _| ());
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.place();
            self.start_wanted(ui.ctx());
        }
        let Some(ready) = &mut self.ready else { return };
        let after = if ready.live.is_some() {
            ready.run(ui)
        } else if self.kept.preset.is_some() {
            ready.stopped(ui, &self.kept)
        } else {
            let project = ready.folder_project(&self.kept);
            if let Some(asked) = ready.page.ui(ui, project.as_ref()) {
                self.act(asked);
            }
            return;
        };
        if let Some(after) = after {
            self.go_on(after);
        }
    }

    /// While the agent works or waits, the app asks before the tile closes.
    fn close_asked(&mut self, ctx: &egui::Context) -> bool {
        let phase = self.ready.as_ref().and_then(|ready| ready.commands.agents().phase(ready.live.as_ref()?.seat.tile));
        if !matches!(phase, Some(Phase::Working | Phase::Waiting)) {
            return false;
        }
        let Ok(kind) = MaxLen::new(AGENT.to_owned()) else { return false };
        sw_panels::ask_to_close(ctx, &*self, WidgetRefOwned { kind, source: None, instance: 0 });
        true
    }

    /// Its desk's project owns it; once that one closed, the tile goes too: the only session goes on with another project,
    /// which the program was not started in.
    #[cfg(not(target_arch = "wasm32"))]
    fn owner(&self) -> Option<Owner> {
        let ready = self.ready.as_ref().filter(|_| self.kept.tile.is_some())?;
        ready.placed.as_ref()?.has_closed(&ready.commands).then(sw_panels::closed_project)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "An agent's program or a shell in this tile. An agent works on the project of the tile with the commands \
                    you allow it."
                .to_owned(),
            led: self.ready.as_ref().and_then(|ready| ready.title.led(ready.line())),
            icon: self.sign().map(Sign::title_icon),
            ..FrameSpec::default()
        }
    }
}
