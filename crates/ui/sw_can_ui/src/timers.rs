//! The frames sent on a timer on the panel's bus (CAN-7): what runs, whoever started it, and which of them this panel
//! started, so that they end with it.

use crate::draft::frame_text;
use crate::sections::section;
use egui::{Button, Context, Role, Ui, WidgetInfo};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_actors_api::Actors as _;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{Can as _, CanTimerId, CanTimerOwned, Session as _, SessionError};
use sw_panels::{Api, Failed, every};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{Tip, Tone, UiExt as _, props};
use wire_weaver::call::CallError;
use ww_can_bus::FrameOwned;
use ww_si::Millis;

/// How often the list is read: no change of the session tells how far the counts are.
const READ_EVERY: Duration = Duration::from_secs(1);
/// Most timers shown before the rest is folded away.
const SHOWN_MAX: usize = 4;

/// The timers one panel started and that may still run, shared with its calls on their way.
#[derive(Clone, Default)]
pub(crate) struct Mine(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    ids: Vec<CanTimerId>,
    /// The panel is gone: what starts now is stopped at once.
    is_gone: bool,
}

impl Mine {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Those that may still run.
    pub(crate) fn ids(&self) -> Vec<CanTimerId> {
        self.held().ids.clone()
    }

    /// Takes over `id`; false when the panel is gone.
    fn keep(&self, id: CanTimerId) -> bool {
        let mut held = self.held();
        if !held.is_gone {
            held.ids.push(id);
        }
        !held.is_gone
    }

    fn forget(&self, ended: &[CanTimerId]) {
        self.held().ids.retain(|id| !ended.contains(id));
    }

    /// The panel goes: those that may still run, which it has to stop.
    pub(crate) fn leave(&self) -> Vec<CanTimerId> {
        let mut held = self.held();
        held.is_gone = true;
        std::mem::take(&mut held.ids)
    }
}

/// Sends `frame` on `bus` every `every` from now on, as one of `mine`.
pub(crate) async fn start(api: Caller, (bus, frame): (SourceRefOwned, FrameOwned), every: Millis<u32>, mine: Mine) -> Result<(), String> {
    let session = api.session();
    let started = session.can().send_every(&api.cx(), bus, frame, every).await;
    let id = started.map_err(|error| error.to_string())?;
    if mine.keep(id) {
        Ok(())
    } else {
        stop(api.clone(), vec![id], mine).await
    }
}

/// Stops the timers `ids`; one that ended meanwhile is stopped. The first refusal is told, after all were tried.
pub(crate) async fn stop(api: Caller, ids: Vec<CanTimerId>, mine: Mine) -> Result<(), String> {
    let session = api.session();
    let mut refused = None;
    for id in ids {
        match session.can().stop_sending(&api.cx(), id).await {
            Ok(()) | Err(CallError::Api(SessionError::UnknownJob)) => mine.forget(&[id]),
            Err(why) => refused = refused.or(Some(why.to_string())),
        }
    }
    refused.map_or(Ok(()), Err)
}

/// A timer of the bus.
pub(crate) struct Listed {
    timer: CanTimerOwned,
    /// The name of who started it.
    by: String,
}

/// The timers of `bus`, the oldest first. One of `mine` that ended is forgotten.
async fn listed(api: Caller, bus: SourceRefOwned, mine: Mine) -> Result<Vec<Listed>, Failed> {
    let cx = api.cx();
    // one that starts while the list is on its way is not in it, and runs
    let mut ended = mine.ids();
    let timers = api.session().can().sending(&cx).await?.into_inner();
    ended.retain(|id| timers.iter().all(|timer| timer.id != *id));
    mine.forget(&ended);
    let here: Vec<_> = timers.into_iter().filter(|timer| timer.bus == bus).collect();
    if here.is_empty() {
        return Ok(Vec::new());
    }
    let actors = api.actors().list(&cx).await?.into_inner();
    let named = |timer: CanTimerOwned| {
        let by = actors.iter().find(|actor| actor.id == timer.by);
        let by = by.map_or_else(|| "a caller that left".to_owned(), |actor| sw_panels::shown(&actor.name));
        Listed { timer, by }
    };
    Ok(here.into_iter().map(named).collect())
}

/// The timers of the bus as the panel shows them.
pub(crate) struct Timers {
    bus: Result<SourceRefOwned, String>,
    feed: Feed<Vec<Listed>, Failed>,
    listed: Vec<Listed>,
    /// Why the list was not read.
    failed: Option<String>,
    mine: Mine,
}

impl Timers {
    /// The timers of `bus`; none for a bus without a name.
    pub(crate) fn new(bus: Result<SourceRefOwned, String>) -> Self {
        Self {
            bus,
            feed: Feed::new(READ_EVERY),
            listed: Vec::new(),
            failed: None,
            mine: Mine::default(),
        }
    }

    /// Those this panel started.
    pub(crate) const fn mine(&self) -> &Mine {
        &self.mine
    }

    /// Has the list read again now: a timer was started or stopped.
    pub(crate) fn changed(&mut self, ctx: &Context) {
        self.feed.read_within(ctx, Duration::ZERO);
    }

    /// Takes the list that came.
    pub(crate) fn logic(&mut self, ctx: &Context, api: &Api) {
        let Ok(bus) = &self.bus else { return };
        let (bus, mine) = (bus.clone(), self.mine.clone());
        let read = || sw_panels::run(api, Spec::read("can.timers"), move |api| listed(api, bus.clone(), mine.clone()));
        for listed in self.feed.poll(ctx, read).into_iter().flatten() {
            self.listed = listed;
        }
        self.failed = self.feed.read_failure().map(ToString::to_string);
    }

    /// Draws a line per timer under a head with their count; the one the person stops. `busy` says why none can be stopped now.
    /// Until the person opened or folded it, `is_open` is `None`, and it is open while a timer runs.
    pub(crate) fn ui(&self, ui: &mut Ui, is_open: &mut Option<bool>, busy: Option<&str>) -> Option<CanTimerId> {
        if let Some(why) = &self.failed {
            props::notice(ui, Tone::Warn, format!("What is sent on a timer is not known: {why}"));
        }
        let about = "The frames the app sends again and again on this bus, started here, by an agent or by a script";
        let count = self.listed.len().to_string();
        let was_open = is_open.unwrap_or(!self.listed.is_empty());
        let (now, asked) = section(ui, ("On a timer", &count, about), was_open, |ui| self.lines(ui, busy));
        if now != was_open {
            *is_open = Some(now);
        }
        asked.flatten()
    }

    /// Draws the head with `why` no timer can run here below it.
    pub(crate) fn off_ui(ui: &mut Ui, is_open: &mut Option<bool>, why: &str) {
        let was_open = is_open.unwrap_or_default();
        let (now, _) = section(ui, ("On a timer", "0", why), was_open, |ui| props::hint(ui, why));
        if now != was_open {
            *is_open = Some(now);
        }
    }

    fn lines(&self, ui: &mut Ui, busy: Option<&str>) -> Option<CanTimerId> {
        if self.listed.is_empty() {
            props::hint(ui, "No frame is on a timer. Send every starts the one above.");
        }
        let mine = self.mine.ids();
        let mut asked = None;
        let mut lines = self.listed.iter().zip(1_usize..);
        for (listed, nth) in lines.by_ref().take(SHOWN_MAX) {
            asked = asked.or(line(ui, (listed, nth), &mine, busy));
        }
        if self.listed.len() > SHOWN_MAX {
            // spirit-level: allow(ui-more-count) the header of a fold that opens to every timer
            let header = format!("{} more on a timer", self.listed.len() - SHOWN_MAX);
            let (header, rest) =
                ve_basics::fold_rest(ui, "can.timers", header, |ui| lines.fold(None, |asked, one| asked.or(line(ui, one, &mine, busy))));
            Tip::new("More on a timer").text("Shows the timers started last").show(header);
            asked = asked.or(rest.flatten());
        }
        asked
    }
}

/// Draws the timer `listed`, the `nth` from 1; its number when the person stops it.
fn line(ui: &mut Ui, (listed, nth): (&Listed, usize), mine: &[CanTimerId], busy: Option<&str>) -> Option<CanTimerId> {
    let Listed { timer, by } = listed;
    ui.horizontal_wrapped(|ui| {
        Tip::new("Frame")
            .text("The identifier and the data that are sent")
            .show(ui.monospace(frame_text(&timer.frame)));
        let every = ui.label(format!("every {}", every::text(timer.every)));
        Tip::new("Every")
            .text("The time between two sends. The app keeps it, so it varies by some milliseconds")
            .show(every);
        let sent = ui.label(format!("{} sent", timer.sent.get()));
        Tip::new("Sent count").text("How often the device took the frame").show(sent);
        let missed = format!("{} missed", timer.missed.get());
        let missed = if timer.missed.get() > 0 {
            let color = Tone::Warn.ink(&ve_theme::Tokens::of_ui(ui));
            ui.colored_label(color, missed)
        } else {
            ui.label(missed)
        };
        Tip::new("Missed count")
            .text("How often it was not sent: the device's queue was full, or the time was over before the last send ended")
            .show(missed);
        let by = if mine.contains(&timer.id) {
            format!("by {by}, here")
        } else {
            format!("by {by}")
        };
        Tip::new("Started by")
            .text("Who started it. One started here ends with this panel")
            .show(ui.muted_label(by));
        let stop = ui.add_enabled(busy.is_none(), Button::new("Stop"));
        stop.widget_info(|| WidgetInfo::labeled(Role::Button, stop.enabled(), format!("Stop timer {nth}")));
        let stop = Tip::new("Stop").text("Ends the timer, whoever started it").off_because(busy).show(stop);
        stop.clicked().then_some(timer.id)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_that_starts_after_its_panel_went_is_not_kept() {
        let mine = Mine::default();
        assert!(mine.keep(CanTimerId(1)), "the panel is there");
        assert!(mine.keep(CanTimerId(2)), "the panel is there");
        mine.forget(&[CanTimerId(1)]);
        assert_eq!(mine.leave(), [CanTimerId(2)]);
        assert!(!mine.keep(CanTimerId(3)), "the panel is gone, so its caller has to stop it");
        assert!(mine.ids().is_empty());
    }
}
