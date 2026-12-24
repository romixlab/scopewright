//! The panel: reads the card of its role as the session's devices and roles change and every few seconds, and its
//! readings every few seconds, four times a second while it records, its level bars moving with the card's live
//! stream; sends what the person asks as calls; opens the system's settings pages. Never blocks.

use crate::meters::Meters;
use crate::system::{self, Opening, Page};
use crate::view::{self, Asked, Form, View};
use egui::Ui;
use eventfull_audio_in::Format;
use exact_units::Millis;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_audio_in::place::Place;
use sw_audio_in::{Act, Acted, Phase, Reach, Readings};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};

/// How often the card is read again while the panel shows: what it says can change at any time.
const REREAD: Millis<u32> = Millis::new(2_000);

/// How often the readings are read while the card records.
const LIVE: Millis<u32> = Millis::new(250);

/// How often the panel looks whether a settings page opened, while its starter runs.
const OPENING_TICK: Millis<u32> = Millis::new(100);

/// How often the probe's running time is drawn again while it runs.
const PROBING_TICK: Millis<u32> = Millis::new(1_000);

/// What a read or a call came to.
enum Done {
    /// The card as read, and where its role stands among the PC's endpoints.
    Card(Result<Reach, String>, Result<Place, String>),
    /// Its readings as read; `None` while the role has no device.
    Readings(Box<Result<Option<Readings>, String>>),
    /// A call, by name, answered.
    Acted(&'static str, Result<Acted, String>),
}

/// The audio input panel of the sound card of one role.
pub struct AudioInPanel {
    api: Api,
    cards: Feed<Done, Failed, Changes>,
    live: Feed<Done, Failed>,
    meters: Meters,
    view: View,
    form: Form,
    /// The egui time a probe was asked at, while it runs.
    probing_since: Option<f64>,
    /// The settings page being opened, until its starter ends.
    opening: Option<(Page, Opening)>,
}

impl AudioInPanel {
    /// The panel of the card of `role` over `api`, the command API behind its gate.
    pub fn new(api: Api, role: String) -> Self {
        let cards = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Sources));
        let view = View { role, ..View::default() };
        Self {
            api,
            cards,
            live: Feed::new(REREAD.into()),
            meters: Meters::default(),
            view,
            form: Form::default(),
            probing_since: None,
            opening: None,
        }
    }

    /// The endpoint's name, as last seen.
    pub fn endpoint_name(&self) -> Option<String> {
        self.view.card().or(self.view.seen.as_ref()).map(|card| card.probe.endpoint.name.clone())
    }

    /// Where the card stands.
    pub fn phase(&self) -> Phase {
        self.view.phase()
    }

    /// The format the card asks for, as last read.
    pub fn format_set(&self) -> Option<Format> {
        self.view.card().and_then(|card| card.format)
    }

    /// How many notices the card gave at the last read.
    pub fn notices(&self) -> usize {
        self.view.card().map_or(0, |card| card.notices.len())
    }

    /// A frame: takes the answers that came, draws the panel, and sends what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let role = self.view.role.clone();
        let api = &self.api;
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
        let mut done = self.cards.poll(&ctx, || sw_panels::run(api, Spec::read("audio-input.card"), card));
        let readings = move |api| {
            let role = role.clone();
            sw_panels::answered(async move { Done::Readings(Box::new(sw_audio_in::read::readings(api, role).await)) })
        };
        done.extend(self.live.poll(&ctx, || sw_panels::run(api, Spec::read("audio-input.readings"), readings)));
        for done in done {
            self.finish(&ctx, done);
        }
        if self.cards.commands_waiting() == 0 {
            self.view.waiting = None;
        }
        let now = sw_panels::across::time(&ctx);
        self.view.probing = self.probing_since.map(|since| now - since);
        if self.probing_since.is_some() {
            ctx.request_repaint_after(PROBING_TICK.into());
        }
        self.view.bars = self.meters.advance(&ctx, self.view.readings.as_ref());
        if let Some(why) = self.meters.failure() {
            self.view.last = Some(Err(format!("The level bars move only as the readings come: {why}")));
        }
        let asked = view::draw(ui, &self.view, &mut self.form);
        self.meters.follow(&ctx, &self.api, &self.view);
        match asked {
            Some(Asked::Act(act)) => self.send(now, act),
            Some(Asked::Open(page)) => match system::open(page) {
                Ok(opening) => self.opening = Some((page, opening)),
                Err(why) => self.view.last = Some(Err(format!("{} did not open: {why}", page.uri()))),
            },
            None => {}
        }
        self.opened(&ctx);
    }

    /// Takes what opening a settings page came to, once its starter ended.
    fn opened(&mut self, ctx: &egui::Context) {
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

    /// Sends `act` to the card, asked at egui time `now`.
    fn send(&mut self, now: f64, act: Act) {
        let (api, role, name) = (&self.api, self.view.role.clone(), act.name());
        let probe = act == Act::Probe;
        let sent = self.cards.send(|| {
            sw_panels::spawn(api, name, move |caller| {
                sw_panels::answered(async move { Done::Acted(name, sw_audio_in::act::act(caller, role, act).await) })
            })
        });
        match sent {
            Ok(()) => {
                self.view.waiting = Some(name);
                if probe {
                    self.probing_since = Some(now);
                }
            }
            Err(_full) => self.view.last = Some(Err("Not sent: too many requests wait".to_owned())),
        }
    }

    fn finish(&mut self, ctx: &egui::Context, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.probing_since = None;
                self.view.last = Some(Err(format!("A request failed: {failure}")));
                return;
            }
        };
        match done {
            Done::Card(reached, place) => {
                if let Ok(Reach::Up(card)) = &reached {
                    let was = self.view.seen.as_ref().map(|seen| &seen.probe.endpoint.id);
                    if was.is_some_and(|was| *was != card.probe.endpoint.id) {
                        self.view.readings = None;
                    }
                    if !self.form.editing && self.cards.commands_waiting() == 0 {
                        self.form = Form::of(card);
                    }
                    self.view.seen = Some((**card).clone());
                }
                self.view.reached = Some(reached);
                self.view.place = Some(place);
                self.cards.read_within(ctx, REREAD.into());
            }
            Done::Readings(read) => self.read(ctx, *read),
            Done::Acted(name, acted) => {
                if name == Act::Probe.name() {
                    self.probing_since = None;
                }
                self.view.waiting = None;
                if acted == Ok(Acted::Bound) {
                    (self.view.seen, self.view.readings) = (None, None);
                }
                self.view.last = Some(acted.map(|acted| said(name, &acted)));
                self.cards.read_within(ctx, Duration::ZERO);
                self.live.read_within(ctx, Duration::ZERO);
            }
        }
    }
}

impl AudioInPanel {
    /// The readings as read: they replace the kept ones once they hold a stream's counters.
    fn read(&mut self, ctx: &egui::Context, read: Result<Option<Readings>, String>) {
        match read {
            Ok(Some(readings)) => {
                let running = readings.running();
                if readings.counters.is_some() {
                    self.view.readings = Some(readings);
                }
                self.live.read_within(ctx, if running { LIVE } else { REREAD }.into());
            }
            Ok(None) => self.live.read_within(ctx, REREAD.into()),
            Err(why) => {
                self.view.last = Some(Err(format!("The readings did not come: {why}")));
                self.live.read_within(ctx, REREAD.into());
            }
        }
    }
}

/// What the panel says of a setting the call `name` set.
fn set(name: &str) -> String {
    match name {
        "audio-in.format" => "Format set".to_owned(),
        "audio-in.period" => "Period set".to_owned(),
        "audio-in.setup" => "Setup saved: recordings keep it".to_owned(),
        "audio-in.gain" => "Device gain set".to_owned(),
        "audio-in.label" => "Label set".to_owned(),
        "audio-in.lay-out" => "Tracks set: from the next recording on".to_owned(),
        "audio-in.mute" => "Device mute set".to_owned(),
        other => format!("Done: {other}"),
    }
}

/// What the panel says of a call `name` that answered `acted`.
fn said(name: &str, acted: &Acted) -> String {
    match acted {
        Acted::Set => set(name),
        Acted::Probed(probe) => format!("Probed: {} formats taken of {} asked", probe.formats.len(), probe.asked.get()),
        Acted::Recording => "Recording".to_owned(),
        Acted::Bound => "Bound: the role records this endpoint now".to_owned(),
        Acted::Stopped => "Stopped: the take is closed".to_owned(),
    }
}
