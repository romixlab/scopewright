//! The script tile as a widget: opened with `layouts.open_widget("script")` or from the menus.
//!
//! The layout keeps which script the tile shows and how it is split, never the text.

use crate::ask::{self, Answer};
use crate::drafts::{Since, Typed};
use crate::editor::Editor;
use crate::manage::{Manage, Managed};
use crate::model::{self, Did, Done, Known, Read};
use crate::view::{ScriptAsk, ScriptView};
use crate::{output, tile};
use egui::{Context as Window, Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed, WidgetKind};
use sw_script::Table;
use sw_script_api::{
    CallListId, OutputLineOwned, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptRunEventOwned, ScriptRunId, ScriptRunOn, ScriptRunOwned,
    ScriptUse, ScriptsError,
};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Follow, Spec};
use ve_theme::split::{Split, SplitState};
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};
use wire_weaver::call::CallError;
use wire_weaver::promise::Streamed;
use ww_si::Millis;

/// The widget's kind in a layout.
pub const SCRIPT: &str = "script";

/// The tab's title before a script was chosen.
const TITLE: &str = "Script";

/// How soon a read that failed is made again.
const AGAIN: Millis<u32> = Millis::new(3_000);

/// How soon the lines are read that a run printed faster than the tile took them.
const MISSED_AFTER: Millis<u32> = Millis::new(200);

/// Most events of a run taken in one frame; the rest wait for the next one.
const EVENTS_PER_FRAME_MAX: usize = 1_024;

/// The menu's entry.
const SCRIPT_INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "",
    tags: &["script", "rhai", "program", "analysis", "decoder", "automation"],
    spawn_fn: || Box::new(ScriptWidget::default()),
};
inventory::submit!(SCRIPT_INFO);

inventory::submit!(WidgetKind {
    kind: SCRIPT,
    about: "One script of the project: its text, Run, Pause and Stop, and what it printed",
    traits: &[],
    spawn: |_source| Box::new(ScriptWidget::default()),
});

/// The tile.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptWidget {
    #[serde(flatten)]
    kept: Kept,
    #[serde(skip)]
    tile: Option<Tile>,
    #[serde(skip)]
    home: sw_panels::Home,
}

/// What the layout keeps of the tile.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    /// The script's id in its project; `None` until one was chosen.
    script: Option<u32>,
    /// The text's share of the tile, 0 to 1; `None` for the usual one.
    ratio: Option<f32>,
}

/// A window on a thread of its own takes its tiles along; the web has one thread and its promises stay on it.
#[cfg(not(target_arch = "wasm32"))]
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<ScriptWidget>();
};

impl ScriptWidget {
    /// A tile that shows `script`.
    #[must_use]
    pub fn of(script: ScriptId) -> Self {
        Self {
            kept: Kept { script: Some(script.0), ratio: None },
            ..Self::default()
        }
    }
}

#[typetag::serde]
impl Widget for ScriptWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.tile = sw_panels::api(cx, &self.home)
            .zip(sw_panels::commands(cx))
            .map(|(api, commands)| Tile::new(api, commands));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let view = self.tile.as_ref().and_then(|tile| tile.view.as_ref());
        view.map_or_else(|| TITLE.to_owned(), |view| sw_panels::shown(&view.info().name)).into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let kept = &mut self.kept;
        sw_panels::show(self.tile.as_mut(), ui, |tile, ui| tile.ui(ui, kept));
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "One script of the project. Write it here or let an agent write it, run it, and read what it prints.".to_owned(),
            ..FrameSpec::default()
        }
    }
}

/// An item of `scripts.follow`: its open first, then the events, or the error that ends it.
type Event = Result<Streamed<(), ScriptRunEventOwned>, CallError<ScriptsError>>;

/// What a run told and the tile did not take: `scripts.follow` tells faster than a window draws.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Missed {
    #[default]
    Nothing,
    /// The next read brings it.
    Some,
    /// The read under way brings it.
    Asked,
}

/// The list of a script's commands, shown before a run that waits for the person's yes.
struct Card {
    on: ScriptRunOn,
    /// The revision that is to run.
    revision: ScriptRevision,
    /// The list as it was first shown: the yes counts for this one alone.
    list: Option<CallListId>,
}

impl Card {
    /// The list a yes given now counts for, with `list` on the screen.
    fn yes_for(&mut self, list: CallListId) -> CallListId {
        *self.list.get_or_insert(list)
    }
}

/// The tile over the session's commands.
struct Tile {
    api: Api,
    commands: Commands,
    calls: Feed<Done, Failed, Changes>,
    /// The project's scripts; `None` until read.
    scripts: Option<Vec<ScriptInfoOwned>>,
    view: Option<ScriptView>,
    /// The run followed, also after it ended.
    follow: Option<(ScriptRunId, Follow<Event>)>,
    missed: Missed,
    editor: Editor,
    /// The commands a script can call; `None` until read.
    table: Option<Table>,
    /// The list of what this revision does is shown before it runs.
    card: Option<Card>,
    /// What the person types, as the session keeps it.
    typed: Typed,
    manage: Manage,
    /// Between the person's text and the other writer's.
    both: SplitState,
    /// What the last request came to.
    last: Option<Result<String, String>>,
    /// Why the last read failed.
    unread: Option<String>,
}

impl Tile {
    fn new(api: Api, commands: Commands) -> Self {
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Scripts | ChangeKind::Actors | ChangeKind::Devices | ChangeKind::Roles);
        Self {
            calls: sw_panels::following(api.clone(), shows),
            api,
            commands,
            scripts: None,
            view: None,
            follow: None,
            missed: Missed::Nothing,
            editor: Editor::default(),
            table: None,
            card: None,
            typed: Typed::default(),
            manage: Manage::default(),
            both: SplitState::default(),
            last: None,
            unread: None,
        }
    }

    /// A frame: takes the answers that came, draws the tile, and sends what the person asked for.
    fn ui(&mut self, ui: &mut Ui, kept: &mut Kept) {
        if let Some(why) = self.commands.no_scripts() {
            ve_theme::props::notice(ui, ve_theme::Tone::Off, why);
            return;
        }
        let ctx = ui.ctx().clone();
        // what the run told already is older than the answer of a read
        self.follow(&ctx);
        self.poll(&ctx, kept);
        if let Some(why) = &self.unread {
            ve_theme::props::notice(ui, ve_theme::Tone::Crit, format!("The scripts cannot be read: {why}"));
        }
        sw_panels::outcome(ui, self.last.as_ref());
        if self.view.is_none() {
            return self.choose(ui, kept);
        }
        if self.typed_before() == Since::Gone {
            // the project closed, and the script of this id in the one that follows is another
            return self.read_anew(&ctx);
        }
        let mut asks = Vec::new();
        match self.manage(ui) {
            Some(Managed::Choose(choice)) => return self.chosen(&ctx, choice, kept),
            Some(Managed::Ask(ask)) => asks.push(ask),
            None => {}
        }
        asks.extend(self.draw(ui, kept));
        if let Some(view) = &self.view {
            self.typed.after(view, &self.commands);
        }
        if !asks.is_empty() {
            self.send(asks);
        }
    }

    fn typed_before(&mut self) -> Since {
        let Some(view) = &mut self.view else { return Since::Shown };
        self.typed.before(view, &self.commands)
    }

    /// Forgets what the tile shows and reads it again.
    fn read_anew(&mut self, ctx: &Window) {
        self.forget();
        self.calls.read_within(ctx, Duration::ZERO);
    }

    /// The row of the script's name; returns what the person asks there.
    fn manage(&mut self, ui: &mut Ui) -> Option<Managed> {
        let is_waiting = self.calls.commands_waiting() > 0;
        let scripts = self.scripts.as_deref().unwrap_or_default();
        self.manage.ui(ui, self.view.as_ref()?, (scripts, is_waiting))
    }

    /// Does what the person chose among the scripts.
    fn chosen(&mut self, ctx: &Window, choice: tile::Choice, kept: &mut Kept) {
        match choice {
            tile::Choice::Open(script) => {
                self.open(script, kept);
                self.calls.read_within(ctx, Duration::ZERO);
            }
            tile::Choice::New(used_as) => self.create(used_as),
        }
    }

    fn poll(&mut self, ctx: &Window, kept: &mut Kept) {
        // also what a read was asked for: one that starts now may take the place of its answer
        let followed = self.follow.as_ref().filter(|_| self.missed != Missed::Nothing);
        let known = Known {
            script: kept.script.map(ScriptId),
            revision: self.view.as_ref().map(ScriptView::newest),
            missed: followed.zip(self.view.as_ref()).map(|((run, _), view)| (*run, view.missing_from())),
        };
        let (api, commands) = (&self.api, &self.commands);
        let missed = Cell::new(self.missed);
        let read = || {
            if known.missed.is_some() {
                missed.set(Missed::Asked);
            }
            let commands = commands.clone();
            sw_panels::run(api, Spec::read("script.tile"), move |caller| model::read(caller, commands.clone(), known))
        };
        let answers = self.calls.poll(ctx, read);
        self.missed = missed.get();
        for answer in answers {
            match answer {
                Ok(done) => self.answered(ctx, done, kept),
                Err(failure) => self.last = Some(Err(format!("The request failed: {failure}"))),
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.calls, ctx, AGAIN) {
            self.unread = Some(why);
            if self.missed == Missed::Asked {
                self.missed = Missed::Some;
            }
        }
    }

    /// Takes the answer `done`. After a change the scripts are read again at once.
    fn answered(&mut self, ctx: &Window, done: Done, kept: &mut Kept) {
        match done {
            Done::Read(read) => {
                self.unread = None;
                return self.take(*read, kept);
            }
            Done::Made(Ok(script)) => self.open(script, kept),
            Done::Made(Err(why)) => self.last = Some(Err(format!("No script made: {why}"))),
            Done::Did(script, done, failed) => {
                if done.iter().any(|did| matches!(did, Did::Removed)) && kept.script == Some(script.0) {
                    kept.script = None;
                    self.forget();
                }
                self.did(script, (done, failed));
            }
        }
        self.calls.read_within(ctx, Duration::ZERO);
    }

    /// Shows `script` from now on.
    fn open(&mut self, script: ScriptId, kept: &mut Kept) {
        kept.script = Some(script.0);
        self.forget();
    }

    /// Forgets the script shown, for another one or to read it anew.
    fn forget(&mut self) {
        // the list may be older than the script
        (self.scripts, self.view, self.follow, self.card, self.last) = (None, None, None, None, None);
        self.missed = Missed::Nothing;
        self.editor = Editor::default();
        (self.typed, self.manage) = (Typed::default(), Manage::default());
    }

    /// Takes what a read brought.
    fn take(&mut self, read: Read, kept: &Kept) {
        let info = read.scripts.iter().find(|info| Some(info.script.0) == kept.script).cloned();
        self.table = Some(read.table);
        if read.script.map(|script| script.0) != kept.script {
            // asked before the person chose another script
            return;
        }
        self.scripts = Some(read.scripts);
        if info.is_none() {
            if self.view.as_ref().is_some_and(ScriptView::is_edited) {
                self.last = Some(Err(
                    "The script was removed elsewhere. Your text stays: a save of the project keeps it as a script of its own.".to_owned(),
                ));
            } else {
                self.view = None;
            }
        }
        if let Some(text) = read.text {
            match &mut self.view {
                Some(view) => view.take(text),
                None => self.view = Some(ScriptView::new(text)),
            }
        }
        let Some(view) = &mut self.view else { return };
        if let Some(info) = &info {
            view.told(info);
        }
        if let Some(report) = read.report {
            view.checked(report);
        }
        view.left_is(read.left);
        if let Some(run) = read.run {
            self.take_run(run, read.lines);
        }
    }

    /// Follows `run` from now on, and takes the `lines` that were missed of it.
    fn take_run(&mut self, run: ScriptRunOwned, lines: Option<Vec<OutputLineOwned>>) {
        let Some(view) = &mut self.view else { return };
        if self.follow.as_ref().is_none_or(|(followed, _)| *followed != run.run) {
            if view.run().is_none_or(|shown| shown.run != run.run) {
                view.restart();
                self.missed = Missed::Nothing;
            }
            self.follow = Some((run.run, self.api.scripts().follow(run.run)));
        }
        if let Some(lines) = lines {
            view.caught_up(run, lines);
            // more may have been missed since that read began
            if self.missed == Missed::Asked {
                self.missed = Missed::Nothing;
            }
        }
    }

    /// Takes what the run told since the last frame. The runtime wakes the window for each event.
    fn follow(&mut self, ctx: &Window) {
        let Some(((_, follow), view)) = self.follow.as_mut().zip(self.view.as_mut()) else {
            return;
        };
        if follow.gap().is_some() {
            // following anew would tell all kept lines at once and lose some again: a read brings those missed
            self.missed = Missed::Some;
            self.calls.read_within(ctx, MISSED_AFTER.into());
        }
        let mut is_broken = false;
        for item in follow.take(EVENTS_PER_FRAME_MAX) {
            match item {
                Ok(Streamed::Opened(())) => {}
                Ok(Streamed::Item(event)) => view.follow(event),
                Err(error) => {
                    self.last = Some(Err(format!("The run cannot be followed: {error}")));
                    is_broken = true;
                }
            }
        }
        if follow.has_items() {
            ctx.request_repaint();
        } else if self.missed == Missed::Nothing && follow.ended().is_some() && view.run().is_none_or(|run| run.ended.is_none()) {
            is_broken = true;
        }
        if is_broken {
            // the read opens it again, and it tells the kept lines from the start
            self.follow = None;
            self.calls.read_within(ctx, AGAIN.into());
        }
    }

    /// Takes what came of the person's asks.
    fn did(&mut self, script: ScriptId, (done, failed): (Vec<Did>, Option<String>)) {
        if self.view.as_ref().is_none_or(|view| view.script() != script) {
            return;
        }
        for did in done {
            self.last = self.done(did).map(Ok);
        }
        if let Some(why) = failed {
            self.last = Some(Err(why));
        }
    }

    /// Takes that `did` was done. Returns what to say of it.
    fn done(&mut self, did: Did) -> Option<String> {
        let view = self.view.as_mut()?;
        let said = match did {
            Did::Saved { revision, text } => {
                view.saved(revision, &text);
                "Saved".to_owned()
            }
            Did::Allowed => "Allowed: it runs on the tracks it is given".to_owned(),
            Did::Unseen { on, revision, had } => {
                self.card = Some(Card { on, revision, list: None });
                return had.map(|_| "Not started: what the script does changed meanwhile, look at the list again".to_owned());
            }
            Did::Paused { run, paused } => {
                view.held(run, paused);
                let said = if paused { "Paused" } else { "Goes on" };
                said.to_owned()
            }
            Did::Removed => "Removed: undo brings it back".to_owned(),
            Did::Told(said) => said,
        };
        Some(said)
    }

    /// Offers the project's scripts and new ones.
    fn choose(&mut self, ui: &mut Ui, kept: &mut Kept) {
        let Some(scripts) = &self.scripts else {
            ve_theme::props::hint(ui, "Reading the scripts of the project");
            return;
        };
        if scripts.iter().any(|info| Some(info.script.0) == kept.script) {
            ve_theme::props::hint(ui, "Reading the script");
            return;
        }
        let is_waiting = self.calls.commands_waiting() > 0;
        if let Some(choice) = tile::choose(ui, scripts, (kept.script.is_some(), is_waiting)) {
            self.chosen(ui.ctx(), choice, kept);
        }
    }

    fn create(&mut self, used_as: ScriptUse) {
        let api = &self.api;
        let sent = self
            .calls
            .send(|| sw_panels::spawn(api, "scripts.create", move |caller| sw_panels::answered(model::create(caller, used_as))));
        self.last = sent.err().map(|_full| Err("Not sent: too many requests wait".to_owned()));
    }

    fn send(&mut self, asks: Vec<ScriptAsk>) {
        let Some(script) = self.view.as_ref().map(ScriptView::script) else {
            return;
        };
        let (api, commands) = (&self.api, self.commands.clone());
        let sent = self
            .calls
            .send(|| sw_panels::spawn(api, "script.ask", move |caller| sw_panels::answered(model::send(caller, commands, (script, asks)))));
        self.last = sent.err().map(|_full| Err("Not sent: too many requests wait".to_owned()));
    }

    /// Draws the script; returns what the person asks.
    fn draw(&mut self, ui: &mut Ui, kept: &mut Kept) -> Vec<ScriptAsk> {
        let Some(view) = &mut self.view else { return Vec::new() };
        let is_waiting = self.calls.commands_waiting() > 0;
        let mut asks = tile::strip(ui, view, is_waiting, self.commands.scripts_stay_open().as_deref());
        tile::changed(ui, view, &self.commands);
        // another text, of the person or of another writer, has other commands than the list the person asked for
        self.card = self.card.take().filter(|card| !view.is_edited() && view.info().revision == card.revision);
        if let Some(card) = &mut self.card {
            let name = view.info().name.to_string();
            let list = view.report().map(|report| card.yes_for(report.list));
            match view.report().map(|report| ask::show(ui, report, &name)) {
                None => {
                    ve_theme::props::hint(ui, "Reading what the script does");
                }
                Some(Some(Answer::Run)) => {
                    asks.extend(view.start(card.on, list));
                    self.card = None;
                }
                Some(Some(Answer::Cancel)) => self.card = None,
                Some(None) => {}
            }
        }
        let agents = self.commands.agents_here();
        let table = self.table.as_ref();
        let (editor, both) = (&mut self.editor, &mut self.both);
        let (mut fault, mut said) = (None, None);
        let mut split = SplitState { ratio: kept.ratio };
        // both halves draw the one view, one after the other
        let view = std::cell::RefCell::new(view);
        Split::vertical("script tile")
            .names("Text", "Output")
            .default_ratio(0.65)
            .min_sizes(80.0, 60.0)
            .show(
                ui,
                &mut split,
                |ui| {
                    let mut view = view.borrow_mut();
                    fault = tile::texts(ui, &mut view, both, |ui, view| editor.ui(ui, view, (table, &agents)));
                },
                |ui| said = output::ui(ui, &view.borrow()),
            );
        kept.ratio = split.ratio;
        asks.extend(fault.map(|fault| view.borrow().ask_agent(fault)));
        asks.extend(said);
        asks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_keeps_the_script_and_the_split_and_no_text() {
        let widget = ScriptWidget {
            kept: Kept { script: Some(3), ratio: Some(0.5) },
            ..ScriptWidget::default()
        };
        let saved = serde_json::to_value(&widget).expect("it is saved");
        assert_eq!(saved, serde_json::json!({ "script": 3, "ratio": 0.5 }));
        let read: ScriptWidget = serde_json::from_value(saved).expect("it is read");
        assert_eq!(read.kept, widget.kept);
    }

    #[test]
    fn a_yes_counts_for_the_list_first_shown() {
        let mut card = Card {
            on: ScriptRunOn::Session,
            revision: ScriptRevision(1),
            list: None,
        };
        assert_eq!(card.yes_for(CallListId(7)), CallListId(7));
        assert_eq!(card.yes_for(CallListId(8)), CallListId(7), "the list grew under the person's hand");
    }
}
