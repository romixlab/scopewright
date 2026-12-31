//! The panel: what it reads and sends, and which of its parts draws.

use crate::delay::Delays;
use crate::drawn::{Drawn, View};
use crate::empty::Way;
use crate::follow::Follow;
use crate::laid::{Laid, Slot};
use crate::lanes::Lanes;
use crate::model::{Ask, Done, Key, Shown};
use crate::parts::{InputParts, Parts};
use crate::refusals::{self, Answer};
use crate::strays::Strays;
use crate::ticks::{Kept, Ticks};
use crate::verdict::Heard;
use crate::{empty, header, list, missing, model, wide};
use egui::{Align, ScrollArea, Ui, vec2};
use std::collections::BTreeSet;
use std::time::Duration;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{InputInfoOwned, InputState};
use sw_panels::{Api, Changes, Failed, LaneHost};
use sw_settings::RecordSettings;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{self, Spec};
use ve_theme::UiExt as _;
use ve_theme::loading::SkeletonRows;
use ve_theme::{ActionButton, Tone};
use ww_si::Millis;

/// The panel's title.
pub const RECORD_TITLE: &str = "Record";

/// Most failures the panel keeps at once; the oldest makes room.
const FAILURES_MAX: usize = 4;

/// Placeholder rows while the first read of the inputs runs.
const READING_ROWS: usize = 3;

/// How long after a failed read the panel reads again.
const RETRY: Millis<u32> = Millis::new(1_000);

/// How often the panel reads the free space again while something records, which no change tells.
const DISK_EVERY: Millis<u32> = Millis::new(10_000);

/// How often the panel looks at the inputs it does not listen to while it is drawn: no change tells that another program
/// starts or stops to use one.
const UNHEARD_EVERY: Millis<u32> = Millis::new(2_000);

/// Below this height Record and Stop scroll with the list: pinned, they would leave no room for a row.
const LOW: f32 = 160.0;
/// The least height the message of the empty panel is centered in.
const EMPTY_HEIGHT_MIN: f32 = 160.0;

/// The button that puts a failure away.
const DISMISS: &str = "Dismiss";
/// What it does.
const DISMISS_TIP: &str = "Puts this line away";

/// The Record panel.
pub struct RecordPanel {
    api: Api,
    settings: RecordSettings,
    parts: Parts,
    feed: Feed<Done, Failed, Changes>,
    /// The recordings on no tape, which the panel offers to put on one (REC-24).
    strays: Strays,
    /// How far each input is behind (REC-26).
    delays: Delays,
    follow: Follow,
    /// Whether the panel was hidden since `shown` was read: a card may have been disconnected meanwhile, so none is
    /// listened to before the next read.
    is_stale: bool,
    /// Whether the panel was drawn since the host polled it last.
    is_drawn: bool,
    shown: Option<Shown>,
    /// The tracks and formats asked for that `shown` would not hold yet.
    laid: Laid,
    view: View,
    ticks: Kept,
    read_error: Option<String>,
    /// The commands that failed, each shown until the same one succeeds or the person puts it away.
    failures: Vec<Failure>,
    /// The commands on their way, in the order they were sent.
    under_way: Vec<UnderWay>,
    /// Where the last click in the empty panel leads, until the host takes it.
    way: Option<Way>,
}

/// A command that failed, whole or in part.
struct Failure {
    /// The command in words.
    what: String,
    /// The line that tells it.
    text: String,
    /// [Tone::Warn] where a part of it was done.
    tone: Tone,
    /// Whether it was not drawn yet: it scrolls into view once.
    is_new: bool,
}

/// A command whose answer has not come.
struct UnderWay {
    /// The command in words.
    what: String,
    is_stop: bool,
}

impl RecordPanel {
    /// A panel over `api`, the command API behind its gate, with what each kind of input adds as `parts`.
    pub fn new(api: Api, parts: Vec<Box<dyn InputParts>>) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            strays: Strays::new(api.clone()),
            delays: Delays::new(api.clone()),
            api,
            settings: RecordSettings::default(),
            parts: Parts::new(parts),
            follow: Follow::default(),
            is_stale: false,
            is_drawn: false,
            shown: None,
            laid: Laid::default(),
            view: View::default(),
            ticks: Kept::default(),
            read_error: None,
            failures: Vec::new(),
            under_way: Vec::new(),
            way: None,
        }
    }

    /// Starts from the ticks `store` keeps of each device and tells it of every change (REC-22).
    #[must_use]
    pub fn with_ticks(mut self, store: Box<dyn Ticks>) -> Self {
        self.ticks = Kept::over(store);
        self
    }

    /// Draws the averages of each quantity as small lanes on `host`, and gives them to its live values (REC-25).
    #[must_use]
    pub fn with_lanes(mut self, host: LaneHost) -> Self {
        self.view.lanes = Lanes::on(host);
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
    /// frame, the panel hidden too, so the panel knows what recorded meanwhile. A panel that was not drawn since the
    /// last call listens to nothing, and every Preview is off.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if !std::mem::take(&mut self.is_drawn) && (self.follow.is_on() || !self.view.previews.is_empty()) {
            self.stop_listening(ctx);
        }
        self.read(ctx);
    }

    /// Lets every input go at once and turns every Preview off.
    fn stop_listening(&mut self, ctx: &egui::Context) {
        self.follow = Follow::default();
        self.view.previews.clear();
        self.view.lanes.keep(&BTreeSet::new());
        self.is_stale = true;
        self.feed.read_within(ctx, Duration::ZERO);
    }

    /// Reads when something changed and takes the answers of finished commands.
    fn read(&mut self, ctx: &egui::Context) {
        self.strays.poll(ctx);
        let (api, laid) = (&self.api, &mut self.laid);
        let read = || {
            laid.read_begins();
            sw_panels::run(api, Spec::read("record.read"), model::read)
        };
        for done in self.feed.poll(ctx, read) {
            self.finish(done);
        }
        if self.feed.commands_waiting() == 0 {
            self.under_way.clear();
        }
        if let Some(error) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.read_error = Some(error);
        }
        if self.shown.as_ref().is_some_and(|shown| !shown.recorded.is_empty()) {
            self.feed.read_within(ctx, DISK_EVERY.into());
        }
    }

    /// A frame of the panel: what changed, the levels that came, then draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.is_drawn = true;
        self.read(ui.ctx());
        self.hear(ui.ctx());
        let records = self.shown.as_ref().is_some_and(|shown| !shown.recorded.is_empty());
        self.delays.poll(ui.ctx(), records);
        let busy = self.feed.commands_waiting() > 0;
        let stopping = self.under_way.iter().any(|command| command.is_stop);
        let lines = self.unread();
        let mut told = Notices { failures: &mut self.failures, lines, strays: &mut self.strays };
        let Some(shown) = &self.shown else {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                told.draw(ui);
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The inputs of the session"));
            });
            return;
        };
        let mut drawn = Drawn {
            shown,
            delays: &self.delays,
            view: &mut self.view,
            parts: &mut self.parts,
            settings: self.settings,
            busy,
            stopping,
        };
        let ask = if shown.sources.is_empty() {
            let notes = drawn.parts.notes();
            self.way = nothing(ui, shown, (&mut told, &notes)).or(self.way);
            None
        } else {
            inputs(ui, &mut drawn, &mut told)
        };
        self.ticks.follow(&self.view.ticked);
        for ask in self.view.renamed.take().into_iter().chain(ask) {
            self.ask(ask);
        }
    }

    /// Follows the inputs the panel may listen to ([View::hears]) and keeps what was heard.
    fn hear(&mut self, ctx: &egui::Context) {
        let sources = self.shown.as_ref().map_or(&[][..], |shown| &shown.sources);
        self.parts.poll(ctx, sources);
        if self.follow.ran_out() {
            // nobody saw the levels meanwhile
            self.stop_listening(ctx);
        }
        let followed = self.followed();
        // nor does one tell that the system's sound settings changed
        let is_untold = |shown: &Shown| followed.len() < shown.inputs.len() || shown.inputs.values().any(|info| info.sharing.is_some());
        if self.shown.as_ref().is_some_and(is_untold) {
            self.feed.read_within(ctx, UNHEARD_EVERY.into());
        }
        self.view.heard.retain(|key, _| followed.contains(key));
        self.view.lanes.keep(&followed);
        for reading in self.follow.poll(ctx, &self.api, followed, &self.view.previews) {
            let key = Key::of(&reading.source);
            // found and not open: it did not connect, or was disconnected
            if reading.state == InputState::Absent && self.shown.as_ref().is_some_and(|shown| shown.is_closed(&key.role)) {
                self.view.previews.remove(&key);
            }
            self.view.lanes.take(&reading);
            self.view.heard.entry(key).or_default().take(reading);
        }
        for info in self.shown.iter().flat_map(|shown| shown.inputs.values()) {
            let heard = self.view.heard.entry(Key::of(&info.source)).or_default();
            heard.refuse(self.follow.refused(&info.source));
        }
    }

    /// The inputs the panel listens to in this frame.
    fn followed(&self) -> BTreeSet<Key> {
        let Some(shown) = &self.shown else {
            return BTreeSet::new();
        };
        let waits = |info: &InputInfoOwned| self.is_stale && info.listens_when_asked;
        let lacking = shown.lacking();
        let is_heard = |key: &Key, info| self.view.hears(shown, info) && !waits(info) && !lacking.contains(key);
        let heard = shown.inputs.iter().filter(|(key, info)| is_heard(key, info));
        heard.map(|(key, _)| key.clone()).collect()
    }

    /// Why what the panel shows may not be how things are.
    fn unread(&self) -> Vec<(Tone, String)> {
        let read = self.read_error.as_ref().map(|error| (Tone::Crit, format!("The inputs could not be read: {error}")));
        let followed = self.feed.trigger().refused().map(|why| {
            let text = format!("The session's changes are not followed, so this list may be a second old: {why}");
            (Tone::Warn, text)
        });
        let delays = self.delays.unread.clone().map(|why| (Tone::Warn, why));
        read.into_iter().chain(followed).chain(delays).collect()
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
        let (laid, what, is_stop) = (Slot::of(&ask), ask.words(self.shown.as_ref()), matches!(ask, Ask::Stop(_)));
        let (api, told) = (&self.api, what.clone());
        let make = || sw_panels::run(api, Spec::command("record.send"), move |api| model::send(api, told.clone(), ask.clone()));
        if self.feed.send(make).is_ok() {
            self.under_way.push(UnderWay { what, is_stop });
        } else {
            self.fail(&what, format!("{what} was not sent: too many commands wait"));
            if let Some(slot) = laid {
                self.laid.forget(&slot);
            }
        }
    }

    fn finish(&mut self, done: Result<Done, im_promise::Failure<Failed>>) {
        match done {
            Ok(Done::Read(mut shown)) => {
                self.read_error = None;
                self.laid.read_ended(&mut shown);
                if let Some(before) = &self.shown {
                    shown.keep_away(before);
                }
                self.view.follow(self.shown.as_ref(), &shown);
                self.is_stale = false;
                self.ticks.read(&shown, &mut self.view.ticked);
                self.view.untick_lacking(&shown);
                self.shown = Some(shown);
            }
            Ok(Done::Sent { what, laid, records, answer }) => {
                let next = laid.and_then(|slot| self.laid.answered(&slot, answer == Answer::Done));
                if let Some(at) = self.under_way.iter().position(|command| command.what == what) {
                    self.under_way.remove(at);
                }
                self.answered(&what, records, answer);
                if let Some(ask) = next {
                    self.send(ask);
                }
            }
            Err(failure) => {
                self.laid.clear();
                // the answer does not say whose it is
                let sent: Vec<&str> = self.under_way.iter().map(|command| command.what.as_str()).collect();
                let what = if sent.is_empty() {
                    "A command".to_owned()
                } else {
                    sent.join(" or ")
                };
                self.fail(&what, format!("{what} failed: {failure}"));
            }
        }
    }

    /// Tells what the command `what` came to; it was to record `records`, where that was one input alone.
    fn answered(&mut self, what: &str, records: Option<Key>, answer: Answer) {
        let shown = self.shown.as_ref();
        let text = match answer {
            Answer::Done => return self.failures.retain(|failure| failure.what != what),
            Answer::Part { asked, refused } => {
                let text = refusals::partly(shown, asked, &refused);
                return self.tell(what, Tone::Warn, text);
            }
            Answer::NoneOpened(refused) => refusals::none_opened(what, shown, &refused),
            Answer::Failed(error) => format!("{what} failed: {error}"),
        };
        self.take_refusal(records);
        self.fail(what, text);
    }

    /// Shows `text` for the command `what`, which failed.
    fn fail(&mut self, what: &str, text: String) {
        self.tell(what, Tone::Crit, text);
    }

    /// Shows `text` for the command `what`, in place of what it failed with before.
    fn tell(&mut self, what: &str, tone: Tone, text: String) {
        self.failures.retain(|failure| failure.what != what);
        if self.failures.len() == FAILURES_MAX {
            self.failures.remove(0);
        }
        self.failures.push(Failure { what: what.to_owned(), text, tone, is_new: true });
    }

    /// Notes that a recording of `input` alone was refused. While another program has it, that program was asked and did
    /// not give it up, as after Preview, which is not turned on by that.
    fn take_refusal(&mut self, input: Option<Key>) {
        let Some(key) = input else { return };
        let told = self.shown.as_ref().and_then(|shown| shown.inputs.get(&key)).map(|info| info.state);
        let heard = self.view.heard.get(&key).and_then(Heard::last).map(|reading| reading.state);
        if heard.or(told) == Some(InputState::Held) {
            self.view.refused.insert(key);
        }
    }
}

/// What went wrong with the panel's own calls. It scrolls with the list, so it never pushes the inputs out of reach.
struct Notices<'a> {
    failures: &'a mut Vec<Failure>,
    lines: Vec<(Tone, String)>,
    strays: &'a mut Strays,
}

impl Notices<'_> {
    /// Draws each failure with the button that puts it away, a new one scrolled into view, then the other lines.
    fn draw(&mut self, ui: &mut Ui) {
        self.failures.retain_mut(|failure| {
            if std::mem::take(&mut failure.is_new) {
                ui.scroll_to_cursor(Some(Align::Min));
            }
            ve_theme::props::notice(ui, failure.tone, failure.text.as_str());
            !ui.push_id(&failure.what, |ui| ui.add(ActionButton::new(DISMISS, DISMISS_TIP)).clicked()).inner
        });
        for (tone, text) in &self.lines {
            ve_theme::props::notice(ui, *tone, text.as_str());
        }
    }
}

/// The panel without an input: what went wrong, what the session lacks, and why there is none; where a click leads.
fn nothing(ui: &mut Ui, shown: &Shown, (told, notes): (&mut Notices<'_>, &[String])) -> Option<Way> {
    let room = ui.available_height();
    let scrolled = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let top = ui.cursor().top();
        told.draw(ui);
        missing::notices(ui, shown);
        told.strays.ui(ui);
        kinds(ui, notes);
        let left = (room - (ui.cursor().top() - top)).max(EMPTY_HEIGHT_MIN);
        ui.allocate_ui(vec2(ui.available_width(), left), |ui| empty::empty(ui, &shown.nothing)).inner
    });
    scrolled.inner
}

/// The panel with inputs: Record and Stop, which scroll away only in a very low panel, then the inputs, narrow or wide.
fn inputs(ui: &mut Ui, drawn: &mut Drawn<'_>, told: &mut Notices<'_>) -> Option<Ask> {
    if ui.available_height() < LOW {
        let all = |ui: &mut Ui| header::header(ui, drawn).or(listed(ui, drawn, told));
        return ScrollArea::vertical().auto_shrink(false).show(ui, all).inner;
    }
    let ask = header::header(ui, drawn);
    let below = if ui.available_width() >= wide::WIDE_FROM {
        wide::wide(ui, drawn, |ui, drawn| listed(ui, drawn, told))
    } else {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| listed(ui, drawn, told)).inner
    };
    ask.or(below)
}

/// What scrolls: what went wrong, the inputs, and at the end what the session lacks and what is on no tape.
fn listed(ui: &mut Ui, drawn: &mut Drawn<'_>, told: &mut Notices<'_>) -> Option<Ask> {
    told.draw(ui);
    let ask = list::list(ui, drawn);
    missing::notices(ui, drawn.shown);
    told.strays.ui(ui);
    kinds(ui, &drawn.parts.notes());
    ask
}

/// What is said of whole kinds of input, `notes`.
fn kinds(ui: &mut Ui, notes: &[String]) {
    for note in notes {
        ui.muted_label(note.as_str());
    }
}
