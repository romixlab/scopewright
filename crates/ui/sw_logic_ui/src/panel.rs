//! The panel of one analyzer: reads what it can do as the session's devices and roles change, keeps the settings of the next
//! capture, starts it as a job of the session and follows that job to its end.

use crate::draft::Draft;
use crate::fields::{self, Sheet, Typed, cause};
use crate::lines;
use crate::refusal::Refusal;
use crate::request::{self, Done, NotStarted, Way};
use egui::{Context, Frame, Id, ProgressBar, Role, ScrollArea, Ui, WidgetInfo};
use std::time::Duration;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{ChangeKind, JobId, JobInfoOwned, JobStateOwned};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_logic_analyzer::LaCapabilitiesOwned;

/// How long after an analyzer could not be read it is asked again.
const READ_AGAIN: Duration = Duration::from_secs(5);
/// The parts a job counts its progress in.
const WHOLE: f32 = 1_000.0;
/// Why nothing can be started while a request is on its way.
const ASKING: &str = "A request waits for its answer";
/// Why nothing can be started while a job runs.
const RUNS: &str = "The analyzer is at work: cancel that first";

/// Whether this version of the app streams.
enum Streaming {
    /// It was not asked, or did not answer yet.
    Unasked,
    /// It does.
    Known,
    /// It does not, for this reason.
    Lacking(String),
}

/// A job of the analyzer this panel started.
struct Work {
    way: Way,
    job: JobId,
    /// How far it is; `None` before it was read.
    info: Option<JobInfoOwned>,
}

/// One logic analyzer of the device of one role.
pub struct LogicPanel {
    api: Api,
    source: Result<SourceRefOwned, String>,
    /// What its links on hover and its fields are named by.
    link: Id,
    /// What the analyzer can do, read as devices come and go.
    device: Feed<Result<LaCapabilitiesOwned, String>, Failed, Changes>,
    can: Option<LaCapabilitiesOwned>,
    /// Why it could not be read the last time.
    unread: Option<String>,
    /// The commands, and how far the job is.
    work_feed: Feed<Done, Failed, Changes>,
    work: Option<Work>,
    draft: Draft,
    typed: Typed,
    streaming: Streaming,
    /// What the last request came to.
    last: Option<Result<String, String>>,
}

impl LogicPanel {
    /// The panel of the analyzer at `path` ("logic") of the device of `role`, over `api`, the command API behind its gate,
    /// with the settings `draft`.
    pub fn new(api: Api, role: &str, path: &str, draft: Draft) -> Self {
        Self {
            source: sw_panels::bus_source(role, path),
            link: Id::unique(("sw_logic_ui", role, path)),
            device: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles)),
            can: None,
            unread: None,
            work_feed: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Jobs)),
            work: None,
            draft,
            typed: Typed::default(),
            streaming: Streaming::Unasked,
            last: None,
            api,
        }
    }

    /// The settings of the next capture.
    pub const fn draft(&self) -> &Draft {
        &self.draft
    }

    /// Takes the answers that came. Call it before each [Self::ui], and also while the panel is hidden.
    pub fn logic(&mut self, ctx: &Context) {
        self.read_device(ctx);
        let (api, job) = (&self.api, self.work.as_ref().map(|work| work.job));
        let load = move |api| sw_panels::answered(request::job(api, job));
        for done in self.work_feed.poll(ctx, || sw_panels::run(api, Spec::read("logic.job"), load)) {
            self.finish(ctx, done);
        }
        if self.work.is_some()
            && let Some(why) = self.work_feed.read_failure().map(ToString::to_string)
        {
            self.last = Some(Err(format!("The capture cannot be followed: {why}")));
        }
    }

    fn read_device(&mut self, ctx: &Context) {
        let (api, source) = (&self.api, self.source.clone());
        let load = move |api| sw_panels::answered(request::capabilities(api, source.clone()));
        for read in self.device.poll(ctx, || sw_panels::run(api, Spec::read("logic.capabilities"), load)) {
            let read = read.unwrap_or_else(|failure| Err(failure.to_string()));
            match read {
                Ok(can) => {
                    self.draft.fit(&can);
                    self.can = Some(can);
                    self.unread = None;
                    self.ask_for_streams();
                }
                Err(why) => {
                    self.unread = Some(why);
                    // a device that is busy or restarts answers later, without a change of the session
                    self.device.read_within(ctx, READ_AGAIN);
                }
            }
        }
        if let Some(why) = self.device.read_failure().map(ToString::to_string) {
            self.unread = Some(why);
        }
    }

    /// Asks once whether this version streams.
    fn ask_for_streams(&mut self) {
        let Ok(source) = self.source.clone() else { return };
        if matches!(self.streaming, Streaming::Unasked) {
            self.send("logic.streams", |api| request::streams(api, source));
        }
    }

    /// Sends the request `make` makes; one too many shows as refused.
    fn send<F>(&mut self, name: &'static str, make: impl FnOnce(sw_api::Caller) -> F)
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = &self.api;
        let sent = self.work_feed.send(|| sw_panels::spawn(api, name, |api| sw_panels::answered(make(api))));
        if let Err(full) = sent {
            self.last = Some(Err(full.to_string()));
        }
    }

    fn finish(&mut self, ctx: &Context, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(Done::Job(read)) => self.followed(read),
            Ok(Done::Started(way, Ok(job))) => {
                self.last = None;
                self.work = Some(Work { way, job, info: None });
                // it may have moved on before its answer came
                self.work_feed.read_within(ctx, Duration::ZERO);
            }
            Ok(Done::Started(way, Err(why))) => {
                let why = match why {
                    NotStarted::Unimplemented(why) if way == Way::Stream => {
                        self.streaming = Streaming::Lacking(why.clone());
                        why
                    }
                    NotStarted::Unimplemented(why) | NotStarted::Refused(why) => why,
                };
                self.last = Some(Err(format!("Not started: {why}")));
            }
            Ok(Done::Stopping(stopped)) => {
                if let Err(why) = stopped {
                    self.last = Some(Err(format!("Not cancelled: {why}")));
                }
                self.work_feed.read_within(ctx, Duration::ZERO);
            }
            Ok(Done::Streams(why)) => self.streaming = why.map_or(Streaming::Known, Streaming::Lacking),
            Err(failure) => self.last = Some(Err(format!("A request failed: {failure}"))),
        }
    }

    /// Takes how far the job is; one that ended leaves what it came to.
    fn followed(&mut self, read: Option<(JobId, Result<JobInfoOwned, String>)>) {
        let Some((job, info)) = read else { return };
        // an answer about the job before this one
        let Some(work) = self.work.as_mut().filter(|work| work.job == job) else {
            return;
        };
        let ended = match &info {
            Ok(info) => match &info.state {
                JobStateOwned::Running => None,
                JobStateOwned::Done if work.way == Way::Capture => Some(Ok("Captured: the lane is on the timeline".to_owned())),
                JobStateOwned::Done => Some(Ok("Recorded: the lane is on the timeline".to_owned())),
                JobStateOwned::Failed { error } => Some(Err(format!("Failed: {}", error.as_str()))),
                JobStateOwned::Cancelled if work.way == Way::Capture => Some(Ok("Cancelled: nothing was kept".to_owned())),
                JobStateOwned::Cancelled => Some(Ok("Stopped".to_owned())),
                _ => Some(Err("The job is in a state of a newer version".to_owned())),
            },
            Err(why) => Some(Err(format!("The job cannot be followed: {why}"))),
        };
        if ended.is_some() {
            self.last = ended;
            self.work = None;
        } else {
            work.info = info.ok();
        }
    }

    /// Why the settings are not sent: a text that cannot be read, or what the analyzer cannot do.
    fn refusal(&self) -> Option<Refusal> {
        self.typed.refusal().or_else(|| Refusal::of(&self.draft, self.can.as_ref()?))
    }

    /// Draws the settings, the buttons and the capture under way, and does what the person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let margin = Tokens::of_ui(ui).space.m;
        Frame::new().inner_margin(margin).show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("logic.panel")
                .auto_shrink([false, true])
                .show(ui, |ui| self.pieces(ui));
        });
    }

    fn pieces(&mut self, ui: &mut Ui) {
        if let Some(why) = &self.unread {
            ve_theme::props::notice(ui, Tone::Crit, format!("The analyzer cannot be reached: {why}"));
        }
        let refusal = self.refusal();
        if let Some(can) = &self.can {
            let (draft, typed) = (&mut self.draft, &mut self.typed);
            let mut sheet = Sheet { can, draft, typed, refusal: refusal.as_ref(), link: self.link };
            lines::ui(ui, &mut sheet);
            ui.separator();
            fields::ui(ui, &mut sheet);
        }
        ui.separator();
        self.buttons(ui, refusal.as_ref());
        self.progress(ui);
        sw_panels::outcome(ui, self.last.as_ref());
    }

    /// Why nothing can be started now, whatever the settings are.
    fn busy(&self) -> Option<&'static str> {
        if self.can.is_none() || self.unread.is_some() {
            return Some("The analyzer cannot be reached");
        }
        if self.work.is_some() {
            return Some(RUNS);
        }
        (self.work_feed.commands_waiting() > 0).then_some(ASKING)
    }

    /// Why no stream can be started, whatever the settings are.
    fn stream_off(&self) -> Option<String> {
        match &self.streaming {
            Streaming::Lacking(why) => Some(why.clone()),
            Streaming::Known => self.busy().map(str::to_owned),
            Streaming::Unasked => Some(self.busy().unwrap_or(ASKING).to_owned()),
        }
    }

    fn buttons(&mut self, ui: &mut Ui, refusal: Option<&Refusal>) {
        let refused = refusal.map(|refusal| refusal.why.clone());
        let no_capture = self.busy().map(str::to_owned).or_else(|| refused.clone());
        let no_stream = self.stream_off().or(refused);
        let no_cancel = match &self.work {
            None => Some("Nothing runs that this panel started"),
            Some(_) => (self.work_feed.commands_waiting() > 0).then_some(ASKING),
        };
        ui.horizontal(|ui| {
            let about = "Arms the analyzer, waits for the trigger and reads the samples onto a lane of the timeline";
            let capture = ui.add(ActionButton::new("Capture", about).primary().disabled_because(no_capture));
            let about = "Records the ticked channels onto a lane until it is cancelled. Depth and trigger are not used.";
            let stream = ui.add(ActionButton::new("Stream", about).disabled_because(no_stream));
            let about = "Stops what the analyzer does. A capture that is not whole keeps nothing.";
            let cancel = ui.add(ActionButton::new("Cancel", about).disabled_because(no_cancel));
            if let Some(refusal) = refusal {
                ve_basics::hover_link(ui, cause(self.link, refusal.field), &capture);
            }
            if capture.clicked() {
                self.capture();
            }
            if stream.clicked() {
                self.stream();
            }
            if cancel.clicked() {
                self.cancel();
            }
        });
    }

    fn capture(&mut self) {
        match (self.source.clone(), self.draft.capture()) {
            (Ok(source), Ok(config)) => self.send("logic.capture", |api| request::capture(api, source, config)),
            (Err(why), _) | (_, Err(why)) => self.last = Some(Err(why)),
        }
    }

    fn stream(&mut self) {
        let Some(can) = &self.can else { return };
        match (self.source.clone(), self.draft.stream(can)) {
            (Ok(source), Ok(config)) => self.send("logic.stream", |api| request::stream(api, source, config)),
            (Err(why), _) | (_, Err(why)) => self.last = Some(Err(why)),
        }
    }

    fn cancel(&mut self) {
        if let Some(job) = self.work.as_ref().map(|work| work.job) {
            self.send("logic.cancel", |api| request::cancel(api, job));
        }
    }

    /// What the job does now and how far it is.
    fn progress(&self, ui: &mut Ui) {
        let Some(work) = &self.work else { return };
        let (part, phase) = match &work.info {
            Some(info) => (f32::from(info.done.get()) / WHOLE, info.phase.as_str()),
            None => (0.0, "starting"),
        };
        let bar = ui.add(ProgressBar::new(part.clamp(0.0, 1.0)).text(phase));
        bar.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, format!("Progress: {phase}")));
        let percent = format!("{:.0} %", part * 100.0);
        Tip::new("Progress")
            .value(percent)
            .text("What the analyzer does now. The bar tells how much was read out of it.")
            .show(bar);
    }
}
