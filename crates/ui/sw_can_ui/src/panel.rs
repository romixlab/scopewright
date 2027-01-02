//! The panel of one bus: reaches it as the session's devices and roles change, follows its frames, and sends some, once or on
//! a timer. What it started on a timer ends with it. Or the panel of a recorded track, which has frames and signals and no bus
//! to send on.

use crate::draft::Draft;
use crate::frames::{self, Shown};
use crate::receiving::Receiving;
use crate::recorded::{NO_BUS, NO_CLEAR, Recorded};
use crate::request::{self, Bus, Done, Reach};
use crate::saved::{Ask, Kept, SavedList};
use crate::sections::Sections;
use crate::send::{self, Asked};
use crate::signals::{self, Signals};
use crate::status::StatusLine;
use crate::timers::{self, Timers};
use egui::{Context, Frame, ScrollArea, Ui};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_api_types::{SourceRefOwned, TrackRef};
use sw_api::sw_session_api::{CanTimerId, ChangeKind};
use sw_can::bench::BusFile;
use sw_can::table::FrameTable;
use sw_capture::Captures;
use sw_commands::Commands;
use sw_dbc::Database;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Follow, Spec};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// The part of the panel's height that the controls above the table take at most.
const CONTROLS_SHARE: f32 = 0.6;

/// Where the panel stands with being closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Closing {
    /// Nobody asked.
    #[default]
    No,
    /// It says what ends with it, and waits for the person.
    Asked,
    /// It stops its timers.
    Stopping,
    /// Its timers are stopped.
    Ready,
}

/// One CAN bus of the device of one role, or a recorded track of frames.
pub struct CanPanel {
    api: Api,
    /// The session, whose project in front is asked for a log when no device has the role.
    commands: Option<Commands>,
    /// The track, in place of the bus of a device.
    recorded: Option<Recorded>,
    role: String,
    bus: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reach, String>>,
    receiving: Receiving,
    status: StatusLine,
    shown: Shown,
    sections: Sections,
    /// The file that names the messages.
    names: Option<Arc<Database>>,
    draft: Draft,
    timers: Timers,
    kept: Kept,
    saved: SavedList,
    signals: Signals,
    /// Whether a frame, a timer or the signals wait for their answer.
    is_asking: bool,
    /// Whether that is the start of a timer.
    is_starting: bool,
    /// What the last request came to.
    last: Option<Result<String, String>>,
    closing: Closing,
    /// The window it was in last, in which its calls end when it goes.
    window: Option<Context>,
}

impl CanPanel {
    /// The panel of the bus at the path `bus` ("can\[0\]") of the device of `role`, over `api`, the command API behind its
    /// gate, its frames shown as `shown` says.
    pub fn new(api: Api, role: String, bus: String, shown: Shown) -> Self {
        let kept = Ok(BusFile::path(&role, &bus));
        Self::of(api, (role, bus), (None, kept), shown)
    }

    /// The panel of the recorded `track` in the store of `captures`, one of the projects of `commands`: a log read from a file,
    /// or what a device's bus left. No device is asked for.
    pub fn of_track(api: Api, (commands, captures): (Commands, Captures), track: TrackRef, shown: Shown) -> Self {
        let recorded = Recorded::new(api.clone(), (commands, captures), track);
        let kept = recorded.file();
        Self::of(api, (String::new(), String::new()), (Some(recorded), kept), shown)
    }

    /// The panel of the bus or of the `recorded` track, which keeps its choices in the project at `kept`.
    fn of(
        api: Api,
        (role, bus): (String, String),
        (recorded, kept): (Option<Recorded>, Result<String, &'static str>),
        shown: Shown,
    ) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| {
            // a log that opens may hold the bus that no device has
            matches!(kind, ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Tapes)
        });
        Self {
            feed,
            timers: Timers::new(sw_panels::bus_source(&role, &bus)),
            kept: Kept::new(api.clone(), kept),
            api,
            commands: None,
            recorded,
            role,
            bus,
            reached: None,
            receiving: Receiving::default(),
            status: StatusLine::default(),
            shown,
            sections: Sections::default(),
            names: None,
            draft: Draft::default(),
            saved: SavedList::default(),
            signals: Signals::default(),
            is_asking: false,
            is_starting: false,
            last: None,
            closing: Closing::No,
            window: None,
        }
    }

    /// The panel with `sections` open.
    #[must_use]
    pub fn with_sections(mut self, sections: Sections) -> Self {
        self.sections = sections;
        self
    }

    /// The panel that looks for its bus in the logs of `commands`' project in front when no device has its role.
    #[must_use]
    pub fn with_logs(mut self, commands: Option<Commands>) -> Self {
        self.commands = commands;
        self
    }

    /// The recorded track that is the bus it was opened on, as no device has its role: [Self::of_track] shows it.
    pub fn log_track(&self) -> Option<TrackRef> {
        match self.reached {
            Some(Ok(Reach::Log(track))) => Some(track),
            _ => None,
        }
    }

    /// Which of its sections are open.
    pub const fn sections(&self) -> Sections {
        self.sections
    }

    /// How its frames are shown.
    pub const fn shown(&self) -> Shown {
        self.shown
    }

    /// Names the messages in the table by `names`, a DBC file; `None` for their identifiers alone. A file chosen in the panel
    /// takes its place.
    pub fn name_by(&mut self, names: Option<Database>) {
        self.names = names.map(Arc::new);
    }

    /// The frames since the table was cleared, or those of the recorded track read so far.
    pub fn table(&self) -> &FrameTable {
        table_of(self.recorded.as_ref(), &self.receiving)
    }

    /// What the recorded track is called, by the file or the device it came from; `None` for a bus, and before it was read.
    pub fn track_title(&self) -> Option<String> {
        self.recorded.as_ref()?.title()
    }

    /// The person closes the panel: true when it still sends frames on a timer. It then says so in [Self::ui] and asks, and
    /// [Self::may_close] tells once they are stopped.
    pub fn close_asked(&mut self) -> bool {
        // a start on its way becomes a timer
        let is_sending = self.is_starting || !self.timers.mine().ids().is_empty();
        if is_sending && self.closing == Closing::No {
            self.closing = Closing::Asked;
        }
        is_sending
    }

    /// Whether the panel stopped its timers after the person said to close it; true once.
    pub fn may_close(&mut self) -> bool {
        let is_ready = self.closing == Closing::Ready;
        if is_ready {
            self.closing = Closing::No;
        }
        is_ready
    }

    /// Takes the answers and the frames that came. Call it before each [Self::ui], and also while the panel is hidden.
    pub fn logic(&mut self, ctx: &Context) {
        self.window = Some(ctx.clone());
        let (api, role, bus) = (&self.api, self.role.clone(), self.bus.clone());
        let is_recorded = self.recorded.is_some();
        let commands = self.commands.clone();
        let load = move |api| {
            let (commands, named) = (commands.clone(), (role.clone(), bus.clone()));
            sw_panels::answered(async move {
                if is_recorded {
                    return Done::Loaded(Ok(Reach::Absent));
                }
                request::load(api, commands, named).await
            })
        };
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("can.load"), load)) {
            self.finish(ctx, done);
        }
        if self.feed.commands_waiting() == 0 {
            (self.is_asking, self.is_starting) = (false, false);
            self.go_on_closing();
        }
        if self.recorded.is_some() {
            self.read_on(ctx);
        } else {
            self.follow(ctx);
            self.timers.logic(ctx, &self.api);
        }
        self.signals.logic(&mut self.kept);
        if self.kept.logic(ctx, &self.api) {
            self.names = self.kept.naming().database().cloned();
        }
    }

    /// Reads the recorded track on, finds the file of its choices, and brings in the DBC file that waits for it.
    fn read_on(&mut self, ctx: &Context) {
        let Some(recorded) = &mut self.recorded else { return };
        recorded.logic(ctx, &self.api);
        self.kept.at(ctx, recorded.file());
        // a file is named by the choices once they are read
        let is_known = self.kept.is_read() || recorded.is_without_source();
        if !is_known || self.signals.is_bringing() {
            return;
        }
        if let Some(file) = signals::wished(ctx, recorded.track()) {
            self.sections.signals = true;
            self.signals.bring_in(&self.api, file, self.kept.off());
        }
    }

    /// Follows the frames and the state of the bus while it is reached.
    fn follow(&mut self, ctx: &Context) {
        if let Some(Ok(Reach::Up(bus))) = &self.reached {
            if self.receiving.wants_open(ctx) {
                let (caller, target, rx) = (sw_panels::caller(&self.api), bus.target.clone(), bus.rx.clone());
                let open = move || request::rx(caller.clone(), target.clone(), rx.clone());
                self.receiving.open(Follow::spawn(self.api.runtime(), "can.rx", open));
            }
            if self.status.logic(ctx, &self.api, bus) {
                // a bus that was started, stopped or set up anew may run at another bit rate
                self.feed.read_within(ctx, Duration::ZERO);
            }
        }
        self.receiving.poll(ctx);
    }

    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        let last = match done {
            Ok(Done::Loaded(reached)) => return self.loaded(reached),
            Ok(Done::Sent(sent)) => sent.map(|()| "Sent".to_owned()).map_err(|why| format!("Not sent: {why}")),
            Ok(Done::Started(started)) => {
                self.timers.changed(ctx);
                // a timer that started is in the list
                self.last = started.err().map(|why| Err(format!("Not on a timer: {why}")));
                return;
            }
            Ok(Done::Stopped(stopped)) => {
                self.timers.changed(ctx);
                if stopped.is_err() {
                    self.closing = Closing::No;
                }
                stopped.map(|()| "Stopped".to_owned()).map_err(|why| format!("Not stopped: {why}"))
            }
            Ok(Done::Attached(attached)) => attached
                .map(|(attached, told)| {
                    self.signals.attached(attached);
                    told
                })
                .map_err(|why| format!("Not on the timeline: {why}")),
            Err(failure) => {
                self.closing = Closing::No;
                Err(format!("A request failed: {failure}"))
            }
        };
        self.last = Some(last);
    }

    fn loaded(&mut self, reached: Result<Reach, String>) {
        let paths = |reached: &Result<Reach, String>| match reached {
            Ok(Reach::Up(bus)) => Some((bus.target.clone(), bus.rx.clone(), bus.status.clone())),
            Ok(Reach::Absent | Reach::Log(_)) | Err(_) => None,
        };
        let now = paths(&reached);
        if now.is_none() || now != self.reached.as_ref().and_then(paths) {
            self.receiving.close();
            self.status.close();
        }
        self.reached = Some(reached);
    }

    /// Draws the bus's state, the controls and the table, and does what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let margin = Tokens::of_ui(ui).space.m;
        Frame::new().inner_margin(margin).show(ui, |ui| self.pieces(ui));
    }

    fn pieces(&mut self, ui: &mut Ui) {
        self.closing(ui);
        self.state(ui);
        let height_max = ui.available_height() * CONTROLS_SHARE;
        let area = ScrollArea::vertical().id_salt("can.controls").max_height(height_max).auto_shrink([false, true]);
        area.show(ui, |ui| self.controls(ui));
        let (recorded, empty) = match &self.recorded {
            Some(recorded) => (Some(NO_CLEAR), recorded.empty()),
            None => (None, "No frame came yet."),
        };
        if frames::bar(ui, &mut self.shown, table_of(self.recorded.as_ref(), &self.receiving), recorded) {
            self.receiving.clear();
        }
        frames::rows(ui, self.shown, (self.table(), empty), self.names.as_deref());
    }

    /// Why nothing can be sent now, and why no signals can be put on the timeline; `waits` says that a request does.
    fn off(&self, waits: Option<&'static str>) -> (Option<&'static str>, Option<&'static str>) {
        if let Some(recorded) = &self.recorded {
            return (Some(NO_BUS), waits.or(recorded.file().err()));
        }
        let busy = match &self.reached {
            Some(Ok(Reach::Up(_))) => waits,
            _ => Some("The bus cannot be reached"),
        };
        (busy, busy)
    }

    /// Draws the send bar, the timers, the saved frames and the signals.
    fn controls(&mut self, ui: &mut Ui) {
        let waits = self.is_asking.then_some("A request waits for its answer");
        let (busy, unread) = self.off(waits);
        let asked = ui.horizontal_wrapped(|ui| {
            let asked = send::bar(ui, &mut self.draft, busy);
            SavedList::save_button(ui, &mut self.kept, &self.draft);
            asked
        });
        match asked.inner {
            Some(Asked::Once) => self.send(&self.draft.clone()),
            Some(Asked::Every) => self.send_every(),
            None => {}
        }
        sw_panels::outcome(ui, self.last.as_ref());
        // a timer is stopped also when its bus is gone
        if self.recorded.is_some() {
            Timers::off_ui(ui, &mut self.sections.timers, NO_BUS);
        } else if let Some(timer) = self.timers.ui(ui, &mut self.sections.timers, waits) {
            self.stop(vec![timer]);
        }
        self.kept.trouble(ui);
        match self.saved.ui(ui, &mut self.sections.saved, &mut self.kept, busy) {
            Some(Ask::Load(draft)) => self.draft = draft,
            Some(Ask::Send(draft)) => self.send(&draft),
            None => {}
        }
        let table = table_of(self.recorded.as_ref(), &self.receiving);
        let open = (&mut self.kept, &mut self.sections.signals);
        if let Some(attach) = self.signals.ui(ui, &self.api, open, (unread, table)) {
            let frames = match &self.recorded {
                Some(recorded) => recorded.source(),
                None => sw_panels::bus_source(&self.role, &format!("{}.rx", self.bus)),
            };
            self.ask("can.attach", frames.map(|frames| move |api| signals::attach(api, frames, attach)));
        }
    }

    /// Says why no frame can come, or how the bus is.
    fn state(&self, ui: &mut Ui) {
        if let Some(recorded) = &self.recorded {
            return recorded.ui(ui);
        }
        let (role, bus) = (&self.role, &self.bus);
        let up: &Bus = match &self.reached {
            None => return drop(ui.muted_label(format!("Reaching {role} {bus}…"))),
            Some(Err(why)) => {
                return drop(ve_theme::props::notice(ui, Tone::Crit, format!("{role} {bus} cannot be reached: {why}")));
            }
            Some(Ok(Reach::Absent)) => return drop(ui.label(format!("No device is connected as {role}."))),
            Some(Ok(Reach::Log(_))) => return drop(ui.muted_label(format!("Opening the recorded frames of {role} {bus}…"))),
            Some(Ok(Reach::Up(up))) => up,
        };
        self.status.ui(ui, up);
        if let Some(why) = self.receiving.trouble() {
            ve_theme::props::notice(ui, Tone::Warn, format!("No frames come: {why}"));
        }
    }

    /// Says what ends with the panel, and asks.
    fn closing(&mut self, ui: &mut Ui) {
        if !matches!(self.closing, Closing::Asked | Closing::Stopping) {
            return;
        }
        let count = self.timers.mine().ids().len();
        let what = if count > 1 {
            format!("the {count} frames it sends")
        } else {
            "the frame it sends".to_owned()
        };
        ve_theme::props::notice(ui, Tone::Warn, format!("Closing this panel stops {what} on a timer."));
        let off = (self.closing == Closing::Stopping).then_some("The timers are being stopped");
        ui.horizontal_wrapped(|ui| {
            let stop = ui.add_enabled(off.is_none(), egui::Button::new("Stop and close"));
            let stop = Tip::new("Stop and close")
                .text("Stops what this panel sends on a timer, then closes it")
                .off_because(off)
                .show(stop);
            if stop.clicked() {
                self.closing = Closing::Stopping;
                ui.ctx().request_repaint();
            }
            let keep = ui.add_enabled(off.is_none(), egui::Button::new("Keep open"));
            if Tip::new("Keep open").text("The frames go on").off_because(off).show(keep).clicked() {
                self.closing = Closing::No;
            }
        });
    }

    /// Stops the panel's timers once the person said so. Called while no request waits, so none starts after this. Timers that
    /// ended by themselves keep the panel open no longer.
    fn go_on_closing(&mut self) {
        let mine = self.timers.mine().ids();
        match self.closing {
            Closing::No | Closing::Ready => {}
            Closing::Asked | Closing::Stopping if mine.is_empty() => self.closing = Closing::Ready,
            Closing::Asked => {}
            Closing::Stopping => self.stop(mine),
        }
    }

    fn bus(&self) -> Result<SourceRefOwned, String> {
        sw_panels::bus_source(&self.role, &self.bus)
    }

    fn send(&mut self, draft: &Draft) {
        let asked = draft.frame().and_then(|frame| Ok((self.bus()?, frame)));
        self.ask("can.send", asked.map(|(bus, frame)| move |api| request::send(api, bus, frame)));
    }

    fn send_every(&mut self) {
        let asked = self.draft.frame().and_then(|frame| Ok(((self.bus()?, frame), self.draft.every()?)));
        let mine = self.timers.mine().clone();
        let start = |(what, every)| move |api| async move { Done::Started(timers::start(api, what, every, mine).await) };
        self.is_starting = asked.is_ok();
        self.ask("can.send_every", asked.map(start));
    }

    fn stop(&mut self, ids: Vec<CanTimerId>) {
        let mine = self.timers.mine().clone();
        self.ask("can.stop", Ok(|api| async move { Done::Stopped(timers::stop(api, ids, mine).await) }));
    }

    /// Makes the request `name`; an error is why it cannot be made.
    fn ask<F>(&mut self, name: &'static str, request: Result<impl FnOnce(Caller) -> F, String>)
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = &self.api;
        let sent = request.and_then(|request| {
            let make = || sw_panels::spawn(api, name, |api| sw_panels::answered(request(api)));
            self.feed.send(make).map_err(|full| full.to_string())
        });
        match sent {
            Ok(()) => self.is_asking = true,
            Err(why) => {
                self.closing = Closing::No;
                self.last = Some(Err(format!("Not done: {why}")));
            }
        }
    }
}

/// The frames shown: those of the `recorded` track, else those that came on the bus.
fn table_of<'a>(recorded: Option<&'a Recorded>, receiving: &'a Receiving) -> &'a FrameTable {
    recorded.map_or_else(|| receiving.table(), Recorded::table)
}

/// A panel can also go without being asked: the app closes it, or opens another layout. Its timers stop then too, and what it
/// was writing is written.
impl Drop for CanPanel {
    fn drop(&mut self) {
        let Some(ctx) = self.window.take() else { return };
        for command in self.feed.commands_mut() {
            request::outlive(&ctx, std::mem::take(command));
        }
        self.kept.leave(&ctx, &self.api);
        let mine = self.timers.mine().leave();
        if !mine.is_empty() {
            let left = self.timers.mine().clone();
            let stop = |api| sw_panels::answered(timers::stop(api, mine, left));
            request::outlive(&ctx, sw_panels::spawn(&self.api, "can.stop", stop));
        }
    }
}
