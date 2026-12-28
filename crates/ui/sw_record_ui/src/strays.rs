//! The recordings the project holds on no tape, as a crash or a full disk leaves them (REC-24): one line at the end of the
//! panel that unfolds to each with its time, its length and the button that puts it on a tape.

use crate::row;
use egui::{Context, Ui};
use sw_api::Caller;
use sw_api::sw_api_types::RunId;
use sw_api::sw_session_api::{ChangeKind, STRAYS_MAX, StrayRunOwned};
use sw_panels::{Api, Changes, Failed, clock};
use ve_basics::FoldRest;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use wire_weaver::call::CallError;
use ww_si::Millis;

/// The button that puts a recording on a tape.
pub const ADOPT: &str = "Put on a tape";
/// What it does.
const ADOPT_TIP: &str = "Makes a tape named after the source and puts the recording on it. Undo does not take it back.";
/// Why it is off while a recording is put on a tape.
const ADOPTING: &str = "Another recording is being put on a tape";
/// What the line is.
const ABOUT: &str = "The project holds these recordings, but no tape lists them: the app or the PC stopped before the \
    project was saved, or the disk was full. A recording left here stays in the project and is listed at each opening.";

/// How long after a failed read the panel reads again.
const RETRY: Millis<u32> = Millis::new(5_000);

/// What a finished call gives.
enum Done {
    /// The recordings on no tape.
    Listed(Vec<StrayRunOwned>),
    /// One was put on a tape, or why not.
    Adopted(Result<(), String>),
}

/// The recordings on no tape, and the calls about them.
pub(crate) struct Strays {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    listed: Vec<StrayRunOwned>,
    /// Why the last command failed.
    failed: Option<String>,
    /// Why the last read failed; `None` once one succeeds.
    unread: Option<String>,
}

impl Strays {
    /// Those of the session of `api`.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), shows),
            api,
            listed: Vec::new(),
            failed: None,
            unread: None,
        }
    }

    /// Reads when a tape or a recording changed and takes the answers; never blocks.
    pub(crate) fn poll(&mut self, ctx: &Context) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("record.on_no_tape"), listed)) {
            match done {
                Ok(Done::Listed(listed)) => {
                    self.listed = listed;
                    self.unread = None;
                }
                Ok(Done::Adopted(result)) => {
                    self.failed = result.err().map(|why| format!("The recording was not put on a tape: {why}"));
                }
                Err(failure) => self.failed = Some(format!("The recording was not put on a tape: {failure}")),
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            self.unread = Some(format!("The recordings on no tape could not be read: {why}"));
        }
    }

    /// The line and, unfolded, a row for each recording; nothing while every recording is on a tape.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        for why in self.failed.iter().chain(&self.unread) {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
        if self.listed.is_empty() {
            return;
        }
        let mut fold = FoldRest::new(ui, "record.on_no_tape");
        let header = fold.header(ui, title(self.listed.len()));
        Tip::new("Recordings on no tape").text(ABOUT).show(header);
        let off = (self.feed.commands_waiting() > 0).then_some(ADOPTING);
        let asked = fold.body(ui, |ui| {
            let mut asked = None;
            for stray in &self.listed {
                let id = (stray.run.record, stray.run.nonce);
                if ui.push_id(id, |ui| stray_row(ui, stray, off)).inner {
                    asked = Some(stray.run);
                }
            }
            asked
        });
        if let Some(run) = asked.flatten() {
            self.adopt(run);
        }
    }

    fn adopt(&mut self, run: RunId) {
        let api = &self.api;
        let make = || sw_panels::run(api, Spec::command("record.adopt"), move |api| adopted(api, run));
        self.failed = match self.feed.send(make) {
            Ok(_) => None,
            Err(_) => Some("The recording was not put on a tape: too many commands wait".to_owned()),
        };
    }
}

/// Whether `what` may put a recording on a tape or leave one on none.
fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Gap)
}

/// The line over `count` recordings.
// spirit-level: allow(exact-units-plain-number) the length of a list, for the words
fn title(count: usize) -> String {
    match count {
        1 => "1 recording on no tape".to_owned(),
        // the session lists no more at once
        STRAYS_MAX.. => format!("{STRAYS_MAX} or more recordings on no tape"),
        _ => format!("{count} recordings on no tape"),
    }
}

/// `stray` in a row: its source, when it was recorded, how long it is and its button, which `off` turns off; whether it
/// was clicked.
fn stray_row(ui: &mut Ui, stray: &StrayRunOwned, off: Option<&str>) -> bool {
    let button = |ui: &mut Ui| ui.add(ActionButton::new(ADOPT, ADOPT_TIP).disabled_because(off)).clicked();
    ui.horizontal_wrapped(|ui| {
        Tip::new("Source")
            .text("What it was recorded from. The tape gets this name.")
            .show(ui.label(stray.name.as_str()));
        Tip::new("Recorded").text(when_tip(stray)).show(ui.muted_label(when(stray)));
        let length = row::length(stray.length);
        Tip::new("Length")
            .text("From its first item to its last, in minutes and seconds")
            .show(ui.muted_label(length));
        button(ui)
    })
    .inner
}

/// When `stray` was recorded: the date, else its place on the timeline.
fn when(stray: &StrayRunOwned) -> String {
    match (stray.began, stray.start) {
        (Some(began), _) => clock::day_and_time(began),
        (None, Some(start)) => clock::text(start),
        (None, None) => "time not known".to_owned(),
    }
}

fn when_tip(stray: &StrayRunOwned) -> &'static str {
    match (stray.began, stray.start) {
        (Some(_), _) => "When it was recorded, in UTC. It stands there on the timeline once it is on a tape.",
        (None, Some(_)) => "Where it starts on the timeline, in hours, minutes and seconds",
        (None, None) => "Nothing tells when it was recorded. On a tape it starts now, and it can be moved.",
    }
}

/// The recordings on no tape; none from a session that does not tell them.
async fn listed(api: Caller) -> Result<Done, Failed> {
    match api.session().tapes().on_no_tape(&api.cx()).await {
        Ok(found) => Ok(Done::Listed(found.into_inner())),
        Err(CallError::Unavailable(_)) => Ok(Done::Listed(Vec::new())),
        Err(error) => Err(error.into()),
    }
}

async fn adopted(api: Caller, run: RunId) -> Result<Done, Failed> {
    let result = api.session().tapes().adopt(&api.cx(), run).await;
    Ok(Done::Adopted(result.map(|_tape| ()).map_err(|error| error.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::SessionTime;
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn stray(start: Option<i64>, began: Option<i64>) -> StrayRunOwned {
        StrayRunOwned {
            run: RunId { record: [1; 16], nonce: 1 },
            name: MaxLen::new("mic0".to_owned()).expect("short"),
            start: start.map(|at| SessionTime::new(Nanos::new(at))),
            began: began.map(Nanos::new),
            length: Nanos::new(75_000_000_000),
        }
    }

    #[test]
    fn a_row_tells_the_date_else_the_place_else_that_nothing_is_known() {
        assert_eq!(when(&stray(Some(0), Some(1_798_293_780_000_000_000))), "26 Dec 2026, 14:03 UTC");
        assert_eq!(when(&stray(Some(1_500_000_000), None)), "00:00:01.500");
        assert_eq!(when(&stray(None, None)), "time not known");
    }

    #[test]
    fn the_line_counts_and_says_when_there_may_be_more() {
        assert_eq!(title(1), "1 recording on no tape");
        assert_eq!(title(3), "3 recordings on no tape");
        assert_eq!(title(STRAYS_MAX), "64 or more recordings on no tape");
    }
}
