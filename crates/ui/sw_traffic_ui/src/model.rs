//! What the panel follows and asks for.

use crate::widget::Chosen;
use core::time::Duration;
use egui::Context;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_capture_api::Capture as _;
use sw_api::sw_traffic_api::{Traffic as _, TrafficSourcesOwned, TrafficSpecOwned};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;

/// How often the cards, the programs and the capture are looked at.
const LOOK: Duration = Duration::from_secs(1);

/// Why a second click does nothing: its button is off then.
const BUSY: &str = "The start or stop before it has no answer yet.";

/// The sources and the capture as the panel knows them.
pub(crate) struct Model {
    api: Api,
    /// The project in front, which the calls go to.
    project: SessionId,
    seen: Option<TrafficSourcesOwned>,
    reading: Option<Promise<TrafficSourcesOwned, Failed>>,
    /// When the last read began, in the time of the window.
    read_at: Option<Duration>,
    /// Why the last read failed.
    unread: Option<String>,
    acts: Started<()>,
    /// Why the last start or stop failed.
    failed: Option<String>,
}

impl Model {
    pub(crate) fn new(api: Api, project: SessionId) -> Self {
        Self {
            api,
            project,
            seen: None,
            reading: None,
            read_at: None,
            unread: None,
            acts: Started::with_max(1),
            failed: None,
        }
    }

    /// Takes what came since the last frame, and reads again once a second.
    pub(crate) fn follow(&mut self, ctx: &Context, commands: &Commands) {
        let project = commands.focused();
        if core::mem::replace(&mut self.project, project) != project {
            (self.seen, self.reading, self.read_at, self.failed) = (None, None, None, None);
        }
        for done in self.acts.poll() {
            self.failed = done.err().map(|why| why.to_string());
            // what it changed shows at once
            self.read_at = None;
        }
        if let Some(mut reading) = self.reading.take_if(|reading| !reading.is_waiting()) {
            match reading.take() {
                Some(Ok(seen)) => (self.seen, self.unread) = (Some(seen), None),
                Some(Err(why)) => self.unread = Some(why.to_string()),
                None => {}
            }
        }
        let now = Duration::try_from_secs_f64(ctx.input(|input| input.time)).unwrap_or_default();
        let is_due = self.read_at.is_none_or(|at| now.saturating_sub(at) >= LOOK);
        if is_due && self.reading.is_none() {
            self.read_at = Some(now);
            let call = |caller: sw_api::Caller| async move { caller.traffic().sources(&caller.cx()).await.map_err(Failed::from) };
            self.reading = Some(sw_panels::run(&self.api, Spec::read("traffic.sources"), call));
        }
        ctx.request_repaint_after(LOOK);
    }

    pub(crate) const fn seen(&self) -> Option<&TrafficSourcesOwned> {
        self.seen.as_ref()
    }

    /// Why the last read, start or stop failed.
    pub(crate) fn failure(&self) -> Option<&str> {
        self.failed.as_deref().or(self.unread.as_deref())
    }

    /// Whether a start or a stop waits for its answer.
    pub(crate) fn is_busy(&self) -> bool {
        !self.acts.is_empty()
    }

    /// Starts the capture of what was `chosen` among the `ready` sources.
    pub(crate) fn record(&mut self, ready: &[String], chosen: &Chosen) {
        let spec = match spec(ready, chosen) {
            Ok(spec) => spec,
            Err(why) => {
                self.failed = Some(why.to_owned());
                return;
            }
        };
        let api = &self.api;
        let begun = self.acts.start(|| {
            sw_panels::spawn(api, "traffic.record", move |caller| async move {
                caller.traffic().record(&caller.cx(), spec).await.map(drop).map_err(Failed::from)
            })
        });
        self.failed = begun.err().map(|_| BUSY.to_owned());
    }

    /// Stops the capture that runs, and lets the other sources of the recording go on.
    pub(crate) fn stop(&mut self) {
        let Some(run) = self.seen.as_ref().and_then(|seen| seen.running.as_ref()) else {
            return;
        };
        let source = run.source.clone();
        let api = &self.api;
        let begun = self.acts.start(|| {
            sw_panels::spawn(api, "capture.stop", move |caller| async move {
                let sources = MaxLen::new(vec![source]).map_err(|_| Failed::new("one source is too many"))?;
                caller.capture().stop(&caller.cx(), Some(sources)).await.map(drop).map_err(Failed::from)
            })
        });
        self.failed = begun.err().map(|_| BUSY.to_owned());
    }
}

/// What a start asks for, or what is too long in it.
fn spec(ready: &[String], chosen: &Chosen) -> Result<TrafficSpecOwned, &'static str> {
    let sources = ready.iter().map(|id| MaxLen::new(id.clone())).collect::<Result<Vec<_>, _>>();
    let settings = Some(chosen.settings.clone()).filter(|settings| !settings.is_empty());
    let settings = settings.map(MaxLen::new).transpose().map_err(|_| "The settings are too long.")?;
    Ok(TrafficSpecOwned {
        sources: sources.ok().and_then(|ids| MaxLen::new(ids).ok()).ok_or("One capture takes at most 16 sources.")?,
        others: chosen.others,
        program: None,
        settings,
    })
}
