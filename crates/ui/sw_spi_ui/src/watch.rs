//! The watch of the bus: a job of the session, started and stopped here (SPI-2). It goes on when the panel closes.

use crate::calls::{Bus, Done};
use egui::{Button, Context, Ui};
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{ChangeKind, JobId, JobInfoOwned, JobStateOwned, Jobs as _, Session as _, Spi as _};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_si::Millis;
use ww_spi::SpiMonitorConfig;

/// The command whose jobs are watches, as a job names it.
const COMMAND: &str = "session.spi.watch";
/// How long after a list that failed it is read again.
const AGAIN: Millis<u32> = Millis::new(2_000);
/// Why a bus without a monitor is not watched.
const NO_MONITOR: &str = "this bus has no monitor. Its device can only send on it";

/// What the person asks of the watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Watch the bus.
    Start,
    /// Stop this job.
    Stop(JobId),
}

/// The watches there are.
pub(crate) struct Listed {
    /// The job of this panel when the list was asked for.
    mine: Option<JobId>,
    jobs: Vec<JobInfoOwned>,
}

/// The watch of this panel, and those it did not start.
pub(crate) struct Watch {
    feed: Feed<Listed, Failed, Changes>,
    mine: Option<JobId>,
    /// The other watches that run.
    others: Vec<JobInfoOwned>,
    /// Why the last one ended by itself.
    ended: Option<String>,
    /// Why the last list of the jobs could not be read.
    unread: Option<String>,
}

impl Watch {
    /// No watch yet; those of the session of `api` are followed.
    pub(crate) fn new(api: Api) -> Self {
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Jobs | ChangeKind::Sessions | ChangeKind::Gap);
        Self {
            feed: sw_panels::following(api, shows),
            mine: None,
            others: Vec::new(),
            ended: None,
            unread: None,
        }
    }

    /// Whether this panel watches the bus.
    pub(crate) const fn is_on(&self) -> bool {
        self.mine.is_some()
    }

    /// The bus is watched by `job` now.
    pub(crate) fn started(&mut self, ctx: &Context, job: JobId) {
        self.mine = Some(job);
        self.ended = None;
        self.feed.read_within(ctx, Duration::ZERO);
    }

    /// Takes the list that came and reads the next one when the jobs changed.
    pub(crate) fn logic(&mut self, ctx: &Context, api: &Api) {
        let mine = self.mine;
        let came = self.feed.poll(ctx, || sw_panels::run(api, Spec::read("spi.jobs"), move |api| list(api, mine)));
        for listed in came.into_iter().flatten() {
            self.take(listed);
            self.unread = None;
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, AGAIN) {
            self.unread = Some(format!("The jobs of the session cannot be read: {why}"));
        }
    }

    fn take(&mut self, listed: Listed) {
        let is_running = |job: &JobInfoOwned| matches!(job.state, JobStateOwned::Running);
        // a list asked for before the watch began does not have it
        if let Some(mine) = self.mine.filter(|_| listed.mine == self.mine) {
            match listed.jobs.iter().find(|job| job.id == mine).map(|job| &job.state) {
                Some(JobStateOwned::Running) => {}
                Some(JobStateOwned::Failed { error }) => {
                    self.mine = None;
                    self.ended = Some(format!("The watch ended: {}", error.as_str()));
                }
                _ => self.mine = None,
            }
        }
        let mine = self.mine;
        self.others = listed.jobs.into_iter().filter(|job| is_running(job) && Some(job.id) != mine).collect();
    }

    /// Draws the buttons and the watches that run. `off` says why no request can be made now, `bus` is there once it is reached.
    pub(crate) fn ui(&self, ui: &mut Ui, bus: Option<&Bus>, off: Option<&str>) -> Option<Asked> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            let why = start_off(bus, self.is_on()).or(off);
            let start = ui.add_enabled(why.is_none(), Button::new("Watch"));
            let about = "Records every transfer on the bus, read by the mode, bit order and word above. It goes on when this panel closes";
            if Tip::new("Watch").text(about).off_because(why).show(start).clicked() {
                asked = Some(Asked::Start);
            }
            let why = off.or(self.mine.is_none().then_some("this panel does not watch the bus"));
            let stop = ui.add_enabled(why.is_none(), Button::new("Stop"));
            let stop = Tip::new("Stop").text("Ends the watch. What it recorded stays").off_because(why).show(stop);
            if stop.clicked() {
                asked = self.mine.map(Asked::Stop);
            }
            if self.is_on() {
                ui.colored_label(Tone::Good.ink(&ve_theme::Tokens::of_ui(ui)), "Watching");
            }
        });
        for (job, nth) in self.others.iter().zip(1_u32..) {
            asked = other(ui, (job, nth), off).or(asked);
        }
        for why in self.ended.iter().chain(&self.unread) {
            props::notice(ui, Tone::Warn, why.as_str());
        }
        asked
    }
}

/// A watch that this panel did not start: the session does not say of which bus.
fn other(ui: &mut Ui, (job, nth): (&JobInfoOwned, u32), off: Option<&str>) -> Option<Asked> {
    let row = ui.horizontal_wrapped(|ui| {
        let phase = job.phase.as_str();
        let text = if phase.is_empty() { "running" } else { phase };
        let label = ui.muted_label(format!("Another watch of an SPI bus: {text}"));
        Tip::new("Another watch")
            .text("This panel did not start it, and the session does not tell which bus it is on")
            .show(label);
        let stop = ui.add_enabled(off.is_none(), Button::new("Stop it"));
        crate::named::name(&stop, egui::Role::Button, &format!("Stop other watch {nth}"));
        let stop = Tip::new("Stop it").text("Ends that watch. What it recorded stays").off_because(off).show(stop);
        stop.clicked().then_some(Asked::Stop(job.id))
    });
    row.inner
}

/// Why no watch can start on `bus`, whatever else goes on.
fn start_off(bus: Option<&Bus>, is_on: bool) -> Option<&'static str> {
    match bus {
        None => Some("the bus cannot be reached"),
        Some(bus) if !bus.has_monitor => Some(NO_MONITOR),
        Some(_) => is_on.then_some("the bus is watched already"),
    }
}

/// The watches of the session, those that ended lately among them.
async fn list(api: Caller, mine: Option<JobId>) -> Result<Listed, Failed> {
    let jobs = api.session().jobs().list(&api.cx()).await?.into_inner();
    let jobs = jobs.into_iter().filter(|job| job.path.as_str() == COMMAND).collect();
    Ok(Listed { mine, jobs })
}

/// Starts a watch of `bus`, read as `config` says.
pub(crate) async fn start(api: Caller, bus: SourceRefOwned, config: SpiMonitorConfig) -> Done {
    let session = api.session();
    let job = session.spi().watch(&api.cx(), bus, config).await;
    Done::Watched(job.map_err(|error| error.to_string()))
}

/// Stops the watch `job`.
pub(crate) async fn stop(api: Caller, job: JobId) -> Done {
    let session = api.session();
    let stopped = session.jobs().cancel(&api.cx(), job).await;
    Done::Stopped(stopped.map_err(|error| error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_tree::device::Target;

    fn bus(has_monitor: bool) -> Bus {
        Bus {
            target: Target { role: "la0".to_owned(), loaded: None, tag: None },
            transfer: Vec::new(),
            configure: Vec::new(),
            has_monitor,
            limits: Err("not asked".to_owned()),
        }
    }

    #[test]
    fn a_bus_without_a_monitor_says_why_it_is_not_watched() {
        assert_eq!(start_off(Some(&bus(false)), false), Some(NO_MONITOR));
        assert_eq!(start_off(Some(&bus(true)), false), None);
        assert!(start_off(Some(&bus(true)), true).is_some(), "one watch at a time");
        assert!(start_off(None, false).is_some(), "no bus, no watch");
    }
}
