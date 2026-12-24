//! What a sound card adds to the Record panel: its set-up, its gain, its technical details and its trouble.
//!
//! [SoundParts] reads each card of the panel as the session's devices and roles change and every few seconds, and
//! keeps it in a [View] per role. The module that draws each part gets that view. What a part asks of a card goes to
//! it as a call, one after the other. Nothing here blocks.

use crate::gain::Draft;
use crate::hardware::Knob;
use crate::system::{self, Opening, Page};
use crate::view::{Asked, Form, View};
use crate::{details, gain, hardware, trouble};
use egui::{Context, Ui};
use eventfull_audio_in::StopCauseOwned;
use exact_units::Millis;
use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;
use sw_api::sw_session_api::{ChangeKind, SourceInfoOwned};
use sw_audio_in::place::Place;
use sw_audio_in::read::SAMPLES;
use sw_audio_in::{Act, Acted, Card, Reach, Readings};
use sw_panels::{Api, Changes, Failed};
use sw_record_ui::{Ask, Help, Input, InputParts, LevelControl, Trouble};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tone, UiExt as _};

/// How often a card is read again while the panel shows: what it says can change at any time.
const REREAD: Millis<u32> = Millis::new(2_000);
/// How often the readings are read while a stream runs and the technical details are open.
const LIVE: Millis<u32> = Millis::new(250);
/// How often the panel looks whether a settings page opened, while its starter runs.
const OPENING_TICK: Millis<u32> = Millis::new(100);
/// How often a probe's running time is drawn again while it runs.
const PROBING_TICK: Millis<u32> = Millis::new(1_000);
/// [Help::action] of the button that puts away what failed.
const DISMISS_ACTION: &str = "sound.dismiss";

/// Told when the person says whether a device has a gain knob: the endpoint's id and the answer, `None` once it is
/// taken back.
type KnobTold = Box<dyn FnMut(&str, Option<bool>)>;

/// The sound cards' part of the Record panel. The product crate hands it to the panel.
pub struct SoundParts {
    /// The command API behind its gate, for the cards' own calls.
    api: Api,
    /// Each card, by its role.
    cards: BTreeMap<String, CardPart>,
    /// Whether a device has a gain knob, as the person said it, by the endpoint's id.
    knobs: BTreeMap<String, bool>,
    /// Who keeps what the person says of a knob.
    knob_told: KnobTold,
}

impl SoundParts {
    /// The parts of every sound card over `api`.
    pub fn new(api: Api) -> Self {
        Self {
            api,
            cards: BTreeMap::new(),
            knobs: BTreeMap::new(),
            knob_told: Box::new(|_, _| {}),
        }
    }

    /// Starts from `knobs`, whether each device has a gain knob by its endpoint's id, as the person said it before,
    /// and tells `told` of each new answer. An answer goes before what is known of the card.
    #[must_use]
    pub fn with_knobs(mut self, knobs: BTreeMap<String, bool>, told: impl FnMut(&str, Option<bool>) + 'static) -> Self {
        self.knobs = knobs;
        self.knob_told = Box::new(told);
        self
    }

    /// The card of `source` and what the person said of its knob, once the panel polled it.
    fn part(&self, source: &SourceInfoOwned) -> Option<(&CardPart, Option<bool>)> {
        let part = self.cards.get(source.source.role.0.as_str())?;
        let told = part.shown().and_then(|card| self.knobs.get(&card.probe.endpoint.id)).copied();
        Some((part, told))
    }
}

impl InputParts for SoundParts {
    fn claims(&self, source: &SourceInfoOwned) -> bool {
        source.source.path.as_str() == SAMPLES
    }

    fn poll(&mut self, ctx: &Context, inputs: &[&SourceInfoOwned]) {
        self.cards.retain(|role, _| inputs.iter().any(|input| input.source.role.0.as_str() == role));
        for input in inputs {
            let role = input.source.role.0.as_str();
            let part = self.cards.entry(role.to_owned()).or_insert_with(|| CardPart::new(&self.api, role));
            part.poll(ctx, &self.api);
        }
    }

    fn set_up(&mut self, ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
        let part = self.cards.get_mut(input.source.source.role.0.as_str())?;
        let Some(id) = part.shown().map(|card| card.probe.endpoint.id.clone()) else {
            match &part.view.reached {
                Some(Err(why)) => ui.muted_label(format!("The sound card cannot be read: {why}")),
                Some(Ok(_)) => ui.muted_label("No sound card is connected: its gain and set-up show once it is."),
                None => ui.muted_label("Reading the sound card…"),
            };
            return None;
        };
        let before = self.knobs.get(&id).copied();
        let mut told = before;
        let asked = part.set_up(ui, &mut told, input.off);
        if let Some(act) = asked {
            part.send(&self.api, act);
        }
        if told != before {
            (self.knob_told)(&id, told);
            match told {
                Some(has) => self.knobs.insert(id, has),
                None => self.knobs.remove(&id),
            };
        }
        None
    }

    fn details(&mut self, ui: &mut Ui, input: Input<'_>) {
        let Some(part) = self.cards.get_mut(input.source.source.role.0.as_str()) else {
            return;
        };
        part.details_drawn = true;
        let asked = details::details(ui, &part.view, input);
        part.ask(&self.api, asked);
    }

    fn trouble(&self, input: Input<'_>) -> Vec<Trouble> {
        let Some((part, told)) = self.part(input.source) else {
            return Vec::new();
        };
        let knob = part.shown().and_then(|card| gain::has_knob(card, told));
        let mut lines = gain::trouble(&part.view, knob, input.off);
        lines.extend(trouble::trouble(&part.view));
        lines.extend(part.failed());
        lines
    }

    fn act(&mut self, input: Input<'_>, action: &'static str) {
        let Some(part) = self.cards.get_mut(input.source.source.role.0.as_str()) else {
            return;
        };
        if action == DISMISS_ACTION {
            part.view.last = None;
            return;
        }
        let asked = gain::act(action, input.off).map(Asked::Act);
        let asked = asked.or_else(|| trouble::act(&part.view, action));
        part.ask(&self.api, asked);
    }

    fn level_control(&self, source: &SourceInfoOwned) -> LevelControl {
        let known = self.part(source).and_then(|(part, told)| part.shown().map(|card| (card, told)));
        known.map_or(LevelControl::Unknown, |(card, told)| gain::control(card, gain::has_knob(card, told)))
    }
}

/// What a read or a call came to.
enum Done {
    /// The card as read, and where its role stands among the PC's endpoints.
    Card(Result<Reach, String>, Result<Place, String>),
    /// Its readings as read; `None` while the role has no device.
    Readings(Box<Result<Option<Readings>, String>>),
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
    /// The egui time of the last frame.
    now: f64,
    /// The egui time a probe was sent at, while it runs.
    probing_since: Option<f64>,
    /// The settings page being opened, until its starter ends.
    opening: Option<(Page, Opening)>,
    /// Whether the technical details were drawn since the last [CardPart::poll].
    details_drawn: bool,
}

/// Whether `what` may change a card.
fn follows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Sources)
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
            now: 0.0,
            probing_since: None,
            opening: None,
            details_drawn: false,
        }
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
            let role = role.clone();
            move |api: sw_api::Caller| {
                let role = role.clone();
                sw_panels::answered(async move {
                    let place = sw_audio_in::place::place(api.clone(), role.clone()).await;
                    Done::Card(sw_audio_in::read::card(api, role).await, place)
                })
            }
        };
        let readings = move |api| {
            let role = role.clone();
            sw_panels::answered(async move { Done::Readings(Box::new(sw_audio_in::read::readings(api, role).await)) })
        };
        let mut done = self.cards.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.card"), card));
        done.extend(self.live.poll(ctx, || sw_panels::run(api, Spec::read("audio-input.readings"), readings)));
        for done in done {
            self.finish(ctx, done);
        }
        if self.cards.commands_waiting() == 0 {
            self.view.waiting = None;
            self.send_next(api);
        }
        self.view.probing = self.probing_since.map(|since| self.now - since);
        if self.probing_since.is_some() {
            ctx.request_repaint_after(PROBING_TICK.into());
        }
        self.opened(ctx);
        self.details_drawn = false;
    }

    /// Draws the gain, the mute, the samples' container and what stands on the device; what the person asked. Whether
    /// the device has a knob, once clicked, goes to `told`.
    fn set_up(&mut self, ui: &mut Ui, told: &mut Option<bool>, off: Option<&str>) -> Option<Act> {
        let card = self.view.card().or(self.view.seen.as_ref())?;
        let has = gain::has_knob(card, *told);
        hardware::container(ui, card);
        let level = gain::gain(ui, (&self.view, card), (has, &mut self.draft), off);
        let away = self.view.card().is_none().then_some(gain::AWAY);
        let knob = Knob { has, off: away.or(off) };
        let setup = hardware::hardware(ui, card, (&mut self.form, told), knob);
        if let (Some(_), Some(setup)) = (&level, &setup) {
            // A note left by a click on the gain: both count.
            self.queue.push_back(setup.clone());
        }
        level.or(setup)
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
    fn ask(&mut self, api: &Api, asked: Option<Asked>) {
        match asked {
            Some(Asked::Act(act)) => self.send(api, act),
            Some(Asked::Open(page)) => match system::open(page) {
                Ok(opening) => self.opening = Some((page, opening)),
                Err(why) => self.view.last = Some(Err(format!("{} did not open: {why}", page.uri()))),
            },
            None => {}
        }
    }

    /// Sends `act` to the card once the calls before it are answered; it replaces one of its name that waits.
    fn send(&mut self, api: &Api, act: Act) {
        self.queue.retain(|held| held.name() != act.name());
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
            Err(_full) => self.view.last = Some(Err("Not sent: too many requests wait".to_owned())),
        }
    }

    /// Takes what opening a settings page came to, once its starter ended.
    fn opened(&mut self, ctx: &Context) {
        let Some((page, opening)) = &self.opening else {
            return;
        };
        let came = match opening.try_recv() {
            Ok(came) => came,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(OPENING_TICK.into());
                return;
            }
            Err(TryRecvError::Disconnected) => Err("its thread ended without a word".to_owned()),
        };
        let uri = page.uri();
        self.view.last = Some(came.map(|()| format!("Opened {uri}")).map_err(|why| format!("{uri} did not open: {why}")));
        self.opening = None;
    }

    /// Takes what a read or a call came to.
    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Card(reached, place)) => {
                if let Ok(Reach::Up(card)) = &reached {
                    self.follow(card);
                }
                self.view.reached = Some(reached);
                self.view.place = Some(place);
                self.cards.read_within(ctx, REREAD.into());
            }
            Ok(Done::Readings(read)) => self.read(ctx, *read),
            Ok(Done::Acted(name, acted)) => self.acted(ctx, name, acted),
            Err(failure) => {
                self.probing_since = None;
                self.view.last = Some(Err(format!("A request failed: {failure}")));
            }
        }
    }

    /// Follows `card` as read; what the person edits or waits for stays.
    fn follow(&mut self, card: &Card) {
        let was = self.view.seen.as_ref().map(|seen| &seen.probe.endpoint.id);
        if was.is_some_and(|was| *was != card.probe.endpoint.id) {
            self.view.readings = None;
            (self.form, self.draft) = (Form::of(card), Draft::default());
        }
        if self.cards.commands_waiting() == 0 && self.queue.is_empty() {
            self.draft.follow();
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
            Err(why) => self.view.last = Some(Err(format!("The readings did not come: {why}"))),
        }
        self.live.read_within(ctx, next.into());
    }

    /// Takes what the card answered to the call `name`, and reads it again at once.
    fn acted(&mut self, ctx: &Context, name: &'static str, acted: Result<Acted, String>) {
        if name == Act::Probe.name() {
            self.probing_since = None;
        }
        if acted == Ok(Acted::Bound) {
            (self.view.seen, self.view.readings) = (None, None);
        }
        self.view.last = Some(acted.map(|acted| match acted {
            Acted::Probed(probe) => format!("Probed: {} formats taken of {} asked", probe.formats.len(), probe.asked.get()),
            Acted::Set | Acted::Recording | Acted::Stopped | Acted::Bound => "Done".to_owned(),
        }));
        self.cards.read_within(ctx, Duration::ZERO);
        self.live.read_within(ctx, Duration::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_audio_in::{Container, CountersOwned, Format, StreamInfoOwned, UMC202HD_ID};
    use exact_units::{Count, Nanos};

    /// The readings of a stream that ended for `stopped`; `None` while it runs.
    fn readings(stopped: Option<StopCauseOwned>) -> Readings {
        let counters = CountersOwned {
            info: StreamInfoOwned {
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
}
