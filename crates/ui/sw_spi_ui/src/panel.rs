//! The panel of one bus: reaches it as the session's devices and roles change, shows its transfers as they come, sends some,
//! and starts and stops a watch of it.

use crate::calls::{self, Bus, Done, Reach};
use crate::lane::{self, Lane};
use crate::line::{BYTE, Line};
use crate::list;
use crate::setup::{Setup, told_ui};
use crate::watch::{self, Asked, Watch};
use egui::{Context, Frame, Ui};
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tokens, Tone, UiExt as _, props};
use ww_si::units::Bit;
use ww_si::{Bytes, Count, Millis};
use ww_spi::{SPI_MAX, SpiCapabilitiesOwned, SpiConfig};

/// How long after a look at the transfers that failed the next one is due.
const AGAIN: Millis<u32> = Millis::new(2_000);
/// Why nothing is asked while another request is on its way.
const WAITS: &str = "a request waits for its answer";

/// One SPI bus of the device of one role.
pub struct SpiPanel {
    api: Api,
    commands: Commands,
    role: String,
    bus: String,
    /// The bus as the commands name it, or why the role and the path name none.
    source: Result<SourceRefOwned, String>,
    feed: Feed<Done, Failed, Changes>,
    /// Where the bus stands; `None` before it was reached for.
    reached: Option<Result<Reach, String>>,
    looks: Feed<Lane, Failed, Changes>,
    lane: Option<Lane>,
    /// Why the last look at the transfers failed.
    unread: Option<String>,
    watch: Watch,
    setup: Setup,
    /// What the bus answered when it was set up from here.
    config: Option<SpiConfig>,
    line: Line,
    /// What the last request came to; a transfer tells it beside the line.
    last: Option<Result<String, String>>,
}

impl SpiPanel {
    /// The panel of the bus at the path `bus` ("spi\[0\]") of the device of `role`.
    ///
    /// `api` is the command API behind its gate; the transfers are read from the project in front of `commands`. Nothing on the
    /// device changes by opening it.
    pub fn new(api: Api, commands: Commands, role: String, bus: String) -> Self {
        let items =
            |kind: &ChangeKind| matches!(kind, ChangeKind::Items { .. } | ChangeKind::Tapes | ChangeKind::Sessions | ChangeKind::Gap);
        Self {
            source: sw_panels::bus_source(&role, &bus),
            feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles)),
            looks: sw_panels::following(api.clone(), items),
            watch: Watch::new(api.clone()),
            api,
            commands,
            role,
            bus,
            reached: None,
            lane: None,
            unread: None,
            setup: Setup::default(),
            config: None,
            line: Line::default(),
            last: None,
        }
    }

    /// How many transfers are listed: the newest of the bus.
    pub fn listed(&self) -> usize {
        self.lane.as_ref().map_or(0, |lane| lane.transfers.len())
    }

    /// Takes the answers and the transfers that came. Call it before each [Self::ui], and also while the panel is hidden.
    pub fn logic(&mut self, ctx: &Context) {
        let (role, bus) = (self.role.clone(), self.bus.clone());
        let load = move |api| sw_panels::answered(calls::load(api, role.clone(), bus.clone()));
        for done in self.feed.poll(ctx, || sw_panels::run(&self.api, Spec::read("spi.load"), load)) {
            self.finish(ctx, done);
        }
        self.watch.logic(ctx, &self.api);
        self.look(ctx);
    }

    /// Reads the end of the bus's lane when items came.
    fn look(&mut self, ctx: &Context) {
        let Ok(source) = &self.source else { return };
        let (commands, source) = (self.commands.clone(), source.clone());
        let read = move |api| lane::look(api, commands.clone(), source.clone());
        let came = self.looks.poll(ctx, || sw_panels::run(&self.api, Spec::read("spi.lane"), read));
        for lane in came.into_iter().flatten() {
            self.lane = Some(lane);
            self.unread = None;
        }
        if let Some(why) = sw_panels::failed_read(&mut self.looks, ctx, AGAIN) {
            self.unread = Some(why);
        }
    }

    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        self.last = match done {
            Ok(Done::Loaded(reached)) => return self.loaded(reached),
            Ok(Done::Sent(answer)) => {
                let word = self.word();
                self.line.answered(answer, word);
                None
            }
            Ok(Done::SetUp(Ok(config))) => {
                self.config = Some(config);
                Some(Ok("The bus is set up".to_owned()))
            }
            Ok(Done::SetUp(Err(why))) => Some(Err(format!("Not set up: {why}"))),
            Ok(Done::Watched(Ok(job))) => {
                self.watch.started(ctx, job);
                None
            }
            Ok(Done::Watched(Err(why))) => Some(Err(format!("Not watched: {why}"))),
            Ok(Done::Stopped(Ok(()))) => Some(Ok("The watch stops".to_owned())),
            Ok(Done::Stopped(Err(why))) => Some(Err(format!("Not stopped: {why}"))),
            Err(failure) => Some(Err(format!("A request failed: {failure}"))),
        };
    }

    fn loaded(&mut self, reached: Result<Reach, String>) {
        // a device that was away may have started anew: what it answered before says nothing now
        if !matches!(reached, Ok(Reach::Up(_))) {
            self.config = None;
        }
        self.reached = Some(reached);
    }

    /// The bus, while its device is connected.
    fn up(&self) -> Option<&Bus> {
        match &self.reached {
            Some(Ok(Reach::Up(bus))) => Some(bus),
            _ => None,
        }
    }

    /// The bits of a word as the bus was set up; bytes while that is not known.
    fn word(&self) -> Count<Bit, u8> {
        self.config.map_or(BYTE, |config| config.word)
    }

    /// Draws where the bus stands, the controls and the transfers, and does what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let margin = Tokens::of_ui(ui).space.m;
        Frame::new().inner_margin(margin).show(ui, |ui| {
            self.state_ui(ui);
            self.controls(ui);
            sw_panels::outcome(ui, self.last.as_ref());
            list::ui(ui, self.lane.as_ref(), self.unread.as_deref());
        });
    }

    /// Says why the bus cannot be used, or how it is set up.
    fn state_ui(&self, ui: &mut Ui) {
        let (role, bus) = (&self.role, &self.bus);
        if let Err(why) = &self.source {
            props::notice(ui, Tone::Crit, format!("{role} {bus}: {why}"));
        }
        match &self.reached {
            None => drop(ui.muted_label(format!("Reaching {role} {bus}\u{2026}"))),
            Some(Err(why)) => drop(props::notice(ui, Tone::Crit, format!("{role} {bus} cannot be reached: {why}"))),
            Some(Ok(Reach::Absent)) => drop(ui.label(format!("No device is connected as {role}."))),
            Some(Ok(Reach::Up(up))) => {
                told_ui(ui, self.config.as_ref());
                if let Err(why) = &up.limits {
                    props::notice(ui, Tone::Warn, format!("The device does not tell what the bus supports: {why}"));
                }
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let up = self.up().cloned();
        let limits = up.as_ref().and_then(|bus| bus.limits.as_ref().ok());
        let waits = (self.feed.commands_waiting() > 0).then_some(WAITS);
        let off = if up.is_none() { Some("the bus cannot be reached") } else { waits };

        self.setup.words_ui(ui, limits);
        // a watch is stopped also when its device is gone
        match self.watch.ui(ui, up.as_ref(), waits) {
            Some(Asked::Start) => self.start_watch(),
            Some(Asked::Stop(job)) => self.ask("spi.stop", move |api| watch::stop(api, job)),
            None => {}
        }
        let is_watched = self.watch.is_on().then_some("the bus is watched. Stop the watch first");
        if self.setup.config_ui(ui, limits, off.or(is_watched))
            && let Some(bus) = up.clone()
        {
            let config = self.setup.config();
            self.ask("spi.configure", move |api| calls::configure(api, bus, config));
        }
        let no_master = limits.is_some_and(|limits| !limits.master).then_some("the device does not drive this bus");
        let words = (self.word(), len_max(limits));
        if let Some(out) = self.line.ui(ui, off.or(no_master), words)
            && let Some(bus) = up
        {
            self.ask("spi.transfer", move |api| calls::transfer(api, bus, out));
        }
    }

    fn start_watch(&mut self) {
        let config = self.setup.monitor();
        match self.source.clone() {
            Ok(source) => self.ask("spi.watch", move |api| watch::start(api, source, config)),
            Err(why) => self.last = Some(Err(format!("Not watched: {why}"))),
        }
    }

    /// Makes the request `name`.
    fn ask<F>(&mut self, name: &'static str, request: impl FnOnce(Caller) -> F)
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = &self.api;
        let make = || sw_panels::spawn(api, name, |api| sw_panels::answered(request(api)));
        self.last = self.feed.send(make).err().map(|full| Err(format!("Not done: {full}")));
    }
}

/// The most bytes of one transfer: what the device tells, else what the interface has.
fn len_max(limits: Option<&SpiCapabilitiesOwned>) -> Bytes<u16> {
    limits.map_or(SPI_MAX, |limits| Bytes::new(limits.max_len.get()))
}
