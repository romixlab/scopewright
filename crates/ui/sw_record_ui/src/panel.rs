//! The panel: what it reads and sends, and which of its parts draws.

use crate::drawn::{Drawn, View};
use crate::empty::Way;
use crate::follow::Follow;
use crate::laid::{Laid, Slot};
use crate::model::{Ask, Done, Key, Shown};
use crate::parts::{InputParts, Parts};
use crate::ticks::{Kept, Ticks};
use crate::{empty, header, list, model, wide};
use egui::{ScrollArea, Ui};
use std::collections::BTreeSet;
use sw_api::sw_api_types::SourceRefOwned;
use sw_panels::{Api, Changes, Failed};
use sw_settings::RecordSettings;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ww_si::Millis;

/// The panel's title.
pub const RECORD_TITLE: &str = "Record";

/// Placeholder rows while the first read of the inputs runs.
const READING_ROWS: usize = 3;

/// How long after a failed read the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// How often the panel reads the free space again while something records, which no change tells.
const DISK_EVERY: Millis<u32> = Millis::new(10_000);

/// The Record panel.
pub struct RecordPanel {
    api: Api,
    settings: RecordSettings,
    parts: Parts,
    feed: Feed<Done, Failed, Changes>,
    follow: Follow,
    shown: Option<Shown>,
    /// The tracks and formats asked for that `shown` would not hold yet.
    laid: Laid,
    view: View,
    ticks: Kept,
    read_error: Option<String>,
    /// What the last command that failed came to, shown until the next one succeeds.
    failed: Option<String>,
    /// Where the last click in the empty panel leads, until the host takes it.
    way: Option<Way>,
}

impl RecordPanel {
    /// A panel over `api`, the command API behind its gate, with what each kind of input adds as `parts`.
    pub fn new(api: Api, parts: Vec<Box<dyn InputParts>>) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            settings: RecordSettings::default(),
            parts: Parts::new(parts),
            follow: Follow::default(),
            shown: None,
            laid: Laid::default(),
            view: View::default(),
            ticks: Kept::default(),
            read_error: None,
            failed: None,
            way: None,
        }
    }

    /// Starts from the ticks `store` keeps of each device and tells it of every change (REC-22).
    #[must_use]
    pub fn with_ticks(mut self, store: Box<dyn Ticks>) -> Self {
        self.ticks = Kept::over(store);
        self
    }

    /// Judges and shows levels by `settings` from the next frame on; the defaults until then.
    pub fn use_settings(&mut self, settings: RecordSettings) {
        self.settings = settings;
    }

    /// Brings `input` into view, as a way into the panel does (REC-20): selected, its device unfolded. Starts nothing.
    pub fn open_at(&mut self, input: &SourceRefOwned) {
        let key = Key::of(input);
        self.view.folded.remove(&key.role);
        self.view.wide.opened(key.clone());
        self.view.selected = Some(key);
    }

    /// Where a click of the last frame leads outside the panel, once: the host opens it.
    pub fn take_way(&mut self) -> Option<Way> {
        self.way.take()
    }

    /// Reads when something changed and takes the answers of finished commands; never blocks. A host calls it each
    /// frame the panel is hidden too, so the panel knows what recorded meanwhile. It listens to nothing.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let (api, laid) = (&self.api, &mut self.laid);
        let read = || {
            laid.read_begins();
            sw_panels::run(api, Spec::read("record.read"), model::read)
        };
        for done in self.feed.poll(ctx, read) {
            self.finish(done);
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.read_error = Some(error);
        }
        if self.shown.as_ref().is_some_and(|shown| !shown.recorded.is_empty()) {
            self.feed.read_within(ctx, DISK_EVERY.into());
        }
    }

    /// A frame of the panel: [Self::poll], the levels that came, then draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.hear(ui.ctx());
        self.notices(ui);
        let busy = self.feed.commands_waiting() > 0;
        let Some(shown) = &self.shown else {
            ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The inputs of the session"));
            return;
        };
        let mut drawn = Drawn {
            shown,
            view: &mut self.view,
            parts: &mut self.parts,
            settings: self.settings,
            busy,
        };
        let ask = if shown.sources.is_empty() {
            self.way = empty::empty(ui, &shown.nothing).or(self.way);
            None
        } else {
            inputs(ui, &mut drawn)
        };
        self.ticks.follow(&self.view.ticked);
        for ask in self.view.renamed.take().into_iter().chain(ask) {
            self.ask(ask);
        }
    }

    /// Follows the inputs and keeps what was heard.
    fn hear(&mut self, ctx: &egui::Context) {
        let sources = self.shown.as_ref().map_or(&[][..], |shown| &shown.sources);
        self.parts.poll(ctx, sources);
        let inputs: BTreeSet<Key> = self.shown.iter().flat_map(|shown| shown.inputs.keys().cloned()).collect();
        self.view.heard.retain(|key, _| inputs.contains(key));
        for reading in self.follow.poll(ctx, &self.api, inputs, &mut self.view.take_over) {
            self.view.heard.entry(Key::of(&reading.source)).or_default().take(reading);
        }
        for info in self.shown.iter().flat_map(|shown| shown.inputs.values()) {
            let heard = self.view.heard.entry(Key::of(&info.source)).or_default();
            heard.refuse(self.follow.refused(&info.source));
        }
    }

    /// What went wrong with the panel's own calls.
    fn notices(&self, ui: &mut Ui) {
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, failed.as_str());
        }
        if let Some(error) = &self.read_error {
            ve_theme::props::notice(ui, Tone::Crit, format!("The inputs could not be read: {error}"));
        }
        if let Some(why) = self.feed.trigger().refused() {
            let text = format!("The session's changes are not followed, so this list may be a second old: {why}");
            ve_theme::props::notice(ui, Tone::Warn, text);
        }
    }

    /// Sends what the person asked; tracks and a format are shown at once and wait for an older ask of the same.
    fn ask(&mut self, ask: Ask) {
        let is_free = self.laid.ask(&ask);
        if let Some(shown) = &mut self.shown {
            self.laid.lay_over(shown);
        }
        if is_free {
            self.send(ask);
        }
    }

    fn send(&mut self, ask: Ask) {
        let (laid, what) = (Slot::of(&ask), ask.words(self.shown.as_ref()));
        let (api, told) = (&self.api, what.clone());
        let make = || sw_panels::run(api, Spec::command("record.send"), move |api| model::send(api, told.clone(), ask.clone()));
        if self.feed.send(make).is_err() {
            self.failed = Some(format!("{what} was not sent: too many commands wait"));
            if let Some(slot) = laid {
                self.laid.forget(&slot);
            }
        }
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Read(mut shown)) => {
                self.read_error = None;
                self.laid.read_ended(&mut shown);
                if let Some(before) = &self.shown {
                    shown.keep_away(before);
                }
                self.ticks.read(&shown, &mut self.view.ticked);
                self.shown = Some(shown);
            }
            Ok(Done::Sent { what, laid, result }) => {
                let next = laid.and_then(|slot| self.laid.answered(&slot, result.is_ok()));
                self.failed = result.err().map(|error| format!("{what} failed: {error}"));
                if let Some(ask) = next {
                    self.send(ask);
                }
            }
            Err(failure) => {
                self.laid.clear();
                self.failed = Some(format!("A command failed: {failure}"));
            }
        }
    }
}

/// The panel with inputs: Record and Stop, which never scroll away, then the inputs, narrow or wide.
fn inputs(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let ask = header::header(ui, drawn);
    let below = if ui.available_width() >= wide::WIDE_FROM {
        wide::wide(ui, drawn)
    } else {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| list::list(ui, drawn)).inner
    };
    ask.or(below)
}
