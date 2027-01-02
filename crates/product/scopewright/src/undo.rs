//! Undo and Redo of the project in front (DATA-12): the Edit menu names the change each is about, Ctrl+Z and Ctrl+Shift+Z
//! run them, and a refusal says which later change stands in the way. The Settings window's page Editing has the kinds
//! of changes that they step over. Edit, Undo history opens the list of all steps in a floating window.
//!
//! The keys are the app's only while no plot that a person draws on has the keyboard: that has an undo of its own.

use crate::settings::Layered;
use std::collections::VecDeque;
use sw_api::sw_api_types::{EntryRef, SessionId};
use sw_api::sw_session_api::{History as _, Session as _, SessionError};
use sw_commands::{Commands, EditTold, NextSteps};
use sw_data_ui::{HistoryOf, HistoryPanel, UndoEdit, UndoWay, undo_help, undo_refused, undo_title};
use sw_panels::{Api, Failed};
use sw_settings::EditKind;
use ve_app::{Shell, ve_shell};
use ve_basics::actions::{Action, DynamicEntry, DynamicMenu, Fired};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::props::Switch;
use ve_theme::settings::{Setting, SettingsUi};
use ve_theme::window::Window;
use wire_weaver::call::CallError;

const UNDO: &str = "edit.undo";
const REDO: &str = "edit.redo";
/// *Edit → Undo history*: the steps of the project in a floating window.
const HISTORY: &str = "edit.history";
const HISTORY_TITLE: &str = "Undo history";
/// Where that window first opens, points: below the top bar, so the Edit menu stays in reach.
const HISTORY_POS: egui::Pos2 = egui::pos2(96.0, 72.0);
/// The size it first has, points.
const HISTORY_SIZE: egui::Vec2 = egui::vec2(620.0, 420.0);
/// The two entries of the Edit menu, which name what they are about.
const MENU: &str = "edit.changes";
/// The scope of their keys, off while a plot takes them.
pub(crate) const SCOPE: &str = "project";
/// Most presses that wait for the one before.
const WAITS_MAX: usize = 32;

/// The setting that the page Editing shows.
const STEP_OVER: &str = "undo.step_over";
const PAGE: (&str, &str, &str) = (
    "undo",
    "Editing",
    "Which kinds of your own changes Undo and Redo step over and leave as they are. A change of several kinds is stepped over \
     only when each of them is on. Agents and scripts step over nothing",
);
/// Each kind, its word in the settings, its name and what is one of it.
const KINDS: [(EditKind, &str, &str, &str); 5] = [
    (EditKind::Settings, "settings", "Settings of the project", "For example: lanes fold in this project"),
    (EditKind::Data, "data", "Files and tables", "For example: the table efficiency-85C is removed"),
    (EditKind::Scripts, "scripts", "Scripts", "For example: the text of the script sweep is saved"),
    (
        EditKind::Notes,
        "notes",
        "Comments, markers and notes",
        "For example: a comment is written on a spike",
    ),
    (EditKind::Timeline, "timeline", "The timeline", "For example: a stretch of a recording is cut out"),
];

/// The actions behind the keys. The menu has entries of its own, which name the change.
pub(crate) fn actions() -> [Action; 3] {
    [
        Action::new(UNDO, "Undo")
            .keys(&["Ctrl+Z"])
            .scope(SCOPE)
            .help("Takes back your last change in the project in front; the Edit menu names it"),
        Action::new(REDO, "Redo")
            .keys(&["Ctrl+Shift+Z", "Ctrl+Y"])
            .scope(SCOPE)
            .help("Does again the change you undid last; the Edit menu names it"),
        Action::new(HISTORY, HISTORY_TITLE)
            .group("Edit")
            .order(5)
            .icon("arrow-counter-clockwise")
            .toggle()
            .help("Every step in the project in front, with who made it and when; a click goes back or forward to one of yours"),
    ]
}

/// What an undo came to.
enum Done {
    Made,
    /// This later change stands in the way.
    Blocked(EntryRef),
}

struct Sent {
    way: UndoWay,
    session: SessionId,
    promise: Promise<Done, Failed>,
}

/// What is next, as last read.
struct Read {
    session: SessionId,
    /// The count of the project's edits it was read at.
    edits: u64,
    step_over: Vec<EditKind>,
    steps: NextSteps,
}

/// Undo and Redo of one window.
pub(crate) struct UndoMenu {
    api: Api,
    commands: Commands,
    read: Option<Read>,
    /// The presses not sent yet, the oldest first: each takes back what the one before left.
    waits: VecDeque<UndoWay>,
    sent: Option<Sent>,
    /// The list of all steps, and whether its window is open; closed at each start.
    history: HistoryPanel,
    is_history_open: bool,
}

impl UndoMenu {
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self {
            history: HistoryPanel::new(api.clone()),
            is_history_open: false,
            api,
            commands: commands.clone(),
            read: None,
            waits: VecDeque::new(),
            sent: None,
        }
    }

    /// Takes the answer of the one sent and sends the next; why it was refused, if it was.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        let mut said = None;
        if let Some(sent) = &mut self.sent {
            if sent.promise.is_waiting() {
                ctx.request_repaint();
                return None;
            }
            let (way, session) = (sent.way, sent.session);
            let answer = sent.promise.take();
            self.sent = None;
            said = match answer {
                Some(Ok(Done::Blocked(entry))) => {
                    let told = self.commands.edit_told(session, entry);
                    Some(undo_refused(way, told.as_ref().map(named)))
                }
                Some(Err(error)) => Some(format!("{} did not work: {error}", way.title())),
                Some(Ok(Done::Made)) | None => None,
            };
            if said.is_some() {
                // what waits was pressed for the changes after the one refused
                self.waits.clear();
            }
        }
        if let Some(way) = self.waits.pop_front() {
            self.sent = Some(self.send(way));
            ctx.request_repaint();
        }
        said
    }

    fn send(&self, way: UndoWay) -> Sent {
        let command = match way {
            UndoWay::Undo => "session.history.undo",
            UndoWay::Redo => "session.history.redo",
        };
        let promise = sw_panels::run(&self.api, Spec::command(command), move |caller| async move {
            let (cx, session) = (caller.cx(), caller.session());
            let done = match way {
                UndoWay::Undo => session.history().undo(&cx).await,
                UndoWay::Redo => session.history().redo(&cx).await,
            };
            match done {
                Ok(()) => Ok(Done::Made),
                Err(CallError::Api(SessionError::ChangedSince { entry })) => Ok(Done::Blocked(entry)),
                Err(error) => Err(Failed::from(error)),
            }
        });
        Sent { way, session: self.commands.focused(), promise }
    }

    /// Names on the menu of `shell` what is next in the project in front, and gives the keys to who has a use for them.
    pub(crate) fn check(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        let steps = self.next();
        let steps_over = self.read.as_ref().is_some_and(|read| !read.step_over.is_empty());
        let mut entries = Vec::with_capacity(2);
        let actions = shell.actions_mut();
        let scopes: &[&str] = if sw_plot_ui::drawing_has_keys(ctx) { &[] } else { &[SCOPE] };
        actions.set_scopes(scopes);
        for (id, way, step) in [(UNDO, UndoWay::Undo, steps.undo), (REDO, UndoWay::Redo, steps.redo)] {
            let key = actions.get(id).and_then(|action| action.keys.first().map(|key| key.label(ctx)));
            let may = step.as_ref().map(|_| ()).ok_or_else(|| way.nothing(steps_over).into());
            // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the menu shows
            actions.set_enabled(id, may);
            let entry = step.map_or_else(
                || DynamicEntry::new(id, way.title()).disabled_because(way.nothing(steps_over)),
                |step| {
                    let edit = named(&step.edit);
                    let help = undo_help(way, edit, step.over.iter().map(named), step.over_older.get());
                    DynamicEntry::new(id, undo_title(way, edit)).tooltip(help)
                },
            );
            entries.push(match key {
                Some(key) => entry.mark(key),
                None => entry,
            });
        }
        actions.set_dynamic(DynamicMenu::new(MENU, "Edit").entries(entries));
        actions.set_checked(HISTORY, self.is_history_open);
    }

    /// Draws the window of the history while it is open; its id is kept apart from other OS windows' by `scope`.
    pub(crate) fn show_history(&mut self, ctx: &egui::Context, scope: Option<&str>) {
        if !self.is_history_open {
            return;
        }
        let session = self.commands.focused();
        let of = HistoryOf {
            session,
            edits: self.commands.edits_made(session),
            step_over: self.commands.settings_of(session).undo.step_over.clone(),
        };
        let history = &mut self.history;
        Window::new(HISTORY_TITLE)
            .id(ve_shell::scoped_id(egui::Id::unique("sw.undo_history"), scope))
            .open(&mut self.is_history_open)
            .collapsible(true)
            .resizable(true)
            .default_pos(HISTORY_POS)
            .default_size(HISTORY_SIZE)
            .show(ctx, |ui| history.ui(ui, &of));
    }

    /// What is next in the project in front, read again only once the project, its edits or the setting are others.
    fn next(&mut self) -> NextSteps {
        let session = self.commands.focused();
        let edits = self.commands.edits_made(session);
        let settings = self.commands.settings_of(session);
        let step_over = &settings.undo.step_over;
        let is_read = |read: &&Read| read.session == session && read.edits == edits && read.step_over == *step_over;
        if let Some(read) = self.read.as_ref().filter(is_read) {
            return read.steps.clone();
        }
        let steps = self.commands.next_steps(session);
        self.read = Some(Read {
            session,
            edits,
            step_over: step_over.clone(),
            steps: steps.clone(),
        });
        steps
    }

    /// Follows `fired` by a key or a click in the menu; whether it was one of these.
    pub(crate) fn fire(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        let id = match (fired.id, fired.key.as_deref()) {
            (MENU, Some(key)) => key,
            (id, _) => id,
        };
        let way = match id {
            UNDO => UndoWay::Undo,
            REDO => UndoWay::Redo,
            HISTORY => {
                self.is_history_open ^= true;
                // this frame drew the windows as they were
                ctx.request_repaint();
                return true;
            }
            _ => return false,
        };
        if self.waits.len() < WAITS_MAX {
            self.waits.push_back(way);
        }
        ctx.request_repaint();
        true
    }
}

/// `told` as the words take it.
fn named(told: &EditTold) -> UndoEdit<'_> {
    UndoEdit { did: &told.did, at: told.at, by: told.by.as_deref() }
}

/// Declares the page Editing on the Settings window: a switch for each kind. Why a change was not saved, if it was not.
pub(crate) fn declare(layered: &mut Layered, s: &mut SettingsUi<'_>) -> Option<String> {
    let mut step_over = layered.settings().undo.step_over.clone();
    let fixed = crate::settings::fixed(layered, STEP_OVER);
    let mut is_changed = false;
    let (page, title, about) = PAGE;
    s.category(page, title, about, |s| {
        for (kind, word, name, example) in KINDS {
            let was = step_over.contains(&kind);
            let mut is_over = was;
            let setting = Setting::new(format!("{STEP_OVER}.{word}"), name)
                .description(example)
                .tooltip(format!("{STEP_OVER}: with this on, Ctrl+Z goes past such a change to the one before it"))
                .disabled_because(fixed.clone())
                .default_text("off")
                .modified(was);
            let row = s.row(setting, |ui| {
                let switch = Switch::new(&mut is_over, "").tooltip("Undo and Redo leave these changes as they are");
                ui.add(switch.disabled_because(fixed.clone()));
            });
            if row.is_some_and(|row| row.reset_clicked) {
                is_over = false;
            }
            if is_over != was {
                is_changed = true;
                step_over.retain(|other| *other != kind);
                if is_over {
                    step_over.push(kind);
                }
            }
        }
    });
    if !is_changed {
        return None;
    }
    let saved = if step_over.is_empty() {
        layered.unset(STEP_OVER)
    } else {
        layered.set(STEP_OVER, &step_over)
    };
    saved.err().map(|error| error.to_string())
}
