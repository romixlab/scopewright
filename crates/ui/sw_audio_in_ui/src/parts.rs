//! What a sound card adds to the Record panel: its set-up, its gain, its technical details and its trouble.
//!
//! [SoundParts] reads each card of the panel as the session's devices and roles change and every few seconds, and
//! keeps it in a [View] per role. The module that draws each part gets that view. What a part asks of a card goes to
//! it as a call, one after the other. Nothing here blocks.

use crate::gain::Draft;
use crate::hardware::Knob;
use crate::knobs::Knobs;
use crate::view::{Form, View};
use crate::{details, gain, hardware, trouble};
use egui::{Context, Ui};
use eventfull_audio_in::StopCauseOwned;
use exact_units::Millis;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_session_api::{ChangeKind, InputState, SourceInfoOwned};
use sw_audio_in::place::Place;
use sw_audio_in::read::SAMPLES;
use sw_audio_in::{Act, Acted, Card, Reach, Readings};
use sw_device_panels::{About, OwnQuestions, PanelApi};
use sw_panels::{Api, Changes, Failed};
use sw_record_ui::{Ask, Help, Input, InputParts, LevelControl, Trouble};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tone, UiExt as _};

/// How often a card is read again while the panel shows: what it says can change at any time.
const REREAD: Millis<u32> = Millis::new(2_000);
/// How often the readings are read while a stream runs and the technical details are open.
const LIVE: Millis<u32> = Millis::new(250);
/// How often a probe's running time is drawn again while it runs.
const PROBING_TICK: Millis<u32> = Millis::new(1_000);
/// How soon a read that failed is tried again.
const RETRY: Millis<u32> = REREAD;
/// [Help::action] of the button that puts away what failed.
const DISMISS_ACTION: &str = "sound.dismiss";

/// The sound cards' part of the Record panel. The product crate hands it to the panel.
pub struct SoundParts {
    /// The caller of the cards' own calls, and the questions before a dangerous one: a card may declare that a write resets
    /// it or loses data, and another endpoint may be one that a project records (DEV-27).
    asks: OwnQuestions,
    /// Each card, by its role.
    cards: BTreeMap<String, CardPart>,
    /// Whether a device has a gain knob, as the person said it.
    knobs: Box<dyn Knobs>,
}

impl SoundParts {
    /// The parts of every sound card over `api`, on a caller that asks.
    pub fn new(api: PanelApi) -> Self {
        Self {
            asks: OwnQuestions::new(api),
            cards: BTreeMap::new(),
            knobs: Box::new(BTreeMap::new()),
        }
    }

    /// Reads and keeps what the person says of the gain knobs in `knobs`. An answer goes before what is known of the card.
    #[must_use]
    pub fn with_knobs(mut self, knobs: Box<dyn Knobs>) -> Self {
        self.knobs = knobs;
        self
    }

    /// The card of `source` and what the person said of its knob, once the panel polled it.
    fn part(&self, source: &SourceInfoOwned) -> Option<(&CardPart, Option<bool>)> {
        let part = self.cards.get(source.source.role.0.as_str())?;
        let told = part.shown().and_then(|card| self.knobs.of(&card.probe.endpoint.id));
        Some((part, told))
    }
}

impl InputParts for SoundParts {
    fn claims(&self, source: &SourceInfoOwned) -> bool {
        source.source.path.as_str() == SAMPLES
    }

    fn poll(&mut self, ctx: &Context, inputs: &[&SourceInfoOwned]) {
        self.asks.poll(ctx, self.cards.values().any(CardPart::is_sent));
        let is_shown = |role: &str| inputs.iter().any(|input| input.source.role.0.as_str() == role);
        self.cards.retain(|role, part| is_shown(role) || part.is_kept());
        // what was asked of a card that left the list still goes out
        for (_, part) in self.cards.iter_mut().filter(|(role, part)| !is_shown(role) && part.is_asking()) {
            part.poll(ctx, self.asks.api());
        }
        for input in inputs {
            let role = input.source.role.0.as_str();
            let part = self.cards.entry(role.to_owned()).or_insert_with(|| CardPart::new(self.asks.api(), role));
            part.poll(ctx, self.asks.api());
        }
    }

    fn set_up(&mut self, ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
        let part = self.cards.get_mut(input.source.source.role.0.as_str())?;
        let Some(id) = part.shown().map(|card| card.probe.endpoint.id.clone()) else {
            match &part.view.reached {
                Some(Err(why)) => ui.muted_label(format!("The sound card cannot be read: {why}")),
                Some(Ok(Reach::Unasked)) => {
                    ui.muted_label("The card was not asked for its gain, driver and rates yet: Show rates asks it.")
                }
                Some(Ok(_)) => ui.muted_label("No sound card is connected: its gain and set-up show once it is."),
                None => ui.muted_label("Reading the sound card…"),
            };
            return None;
        };
        let before = self.knobs.of(&id);
        let mut told = before;
        let asked = part.set_up(ui, &mut told, input.off);
        for act in asked {
            part.send(self.asks.api(), act);
        }
        if told != before {
            self.knobs.keep(&id, told);
        }
        None
    }

    fn details(&mut self, ui: &mut Ui, input: Input<'_>) {
        let Some(part) = self.cards.get_mut(input.source.source.role.0.as_str()) else {
            return;
        };
        part.details_drawn = true;
        if let Some(card) = part.shown() {
            hardware::container(ui, card);
        }
        let asked = details::details(ui, &part.view, input);
        part.ask(self.asks.api(), asked);
    }

    fn trouble(&self, input: Input<'_>) -> Vec<Trouble> {
        let Some((part, told)) = self.part(input.source) else {
            return Vec::new();
        };
        let knob = part.shown().and_then(|card| gain::has_knob(card, told));
        let mut lines = gain::trouble(&part.view, knob, input.off);
        // the panel itself offers the devices that may go on with a recording that waits
        let waits = input.info.is_some_and(|info| info.state == InputState::Waiting);
        if !waits || part.view.card().is_some() {
            lines.extend(trouble::trouble(&part.view, input.off));
        }
        lines.extend(part.unread());
        lines.extend(part.failed());
        lines
    }

    fn question(&mut self, ui: &mut Ui, input: Input<'_>) {
        let role = input.source.source.role.0.as_str();
        let waits = self.cards.get(role).is_some_and(CardPart::is_sent);
        self.asks.ui(ui, About::role(role), waits);
    }

    fn act(&mut self, input: Input<'_>, action: &'static str) {
        let Some(part) = self.cards.get_mut(input.source.source.role.0.as_str()) else {
            return;
        };
        if action == DISMISS_ACTION {
            (part.view.last, part.failing) = (None, None);
            return;
        }
        for act in gain::act(&part.view, action, input.off) {
            part.send(self.asks.api(), act);
        }
        let asked = trouble::act(&part.view, action, input.off);
        part.ask(self.asks.api(), asked);
    }

    fn level_control(&self, source: &SourceInfoOwned) -> LevelControl {
        let known = self.part(source).and_then(|(part, told)| part.shown().map(|card| (card, told)));
        known.map_or(LevelControl::Unknown, |(card, told)| gain::control(card, gain::has_knob(card, told)))
    }
}

/// The state of a card a read began in. A call that was answered since, or another device, makes the read stale.
type Epoch = Arc<()>;

/// What a read or a call came to.
enum Done {
    /// The card as read, and where its role stands among the PC's endpoints.
    Card(Epoch, Result<Reach, String>, Result<Place, String>),
    /// Its readings as read; `None` while the role has no device.
    Readings(Epoch, Box<Result<Option<Readings>, String>>),
    /// A call, by name, answered.
    Acted(&'static str, Result<Acted, String>),
}

/// One card of the panel: what was read of it, what the person edits, and the calls on their way.
struct CardPart {
    cards: Feed<Done, Failed, Changes>,
    live: Feed<Done, Failed>,
    view: View,
    form: Form,
    draft: Draft,
    /// What the person asked of the card, until the call before it is answered; the newest of each name.
    queue: VecDeque<Act>,
    /// The state the reads that begin now begin in.
    epoch: Epoch,
    /// The name of the call whose failure [View::last] holds.
    failing: Option<&'static str>,
    /// Why the readings did not come, until they do.
    unread: Option<String>,
    /// The egui time of the last frame.
    now: f64,
    /// The egui time a probe was sent at, while it runs.
    probing_since: Option<f64>,
    /// Whether the technical details were drawn since the last [CardPart::poll].
    details_drawn: bool,
}

/// Whether `what` may change a card.
fn follows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Sources)
}

/// Whether `new` takes the place of `held`, which was not sent yet: the newest of each name counts. A gain of one
/// channel replaces that channel's alone, a master gain all of them.
fn replaces(new: &Act, held: &Act) -> bool {
    match (new, held) {
        (Act::Gain { channel: Some(new), .. }, Act::Gain { channel, .. }) => *channel == Some(*new),
        _ => new.name() == held.name(),
    }
}

/// Notes in `kept` that its stream ended with its device, unless it told an end itself.
fn end(kept: &mut Readings) {
    if let Some(counters) = &mut kept.counters {
        counters.stopped.get_or_insert(StopCauseOwned::DeviceGone);
    }
}

impl CardPart {
    /// The card of `role` over `api`, not read yet.
    fn new(api: &Api, role: &str) -> Self {
        Self {
            cards: sw_panels::following(api.clone(), follows),
            live: Feed::new(REREAD.into()),
            view: View { role: role.to_owned(), ..View::default() },
            form: Form::default(),
            draft: Draft::default(),
            queue: VecDeque::new(),
            epoch: Epoch::default(),
            failing: None,
            unread: None,
            now: 0.0,
            probing_since: None,
            details_drawn: false,
        }
    }

    /// Whether a call is on its way to the card.
    fn is_sent(&self) -> bool {
        self.cards.commands_waiting() > 0
    }

    /// Whether something the person asked has not been answered.
    fn is_asking(&self) -> bool {
        !self.queue.is_empty() || self.is_sent()
    }

    /// Whether it stays while its card is not listed: with what the person asked and what they type.
    fn is_kept(&self) -> bool {
        self.is_asking() || self.form.editing
    }

    /// The card, or as it was last seen while its device is away.
    fn shown(&self) -> Option<&Card> {
        self.view.card().or(self.view.seen.as_ref())
    }

    /// Takes the answers that came, starts the reads that are due and sends the next call that waits.
    fn poll(&mut self, ctx: &Context, api: &Api) {
        self.now = ctx.input(|input| input.time);
        let role = self.view.role.clone();
        let card = {
            let (role, epoch) = (role.clone(), self.epoch.clone());
            move |api: sw_api::Caller| {
                let (role, epoch) = (role.clone(), epoch.clone());
                sw_panels::answered(async move {
                    let place = sw_audio_in::place::place(api.clone(), role.clone()).await;
                    Done::Card(epoch, sw_audio_in::read::card(api, role).await, place)
                })
            }
        };
        let epoch = self.epoch.clone();
        let readings = move |api| {
            let (role, epoch) = (role.clone(), epoch.clone());
            sw_panels::answered(async move { Done::Readings(epoch, Box::new(sw_audio_in::read::readings(api, role).await)) })
        };
        let waiting = self.cards.commands_waiting();
        let mut done = self.cards.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.card"), card));
        done.extend(self.live.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.readings"), readings)));
        if self.cards.commands_waiting() < waiting {
            // A read that ended in this frame began before the answer.
            self.epoch = Epoch::default();
        }
        for done in done {
            self.finish(ctx, done);
        }
        self.failed_reads(ctx);
        if self.cards.commands_waiting() == 0 {
            self.view.waiting = None;
            self.send_next(api);
        }
        self.view.probing = self.probing_since.map(|since| self.now - since);
        if self.probing_since.is_some() {
            ctx.request_repaint_after(PROBING_TICK.into());
        }
        self.details_drawn = false;
    }

    /// Notes the reads that failed as a whole, and has them tried again.
    fn failed_reads(&mut self, ctx: &Context) {
        if let Some(why) = sw_panels::failed_read(&mut self.cards, ctx, RETRY) {
            self.view.reached = Some(Err(why));
        }
        if let Some(why) = sw_panels::failed_read(&mut self.live, ctx, RETRY) {
            self.unread = Some(why);
        }
    }

    /// Draws the gain, the mute and what stands on the device; what the person asked. Whether the device has a knob,
    /// once clicked, goes to `told`.
    fn set_up(&mut self, ui: &mut Ui, told: &mut Option<bool>, off: Option<&str>) -> Vec<Act> {
        let Some(card) = self.view.card().or(self.view.seen.as_ref()) else {
            return Vec::new();
        };
        let has = gain::has_knob(card, *told);
        let mut asked = gain::gain(ui, (&self.view, card), (has, &mut self.draft), off);
        let away = gain::away(&self.view);
        let knob = Knob { has, off: away.as_deref().or(off) };
        // A note left by a click on the gain: both count.
        asked.extend(hardware::hardware(ui, card, (&mut self.form, told), knob));
        asked
    }

    /// The lines about what cannot be read now; they go once it can. A card never seen says so in its set-up.
    fn unread(&self) -> impl Iterator<Item = Trouble> {
        let line = |text| Trouble { tone: Tone::Warn, text, help: None };
        let card = gain::unreadable(&self.view).filter(|_| self.view.seen.is_some());
        let readings = self.unread.as_ref().map(|why| format!("The readings did not come: {why}"));
        card.into_iter().chain(readings).map(line)
    }

    /// The line about the last request that failed.
    fn failed(&self) -> Option<Trouble> {
        let why = self.view.last.as_ref()?.as_ref().err()?;
        let help = Help {
            action: DISMISS_ACTION,
            label: "Dismiss".to_owned(),
            tip: "Puts this line away".to_owned(),
            off: None,
        };
        Some(Trouble { tone: Tone::Warn, text: why.clone(), help: Some(help) })
    }

    /// Does what a part `asked`.
    fn ask(&mut self, api: &Api, asked: Option<Act>) {
        if let Some(act) = asked {
            self.send(api, act);
        }
    }

    /// Keeps what the call `name` came to. A failure stays until it is dismissed or the same call succeeds.
    fn tell(&mut self, name: &'static str, came: Result<String, String>) {
        if came.is_ok() && self.failing.is_some_and(|failing| failing != name) {
            return;
        }
        self.failing = came.is_err().then_some(name);
        self.view.last = Some(came);
    }

    /// Sends `act` to the card once the calls before it are answered; it replaces what waits for the same.
    fn send(&mut self, api: &Api, act: Act) {
        self.queue.retain(|held| !replaces(&act, held));
        self.queue.push_back(act);
        if self.cards.commands_waiting() == 0 {
            self.send_next(api);
        }
    }

    /// Sends the call that waits longest.
    fn send_next(&mut self, api: &Api) {
        let Some(act) = self.queue.pop_front() else {
            return;
        };
        let (role, name, probe) = (self.view.role.clone(), act.name(), act == Act::Probe);
        let sent = self.cards.send(|| {
            sw_panels::spawn(api, name, move |caller| {
                sw_panels::answered(async move { Done::Acted(name, sw_audio_in::act::act(caller, role, act).await) })
            })
        });
        match sent {
            Ok(()) => {
                self.view.waiting = Some(name);
                if probe {
                    self.probing_since = Some(self.now);
                }
            }
            Err(_full) => self.tell(name, Err("Not sent: too many requests wait".to_owned())),
        }
    }

    /// Whether a read that began in `epoch` still tells how the card is.
    fn is_fresh(&self, epoch: &Epoch) -> bool {
        Arc::ptr_eq(epoch, &self.epoch)
    }

    /// Takes what a read or a call came to. A stale read is made again.
    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Card(epoch, ..)) if !self.is_fresh(&epoch) => self.cards.read_within(ctx, Duration::ZERO),
            Ok(Done::Readings(epoch, _)) if !self.is_fresh(&epoch) => self.live.read_within(ctx, Duration::ZERO),
            Ok(Done::Card(_, reached, place)) => {
                if let Ok(Reach::Up(card)) = &reached {
                    self.follow(card);
                }
                self.view.reached = Some(reached);
                self.view.place = Some(place);
                self.cards.read_within(ctx, REREAD.into());
            }
            Ok(Done::Readings(_, read)) => self.read(ctx, *read),
            Ok(Done::Acted(name, acted)) => self.acted(ctx, name, acted),
            Err(failure) => {
                self.probing_since = None;
                self.tell(self.view.waiting.unwrap_or_default(), Err(format!("A request failed: {failure}")));
                self.cards.read_within(ctx, Duration::ZERO);
            }
        }
    }

    /// Follows `card` as read; what the person edits or waits for stays.
    fn follow(&mut self, card: &Card) {
        let was = self.view.seen.as_ref().map(|seen| &seen.probe.endpoint.id);
        if was.is_some_and(|was| *was != card.probe.endpoint.id) {
            // Readings on their way are the other device's.
            self.epoch = Epoch::default();
            self.view.readings = None;
            (self.form, self.draft) = (Form::of(card), Draft::default());
        }
        if self.cards.commands_waiting() == 0 && self.queue.is_empty() {
            self.draft.follow();
            self.form.sent = None;
            if !self.form.editing {
                self.form = Form::of(card);
            }
        }
        self.view.seen = Some(card.clone());
    }

    /// The readings as read: they replace the kept ones once they hold a stream's counters. A card that is away or
    /// was opened anew has none, so the stream of the kept ones ended.
    fn read(&mut self, ctx: &Context, read: Result<Option<Readings>, String>) {
        let mut next = REREAD;
        self.unread = read.as_ref().err().cloned();
        match read {
            Ok(Some(readings)) if readings.counters.is_some() => {
                if readings.running() && self.details_drawn {
                    next = LIVE;
                }
                self.view.readings = Some(readings);
            }
            Ok(_) => {
                if let Some(kept) = &mut self.view.readings {
                    end(kept);
                }
            }
            Err(_) => {}
        }
        self.live.read_within(ctx, next.into());
    }

    /// Takes what the card answered to the call `name`, and reads it again at once.
    fn acted(&mut self, ctx: &Context, name: &'static str, acted: Result<Acted, String>) {
        if name == Act::Probe.name() {
            self.probing_since = None;
        }
        if acted == Ok(Acted::Bound) {
            // What failed was about the device before.
            (self.view.seen, self.view.readings, self.failing) = (None, None, None);
        }
        let came = acted.map(|acted| match acted {
            Acted::Probed(probe) => format!("Probed: {} formats taken of {} asked", probe.formats.len(), probe.asked.get()),
            Acted::Set | Acted::Recording | Acted::Stopped | Acted::Bound => "Done".to_owned(),
        });
        self.tell(name, came);
        self.cards.read_within(ctx, Duration::ZERO);
        self.live.read_within(ctx, Duration::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::{Container, CountersOwned, Format, Gain, Mode, StreamInfoOwned, UMC202HD_ID};
    use exact_units::{Count, Index, Nanos};
    use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

    /// The readings of a stream that ended for `stopped`; `None` while it runs.
    fn readings(stopped: Option<StopCauseOwned>) -> Readings {
        let counters = CountersOwned {
            info: StreamInfoOwned {
                mode: Mode::Exclusive,
                endpoint: UMC202HD_ID.to_owned(),
                format: Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3),
                period: Nanos::new(10_000_000),
                buffer: Count::new(1_920),
                backend: "fake".to_owned(),
                realtime: true,
            },
            started: None,
            blocks: Count::new(0),
            frames: Count::new(0),
            position: None,
            start_offset: None,
            queued: None,
            gaps: Count::new(0),
            gaps_flagged: Count::new(0),
            frames_lost: Count::new(0),
            overruns: Count::new(0),
            overrun_frames: Count::new(0),
            stalls: Count::new(0),
            state_changes: Count::new(0),
            events_lost: Count::new(0),
            padding_marks: Count::new(0),
            silent_blocks: Count::new(0),
            timestamp_errors: Count::new(0),
            stopped,
        };
        Readings { counters: Some(counters), ..Readings::default() }
    }

    #[test]
    fn a_stream_whose_device_went_runs_no_more() {
        let mut kept = readings(None);
        assert!(kept.running());
        end(&mut kept);
        assert!(!kept.running(), "its numbers stay, its stream does not");

        let mut stopped = readings(Some(StopCauseOwned::Caller));
        end(&mut stopped);
        assert_eq!(stopped, readings(Some(StopCauseOwned::Caller)), "a stream that was stopped keeps its cause");
    }

    /// The sound card's part over a session of its own, not read yet, and that session.
    fn part() -> (sw_record_testkit::Bench, CardPart) {
        let bench = sw_record_testkit::Bench::new();
        let (runtime, _manual) = Runtime::manual(Wake::None, Settings::default());
        let part = CardPart::new(&bench.api.clone().promises(runtime), sw_record_testkit::SOUND);
        (bench, part)
    }

    #[test]
    fn a_card_that_left_the_list_keeps_what_is_being_typed() {
        let bench = sw_record_testkit::Bench::new();
        let (runtime, _manual) = Runtime::manual(Wake::None, Settings::default());
        let mut parts = SoundParts::new(PanelApi::asking_all_on(&bench.commands, runtime));
        for role in ["typed", "idle"] {
            parts.cards.insert(role.to_owned(), CardPart::new(parts.asks.api(), role));
        }
        parts.cards.get_mut("typed").expect("just put in").form.editing = true;

        parts.poll(&Context::default(), &[]);
        assert_eq!(parts.cards.keys().collect::<Vec<_>>(), ["typed"], "a card that left with nothing to keep is let go");
        parts.cards.get_mut("typed").expect("kept").form.editing = false;
        parts.poll(&Context::default(), &[]);
        assert!(parts.cards.is_empty());
    }

    #[test]
    fn a_read_that_began_before_an_answer_is_not_taken() {
        let (_bench, mut part) = part();
        let ctx = Context::default();
        let read = |epoch: &Epoch| Ok(Done::Card(epoch.clone(), Ok(Reach::Absent), Err("not read".to_owned())));

        let before = std::mem::take(&mut part.epoch);
        part.finish(&ctx, read(&before));
        assert_eq!(part.view.reached, None, "it tells of the card as it was before the call");
        let now = part.epoch.clone();
        part.finish(&ctx, read(&now));
        assert_eq!(part.view.reached, Some(Ok(Reach::Absent)));
    }

    #[test]
    fn a_failure_stays_until_the_same_call_succeeds() {
        let (_bench, mut part) = part();
        part.tell("gain", Err("refused".to_owned()));
        part.tell("mute", Ok("Done".to_owned()));
        assert_eq!(part.failed().map(|line| line.text).as_deref(), Some("refused"));
        part.tell("gain", Ok("Done".to_owned()));
        assert!(part.failed().is_none(), "the gain is set now");
    }

    #[test]
    fn a_gain_replaces_what_waits_for_the_same_channels() {
        let gain = |channel: Option<u16>| Act::Gain {
            gain: Gain::try_new(0.0).expect("finite"),
            channel: channel.map(Index::new),
        };
        assert!(replaces(&gain(Some(1)), &gain(Some(1))));
        assert!(!replaces(&gain(Some(1)), &gain(Some(0))), "each channel has its own");
        assert!(!replaces(&gain(Some(1)), &gain(None)), "the master gain goes first");
        assert!(replaces(&gain(None), &gain(Some(1))), "the master gain sets every channel");
        assert!(!replaces(&gain(None), &Act::Mute(true)));
    }
}
