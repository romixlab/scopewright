//! The Sources tree, the record controls and the session tabs.
//!
//! [`Keeper`] keeps the session (PLAT-8): its size and place on the bottom bar, Save, Save as and the close ask.
//!
//! [`Files`] opens a file (FILE-3): File, Open and a drop on the window.
//!
//! [`ProjectTabs`] draws a tab per open session at the top of the window (PLAT-8); the panels follow the focused one.
//!
//! [`Recoverer`] offers back the spilled untitled projects left in the untitled folder by an earlier quit or crash
//! (PLAT-20): a bar item lists them, each with Open and Discard.
//!
//! [`SourcesPanel`] draws the Sources tool of the left panel (TL-5): the record controls on top, then the devices of
//! the session by role, each with its sources as check boxes. Record starts a recording of the sources picked,
//! Stop ends it and leaves its sources picked; while it runs, a tick starts or stops its source alone (TL-275).
//! Under a sound card's source stands how its next recording is laid out on tracks (TL-296). Each is a command of
//! the capture area, sent through the gate as the person at the window, so an agent can do the same. The tab reads
//! the sources and the capture state when the session's change feed tells of
//! a change in them.

mod keep;
mod model;
mod notice;
mod open;
mod projects;
mod record;
mod recover;
mod saves;
mod tabs;
mod tree;

use egui::{ScrollArea, Ui};
use model::{Command, Done, Key, Shown};
use std::collections::BTreeSet;
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::{MissingCause, MissingSourcesOwned};
use sw_panels::{Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::loading::SkeletonRows;
use ve_theme::{EmptyState, Tone};
use ww_si::Millis;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_session as _;

pub use keep::{
    ASK_CANCEL, ASK_DISCARD, ASK_SAVE, ASK_TITLE, CLOSE, Keeper, MEMORY, QuitAnswer, RunningScripts, SAVE, SAVE_AS, SPILLED, STORAGE,
    actions,
};
pub use model::Now;
pub use notice::Notice;
#[cfg(not(target_arch = "wasm32"))]
pub use open::Dialog;
pub use open::{
    ANCHOR_FIELD, ANCHOR_THEM, DONT_IMPORT, DONT_OPEN, Dialogs, DropAt, EACH_FILE, Files, Folders, IMPORT, IMPORT_AUDIO, IMPORT_CSV,
    IMPORT_LOG, IMPORT_PCAP, KEEP, KEEP_APART, KEEP_IN_RAM, NEW_TRACK, NO_CSV, NO_DIALOG, NO_LOG, NO_PCAP, ONTO, OPEN, PLACED, PickKind,
    Picker, Place, SPILL_FIRST, START, TIME_FIELD, UNDATED, actions as open_actions,
};
pub use projects::{DOWNLOAD, NAME_CANCEL, NAME_FIELD, NAME_TITLE, OPEN_FOLDER, Projects, RECENT, actions as project_actions};
pub use record::{RECORD, STOP};
pub use recover::{Recoverer, UNTITLED};
pub use saves::{NoDialog, Saves};
pub use sw_panels::Api;
pub use tabs::{BACK, KEEPS_ONE, NEW_PROJECT, OWN_WINDOW, ProjectTabs, colour_of};

/// The Sources tool's title, in the left panel's header.
pub const SOURCES_TITLE: &str = "Sources";

/// What the empty Sources tree says.
pub const SOURCES_EMPTY: &str = "No sources yet";

/// Placeholder rows while the first read of the sources runs.
const READING_ROWS: usize = 3;

/// How long after a failed read the tab reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// The Sources tool: the record controls and the Sources tree.
pub struct SourcesPanel {
    api: Api,
    now: Now,
    feed: Feed<Done, Failed, Changes>,
    shown: Option<Shown>,
    /// The sources ticked for the next recording; kept while their device is away.
    picked: BTreeSet<Key>,
    /// The sources the running recording was last seen to record: ticked once it ends, so Record starts them again.
    ran: BTreeSet<Key>,
    read_error: Option<String>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
}

impl SourcesPanel {
    /// A tab over `api`, the command API behind its gate, counting a recording's length by the session clock `now`.
    pub fn new(api: Api, now: Now) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            now,
            shown: None,
            picked: BTreeSet::new(),
            ran: BTreeSet::new(),
            read_error: None,
            failed: None,
        }
    }

    /// Reads when something changed and takes the answers of finished commands; never blocks. A host calls it each
    /// frame the tab is hidden too, so the tab knows what recorded meanwhile.
    // spirit-level: allow(near-duplicate-fns) the Record panel replaces this one, which goes with REC-21
    pub fn poll(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("sources.read"), model::read)) {
            self.finish(done);
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.read_error = Some(error);
        }
    }

    /// A frame of the tab: [Self::poll], then draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        let busy = self.feed.commands_waiting() > 0;
        let mut ask = record::controls(ui, self.shown.as_ref(), &self.picked, busy, &self.now);
        let Self { feed, shown, picked, read_error, failed, .. } = self;
        if let Some(failed) = failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(error) = read_error {
            ve_theme::props::notice(ui, Tone::Crit, format!("The sources could not be read: {error}"));
        }
        if let Some(why) = feed.trigger().refused() {
            let text = format!("The session's changes are not followed, so this tree may be a second old: {why}");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
        match shown {
            None => {
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The devices of the session and their sources"));
            }
            Some(shown) if shown.sources.is_empty() => empty(ui, &shown.missing),
            Some(shown) => {
                for missing in shown
                    .missing
                    .iter()
                    .filter(|missing| matches!(missing.cause, MissingCause::Unread | MissingCause::Undefined))
                {
                    ve_theme::props::notice(ui, Tone::Warn, said(missing));
                }
                let ticked = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| tree::tree(ui, shown, picked)).inner;
                ask = ask.or(ticked);
            }
        }
        if let Some((command, what)) = ask {
            self.send(command, what);
        }
    }

    fn send(&mut self, command: Command, what: String) {
        let api = &self.api;
        let said = what.clone();
        let make = || sw_panels::run(api, Spec::command("sources.send"), move |api| model::send(api, command.clone(), said.clone()));
        if self.feed.send(make).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
        }
    }

    /// Ticks what the recording that ended recorded, whoever started or stopped it: Record starts the same again.
    fn pick_again(&mut self, shown: &Shown) {
        if !shown.recorded.is_empty() {
            self.ran.clone_from(&shown.recorded);
        } else if shown.state == CaptureState::Idle {
            self.picked.append(&mut self.ran);
        }
    }

    // spirit-level: allow(near-duplicate-fns) the Record panel replaces this one, which goes with REC-21
    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(shown)) => {
                self.read_error = None;
                self.pick_again(&shown);
                self.shown = Some(shown);
            }
            Ok(Done::Sent { what, result }) => {
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
            }
            Err(failure) => self.failed = Some(format!("A command failed: {failure}")),
        }
    }
}

/// What `missing` lacks and why, in words.
fn said(missing: &MissingSourcesOwned) -> String {
    let part = missing.path.as_ref().map(|path| format!(" {}", path.as_str())).unwrap_or_default();
    format!("{}{part}: {}.", missing.role.0.as_str(), missing.why.as_str())
}

/// The tree while the session has no source: why each device of the session has none.
fn empty(ui: &mut Ui, missing: &[MissingSourcesOwned]) {
    let text = if missing.is_empty() {
        "Connected devices show here with their sources: pw0 › plug.current. Connect one on the Devices page, tick its \
         sources and press Record."
            .to_owned()
    } else {
        missing.iter().map(said).collect::<Vec<_>>().join("\n")
    };
    let out = EmptyState::new(SOURCES_EMPTY).text(text).show(ui);
    debug_assert!(out.clicked.is_none(), "the empty Sources tree offers no action");
}
