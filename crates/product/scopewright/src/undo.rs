//! Undo and Redo of the project in front (DATA-12): the Edit menu names the change each is about, Ctrl+Z and Ctrl+Shift+Z
//! run them, and a refusal says which later change stands in the way. The Settings window's page Editing has the kinds
//! of changes that they step over.
//!
//! The keys are the app's only while no plot that a person draws on has the keyboard: that has an undo of its own.

use crate::settings::Layered;
use std::collections::VecDeque;
use sw_api::sw_api_types::{EntryRef, SessionId};
use sw_api::sw_session_api::{History as _, Session as _, SessionError};
use sw_commands::{Commands, EditTold, NextStep, NextSteps};
use sw_data_ui::{UndoEdit, UndoWay, undo_help, undo_refused, undo_title};
use sw_panels::{Api, Failed};
use sw_settings::EditKind;
use ve_app::Shell;
use ve_basics::actions::{Action, DynamicEntry, DynamicMenu, Fired};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::props::Switch;
use ve_theme::settings::{Setting, SettingsUi};
use wire_weaver::call::CallError;

const UNDO: &str = "edit.undo";
const REDO: &str = "edit.redo";
/// The two entries of the Edit menu, which name what they are about.
const MENU: &str = "edit.changes";
/// The scope of their keys, off while a plot takes them.
const SCOPE: &str = "project";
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
pub(crate) fn actions() -> [Action; 2] {
    [
        Action::new(UNDO, "Undo")
            .keys(&["Ctrl+Z"])
            .scope(SCOPE)
            .help("Takes back your last change in the project in front; the Edit menu names it"),
        Action::new(REDO, "Redo")
            .keys(&["Ctrl+Shift+Z", "Ctrl+Y"])
            .scope(SCOPE)
            .help("Does again the change you undid last; the Edit menu names it"),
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
}

impl UndoMenu {
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self {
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
        let scopes: &[&str] = if sw_data_ui::drawing_has_keys(ctx) { &[] } else { &[SCOPE] };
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
    let later = layered.entries().iter().find(|entry| entry.key == STEP_OVER);
    let fixed = later
        .filter(|entry| entry.origin.layer > vc_settings::Layer::User)
        .map(|entry| format!("Comes from the {}, which wins over your settings file: change it there", entry.origin));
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
