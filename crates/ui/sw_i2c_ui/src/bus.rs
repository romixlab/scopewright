//! What the pieces of the tile share: the bus's state, its file in the project, the register maps, the picked chip, and
//! the one queue that sends to the bus.

use crate::calls::{self, Line, Loaded, Refusal};
use crate::line::reply_text;
use crate::state::{BusPins, BusState, Facts};
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_library_api::{RegmapInfoOwned, UsualChipOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_device_panels::{About, DevicePanel, OwnQuestions, PanelApi, Place};
use sw_i2c::Reply;
use sw_i2c::bench::BusFile;
use sw_i2c::control::{BusAnswer, BusRequest};
use sw_i2c::{BadBus, Bus, ChipAddress};
use sw_panels::{Api, Changes, Failed};
use sw_portwright::pins::Pins;
use sw_regmap::ChipMap;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ww_i2c::{I2cAddress, I2cCapabilitiesOwned, I2cLinesState};

/// Most requests that wait to be sent.
pub const REQUESTS_MAX: usize = 64;

/// The crate of the API of a Portwright, whose pins the state of its buses depends on.
const PORTWRIGHT: &str = "portwright_api ";

/// A request a piece made, to find its answer by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ticket(u64);

/// What a request came to.
#[derive(Debug, Clone)]
pub struct Answered {
    /// The request's ticket.
    pub ticket: Ticket,
    /// The request.
    pub request: BusRequest,
    /// The bus's answer, a refusal of its own included, or why it did not get there.
    pub answer: Result<BusAnswer, Refusal>,
}

impl Answered {
    /// The bytes the chip sent, or why there are none.
    pub(crate) fn bytes(&self) -> Result<Vec<u8>, String> {
        match &self.answer {
            Ok(BusAnswer::Reply(Reply::Done(bytes))) => Ok(bytes.clone()),
            Ok(BusAnswer::Reply(refused)) => Err(reply_text(refused)),
            Ok(BusAnswer::Refused(why)) => Err(why.to_string()),
            Ok(_) => Err("the bus gave another answer".to_owned()),
            Err(refusal) => Err(refusal.text.clone()),
        }
    }
}

/// Why nothing was asked or kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotNow {
    /// As many requests wait as may.
    Full,
    /// The bus's file could not be read, for this reason, or was not read yet: a change would overwrite it.
    NoFile(Option<String>),
}

impl fmt::Display for NotNow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full => f.write_str("too many requests wait"),
            Self::NoFile(None) => f.write_str("the bus's file is not read yet"),
            Self::NoFile(Some(why)) => write!(f, "the bus's file cannot be read: {why}"),
        }
    }
}

impl std::error::Error for NotNow {}

/// What a finished call gave.
enum Done {
    /// What was read, and [TileBus::file_turn] as the read began.
    Loaded(Box<Loaded>, u64),
    Answered(Ticket, Result<BusAnswer, Refusal>, Option<I2cLinesState>),
    Kept(Result<(), String>),
    Map(String, Result<ChipMap, String>),
    ChipsAt(ChipAddress, Result<Vec<UsualChipOwned>, String>),
}

/// The bus of a tile, shared by its pieces.
pub struct TileBus {
    api: Api,
    /// The caller of its requests to the bus, and the questions before a dangerous one: a device may declare that a request
    /// resets it or loses data (DEV-27).
    asks: OwnQuestions,
    bus: Bus,
    feed: Feed<Done, Failed, Changes>,
    /// Makes the panel of the pins once the device turned out to be a Portwright.
    pins_api: Option<PanelApi>,
    pins: Option<(DevicePanel<Pins>, BusPins)>,
    line: Option<Line>,
    /// The device has another API than the one the bus was found in: the bus is found anew in this frame.
    is_other_api: bool,
    facts: Facts,
    capabilities: Option<I2cCapabilitiesOwned>,
    /// The addresses the last scan found.
    found: Option<Vec<I2cAddress>>,
    picked: Option<ChipAddress>,
    file: Option<Result<BusFile, String>>,
    /// The file has a change that is not on its way yet, and one is on its way.
    is_changed: bool,
    is_keeping: bool,
    /// Counts the changes of the file and the ends of their writes: a read that began before one of them holds an older
    /// file.
    file_turn: u64,
    /// Why the last change of the file was not kept.
    not_kept: Option<String>,
    maps: Result<Vec<RegmapInfoOwned>, String>,
    /// The maps asked for by their id: `None` while one is on its way.
    read_maps: BTreeMap<String, Option<Result<Arc<ChipMap>, String>>>,
    /// The chips asked for by their address, as the maps.
    usual: BTreeMap<ChipAddress, Option<Result<Vec<UsualChipOwned>, String>>>,
    waiting: VecDeque<(Ticket, BusRequest)>,
    sent: Option<(Ticket, BusRequest)>,
    /// The answers that came in this frame.
    answers: Vec<Answered>,
    last_ticket: Ticket,
}

impl TileBus {
    /// The bus at the path `bus` ("i2c\[0\]") of the device of `role`, over `api`; `pins_api` serves the pins and `bus_api`, a
    /// caller that asks, the bus.
    ///
    /// # Errors
    ///
    /// [BadBus] for a role or a path that names no bus.
    pub fn new(api: Api, (pins_api, bus_api): (PanelApi, PanelApi), role: &str, bus: &str) -> Result<Self, BadBus> {
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Data);
        Ok(Self {
            bus: Bus::new(role, bus)?,
            feed: sw_panels::following(api.clone(), shows),
            api,
            asks: OwnQuestions::new(bus_api),
            pins_api: Some(pins_api),
            pins: None,
            line: None,
            is_other_api: false,
            facts: Facts::default(),
            capabilities: None,
            found: None,
            picked: None,
            file: None,
            is_changed: false,
            is_keeping: false,
            file_turn: 0,
            not_kept: None,
            maps: Ok(Vec::new()),
            read_maps: BTreeMap::new(),
            usual: BTreeMap::new(),
            waiting: VecDeque::new(),
            sent: None,
            answers: Vec::new(),
            last_ticket: Ticket(0),
        })
    }

    /// The session's commands, for a piece with calls of its own.
    pub(crate) const fn api(&self) -> &Api {
        &self.api
    }

    /// Takes what came since the last frame and sends what waits. First in each frame; it never blocks.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.answers.clear();
        self.asks.poll(ctx, self.sent.is_some());
        let (role, bus) = (self.bus.role().to_owned(), self.bus.path().to_owned());
        let (api, file, turn) = (&self.api, BusFile::path(&self.bus), self.file_turn);
        let load = move |api| {
            let load = calls::load(api, role.clone(), bus.clone(), file.clone());
            sw_panels::answered(async move { Done::Loaded(Box::new(load.await), turn) })
        };
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("i2c.bus"), load)) {
            self.take(done);
        }
        if let Some((pins, _)) = &mut self.pins {
            pins.poll(ctx);
        }
        if self.feed.commands_waiting() == 0 {
            self.lost();
        }
        if std::mem::take(&mut self.is_other_api) {
            self.feed.read_within(ctx, Duration::ZERO);
        }
        self.send_next();
        self.keep_changes();
    }

    /// Draws the question before a dangerous request to the bus, or to the pins: each at one place.
    pub(crate) fn question(&mut self, ui: &mut egui::Ui) {
        if let Some((pins, _)) = &mut self.pins {
            pins.question(ui);
            // that shows every question about the device
            if pins.is_asking() {
                return;
            }
        }
        self.asks.ui(ui, About::role(self.bus.role()), self.sent.is_some());
    }

    /// Asks the bus for `request`, after those that wait: they are sent one at a time, in order. [Self::answer] has what
    /// it came to in the frame it comes in.
    ///
    /// # Errors
    ///
    /// [NotNow::Full] with [REQUESTS_MAX] requests waiting.
    pub fn ask(&mut self, request: BusRequest) -> Result<Ticket, NotNow> {
        if self.waiting.len() >= REQUESTS_MAX {
            return Err(NotNow::Full);
        }
        self.last_ticket = Ticket(self.last_ticket.0.saturating_add(1));
        self.waiting.push_back((self.last_ticket, request));
        Ok(self.last_ticket)
    }

    /// Takes back the request `ticket` unless it was sent; whether it did.
    pub fn take_back(&mut self, ticket: Ticket) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|(waiting, _)| *waiting != ticket);
        self.waiting.len() != before
    }

    /// What the request `ticket` came to, when its answer came in this frame.
    pub fn answer(&self, ticket: Ticket) -> Option<&Answered> {
        self.answers.iter().find(|answered| answered.ticket == ticket)
    }

    /// Every answer that came in this frame.
    pub fn answers(&self) -> &[Answered] {
        &self.answers
    }

    /// Whether a request waits or is on its way.
    pub fn is_busy(&self) -> bool {
        self.sent.is_some() || !self.waiting.is_empty()
    }

    /// Where the bus stands.
    pub fn state(&self) -> BusState {
        self.facts.state(self.pins.as_ref().map(|(pins, which)| (pins.model(), *which)))
    }

    /// The lines as last read. Both read low while the bus is off, which says nothing about them.
    pub fn lines(&self) -> Option<&I2cLinesState> {
        self.facts.lines.as_ref()
    }

    /// The bus: its role and its path.
    pub fn bus(&self) -> &Bus {
        &self.bus
    }

    /// The pins of a Portwright, to set the level, measure it and let go of them; `None` for another device.
    pub fn pins(&mut self) -> Option<(&mut DevicePanel<Pins>, BusPins)> {
        self.pins.as_mut().map(|(pins, which)| (pins, *which))
    }

    /// What the bus can do, once a [BusRequest::Capabilities] was answered.
    pub fn capabilities(&self) -> Option<&I2cCapabilitiesOwned> {
        self.capabilities.as_ref()
    }

    /// The addresses the last scan found; `None` before one.
    pub fn found(&self) -> Option<&[I2cAddress]> {
        self.found.as_deref()
    }

    /// The address of the picked chip.
    pub const fn picked(&self) -> Option<ChipAddress> {
        self.picked
    }

    /// Picks the chip at `address`, or none.
    pub const fn pick(&mut self, address: Option<ChipAddress>) {
        self.picked = address;
    }

    /// What the project keeps of the bus: empty until it was read, and when it cannot be.
    pub fn file(&self) -> Option<&BusFile> {
        self.file.as_ref()?.as_ref().ok()
    }

    /// Why the file cannot be read, or why its last change was not kept.
    pub fn file_failure(&self) -> Option<&str> {
        let not_read = self.file.as_ref().and_then(|file| file.as_ref().err());
        not_read.or(self.not_kept.as_ref()).map(String::as_str)
    }

    /// Changes what the project keeps of the bus; it is written at the end of a frame.
    ///
    /// # Errors
    ///
    /// [NotNow::NoFile] while the file is not read or cannot be: a change would overwrite it.
    pub fn change_file(&mut self, change: impl FnOnce(&mut BusFile)) -> Result<(), NotNow> {
        match &mut self.file {
            None => return Err(NotNow::NoFile(None)),
            Some(Err(why)) => return Err(NotNow::NoFile(Some(why.clone()))),
            Some(Ok(file)) => change(file),
        }
        self.is_changed = true;
        self.file_turn = self.file_turn.wrapping_add(1);
        Ok(())
    }

    /// Whether a change of the file is not written yet.
    pub const fn is_file_unkept(&self) -> bool {
        self.is_changed || self.is_keeping
    }

    /// The register maps there are, of the app, the project and this PC.
    ///
    /// # Errors
    ///
    /// Why they could not be listed.
    pub fn maps(&self) -> Result<&[RegmapInfoOwned], &str> {
        self.maps.as_deref().map_err(String::as_str)
    }

    /// The register map `id`, read when it is first asked for: `None` while it is on its way.
    pub fn map(&mut self, id: &str) -> Option<Result<Arc<ChipMap>, String>> {
        if let Some(map) = self.read_maps.get(id) {
            return map.clone();
        }
        let (api, of) = (&self.api, id.to_owned());
        let read = |api| {
            let id = of.clone();
            sw_panels::answered(async move { Done::Map(of, calls::map(api, id).await) })
        };
        // with too many calls on their way it is asked for again in the next frame
        if self.feed.send(|| sw_panels::spawn(api, "i2c.map", read)).is_ok() {
            self.read_maps.insert(id.to_owned(), None);
        }
        None
    }

    /// Has the register map `id` read anew when it is asked for next: its file changed.
    pub(crate) fn forget_map(&mut self, id: &str) {
        self.read_maps.remove(id);
    }

    /// The chips that may sit at `address`, read when they are first asked for: `None` while they are on their way.
    /// The list of common chips has none at an address that is not a usual one.
    pub fn chips_at(&mut self, address: ChipAddress) -> Option<Result<Vec<UsualChipOwned>, String>> {
        if let Some(chips) = self.usual.get(&address) {
            return chips.clone();
        }
        let Some(usual) = address.usual() else {
            return Some(Ok(Vec::new()));
        };
        let api = &self.api;
        let read = |api| sw_panels::answered(async move { Done::ChipsAt(address, calls::chips_at(api, usual).await) });
        if self.feed.send(|| sw_panels::spawn(api, "i2c.chips_at", read)).is_ok() {
            self.usual.insert(address, None);
        }
        None
    }

    fn take(&mut self, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Loaded(loaded, turn)) => self.loaded(*loaded, turn),
            Ok(Done::Answered(ticket, answer, lines)) => self.answered(ticket, answer, lines),
            Ok(Done::Kept(kept)) => {
                self.is_keeping = false;
                self.file_turn = self.file_turn.wrapping_add(1);
                self.not_kept = kept.err();
            }
            Ok(Done::Map(id, map)) => drop(self.read_maps.insert(id, Some(map.map(Arc::new)))),
            Ok(Done::ChipsAt(address, chips)) => drop(self.usual.insert(address, Some(chips))),
            Err(failure) => self.facts.reached = Some(Err(format!("A request failed: {failure}"))),
        }
    }

    fn loaded(&mut self, loaded: Loaded, turn: u64) {
        let was_there = self.line.is_some();
        match loaded.line {
            Ok((line, lines)) => {
                if !was_there {
                    // a device that comes back starts with its buses off
                    self.facts = Facts::default();
                }
                self.follow_pins(&line);
                (self.facts.reached, self.facts.lines) = (Some(Ok(())), lines);
                self.line = Some(line);
            }
            Err(why) => (self.facts.reached, self.line) = (Some(Err(why)), None),
        }
        // a change of the person that was not kept as the read began is newer than what was read; its write has the
        // file read again
        if turn == self.file_turn && !self.is_changed && !self.is_keeping {
            self.file = Some(loaded.file);
        }
        if loaded.maps != self.maps {
            self.read_maps.clear();
            self.maps = loaded.maps;
        }
    }

    /// Follows the pins of `line` when its device is a Portwright.
    fn follow_pins(&mut self, line: &Line) {
        let Some(which) = BusPins::of(self.bus.path()).filter(|_| line.device.starts_with(PORTWRIGHT)) else {
            return;
        };
        if let Some(api) = self.pins_api.take() {
            let place = Place { role: self.bus.role().to_owned(), path: String::new() };
            self.pins = Some((DevicePanel::new(api, place), which));
        }
    }

    fn answered(&mut self, ticket: Ticket, answer: Result<BusAnswer, Refusal>, lines: Option<I2cLinesState>) {
        let Some((_, request)) = self.sent.take_if(|(sent, _)| *sent == ticket) else {
            return;
        };
        self.facts.lines = lines.or(self.facts.lines.take());
        self.facts.refused = answer.as_ref().err().and_then(|refusal| refusal.state.clone());
        match &answer {
            Ok(BusAnswer::Configured(config)) => self.facts.config = Some(*config),
            Ok(BusAnswer::Capabilities(capabilities)) => self.capabilities = Some((**capabilities).clone()),
            Ok(BusAnswer::Found(found)) => self.found = Some(found.clone()),
            _ => {}
        }
        let changed = answer.as_ref().err().filter(|refusal| refusal.is_changed).cloned();
        self.answers.push(Answered { ticket, request, answer });
        if let Some(refusal) = changed {
            self.changed(&refusal);
        }
    }

    /// The device has another API now, as a request found out: the bus is found anew, and what waited for the old one is
    /// refused as that request was. Nothing is sent again.
    fn changed(&mut self, refusal: &Refusal) {
        self.is_other_api = true;
        (self.facts.reached, self.line) = (Some(Err(refusal.text.clone())), None);
        let waiting = std::mem::take(&mut self.waiting);
        self.answers.extend(
            waiting
                .into_iter()
                .map(|(ticket, request)| Answered { ticket, request, answer: Err(refusal.clone()) }),
        );
    }

    /// Ends what was on its way: no call waits any more, so its answer was lost.
    fn lost(&mut self) {
        if let Some((ticket, _)) = self.sent {
            self.answered(ticket, Err(Refusal::plain("no answer came")), None);
        }
        self.is_keeping = false;
        self.read_maps.retain(|_, map| map.is_some());
        self.usual.retain(|_, chips| chips.is_some());
    }

    /// Sends the first request that waits, unless one is on its way.
    fn send_next(&mut self) {
        if self.sent.is_some() {
            return;
        }
        let Some((ticket, request)) = self.waiting.pop_front() else {
            return;
        };
        self.sent = Some((ticket, request.clone()));
        let Some(line) = self.line.clone() else {
            let why = self.state().why_not().unwrap_or_default();
            return self.answered(ticket, Err(Refusal::plain(why)), None);
        };
        let api = self.asks.api();
        let send = |api| {
            sw_panels::answered(async move {
                let (answer, lines) = calls::send(api, line, request).await;
                Done::Answered(ticket, answer, lines)
            })
        };
        if let Err(full) = self.feed.send(|| sw_panels::spawn(api, "i2c.ask", send)) {
            self.answered(ticket, Err(Refusal::plain(full)), None);
        }
    }

    /// Writes the file when it was changed, unless a write is on its way.
    fn keep_changes(&mut self) {
        if !self.is_changed || self.is_keeping {
            return;
        }
        let Some(Ok(file)) = self.file.clone() else { return };
        let (api, path) = (&self.api, BusFile::path(&self.bus));
        let keep = |api| sw_panels::answered(async move { Done::Kept(calls::keep(api, path, file).await) });
        // with too many calls on their way it stays changed
        if self.feed.send(|| sw_panels::spawn(api, "i2c.keep", keep)).is_ok() {
            (self.is_changed, self.is_keeping) = (false, true);
        }
    }
}
