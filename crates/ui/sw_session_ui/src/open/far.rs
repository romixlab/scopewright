//! The offer to move a file near the rest of the session (FILE-13): a file with a date stands at that date, which may be
//! months from everything else. The bottom bar says so and offers to move it; it never moves by itself.
//!
//! It is offered for the files read in this window alone, so a project that opens with such a file asks nothing. Each file is
//! offered once: moved or left, the bar does not ask again, also where an undo puts it back.

use crate::notice::Notice;
use std::collections::BTreeSet;
use sw_api::Caller;
use sw_api::sw_api_types::{RunId, SessionSpan, SessionTime};
use sw_api::sw_session_api::{ChangeKind, FarFilesOwned, MOVE_RUNS_MAX};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_dash::Item;
use ve_theme::Tone;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The button that moves the files near the rest of the session.
pub const MOVE_NEAR: &str = "Move near";
/// The button that leaves them where they stand.
pub const LEAVE_FAR: &str = "Leave it";

/// The start of the ids of the offers' bar items.
const PREFIX: &str = "open.far.";
/// Most files read in this window that an offer may still come for; one past them is moved by the command alone.
const READ_MAX: usize = MOVE_RUNS_MAX;
/// How long after a failed read the session is read again.
const RETRY: Millis<u32> = Millis::new(5_000);
/// A day.
const DAY: SessionSpan = SessionSpan::new(86_400_000_000_000);

/// What a finished call gives.
enum Done {
    /// The files far from the rest.
    Listed(Vec<FarFilesOwned>),
    /// The files so named were moved, or why not.
    Moved {
        /// Their name.
        named: String,
        /// The earliest of them.
        first: Option<RunId>,
        /// Why the move failed.
        result: Result<(), String>,
    },
}

/// What a poll came to.
#[derive(Default)]
pub(super) struct Polled {
    /// What the person is told.
    pub(super) notices: Vec<Notice>,
    /// The runs moved, which the timeline shows at their new place.
    pub(super) moved: Vec<RunId>,
}

/// The offers, and the calls about them.
pub(super) struct Far {
    api: Api,
    feed: Feed<Done, Failed, Changes>,
    /// The runs of the files read in this window that were neither moved nor left yet.
    read: BTreeSet<RunId>,
    listed: Vec<FarFilesOwned>,
    /// The last read failed, and the person was told.
    is_unread: bool,
}

impl Far {
    /// The offers of the session of `api`.
    pub(super) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), shows),
            api,
            read: BTreeSet::new(),
            listed: Vec::new(),
            is_unread: false,
        }
    }

    /// Notes that the file of `run` was read in this window: it is offered once it stands far from the rest.
    pub(super) fn push(&mut self, run: RunId) {
        if self.read.len() < READ_MAX {
            self.read.insert(run);
        }
    }

    /// Reads which files stand far from the rest when the tapes changed, and takes the answers; never blocks. A window that
    /// read no file asks nothing.
    pub(super) fn poll(&mut self, ctx: &egui::Context) -> Polled {
        let mut polled = Polled::default();
        if self.read.is_empty() && self.feed.commands_waiting() == 0 {
            return polled;
        }
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("session.tapes.far_files"), listed)) {
            match done {
                Ok(Done::Listed(listed)) => {
                    self.listed = listed;
                    self.is_unread = false;
                }
                Ok(Done::Moved { named, first, result: Ok(()) }) => {
                    polled
                        .notices
                        .push(Notice::new(Tone::Good, format!("Moved {named} near the rest. Undo puts it back.")));
                    polled.moved.extend(first);
                }
                Ok(Done::Moved { named, result: Err(why), .. }) => {
                    polled.notices.push(Notice::new(Tone::Crit, format!("{named} was not moved: {why}")));
                }
                Err(failure) => polled.notices.push(Notice::new(Tone::Crit, format!("A file was not moved: {failure}"))),
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY)
            && !core::mem::replace(&mut self.is_unread, true)
        {
            let text = format!("Whether a file stands far from the rest could not be read: {why}");
            polled.notices.push(Notice::new(Tone::Warn, text));
        }
        polled
    }

    /// The files offered now: those of them read in this window.
    fn offered(&self) -> impl Iterator<Item = &FarFilesOwned> {
        self.listed.iter().filter(|far| far.runs.iter().any(|run| self.read.contains(run)))
    }

    /// The bottom bar's items of every offer: what stands how far away, and the two answers.
    pub(super) fn items(&self) -> Vec<Item> {
        self.offered().flat_map(items).collect()
    }

    /// Takes the bar's click on `clicked`: whether it answered an offer, with a notice where the move was not sent.
    pub(super) fn answer(&mut self, clicked: &str) -> Option<Option<Notice>> {
        let (key, answer) = clicked.strip_prefix(PREFIX)?.rsplit_once('.')?;
        let far = self.offered().find(|far| key_of(far) == key)?.clone();
        match answer {
            "near" => {}
            "leave" => {
                self.settle(&far);
                return Some(None);
            }
            _ => return None,
        }
        let (named, api) = (named(&far), &self.api);
        let (runs, near, told) = (far.runs.clone(), far.near, named.clone());
        let make = || {
            sw_panels::run(api, Spec::command("session.tapes.move_runs"), move |api| {
                moved(api, (runs.clone(), near), told.clone())
            })
        };
        if self.feed.send(make).is_err() {
            return Some(Some(Notice::new(Tone::Crit, format!("{named} was not moved: too many commands wait"))));
        }
        self.settle(&far);
        Some(None)
    }

    /// `far` was answered: it is not offered again.
    fn settle(&mut self, far: &FarFilesOwned) {
        for run in far.runs.iter() {
            self.read.remove(run);
        }
    }
}

/// Whether `what` may put a file far from the rest, or the rest near a file.
fn shows(what: &ChangeKind) -> bool {
    matches!(what, ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Gap)
}

/// Reads the files far from the rest.
async fn listed(api: Caller) -> Result<Done, Failed> {
    let found = api.session().tapes().far_files(&api.cx()).await?;
    Ok(Done::Listed(found.into_inner()))
}

/// Moves `runs`, the files `named`, so that the earliest starts at `near`.
async fn moved(api: Caller, (runs, near): (MaxLen<Vec<RunId>, MOVE_RUNS_MAX>, SessionTime), named: String) -> Result<Done, Failed> {
    let first = runs.first().copied();
    let result = api.session().tapes().move_runs(&api.cx(), runs, near).await;
    Ok(Done::Moved { named, first, result: result.map_err(|error| error.to_string()) })
}

/// What the offer of `far` is known by in the ids of its items.
fn key_of(far: &FarFilesOwned) -> String {
    far.runs
        .first()
        .map(|run| format!("{:032x}-{}", u128::from_be_bytes(run.record), run.nonce))
        .unwrap_or_default()
}

/// The files of `far` in words: the name of the one, or how many.
fn named(far: &FarFilesOwned) -> String {
    match (far.runs.len(), &far.name) {
        (1, Some(name)) => sw_panels::shown_name(name),
        (1, None) => "A file".to_owned(),
        (count, _) => format!("{count} files"),
    }
}

/// How far `away` is, in whole days.
fn days(away: SessionSpan) -> String {
    match away.get() / DAY.get() {
        1 => "1 day".to_owned(),
        days => format!("{days} days"),
    }
}

/// The items of the offer of `far`.
fn items(far: &FarFilesOwned) -> [Item; 3] {
    let (named, key) = (named(far), key_of(far));
    let (stands, it) = if far.runs.len() == 1 { ("stands", "it") } else { ("stand", "them") };
    let id = |what: &str| format!("{PREFIX}{key}.{what}");
    [
        Item::text(format!("{named} {stands} {} from the rest", days(far.away)))
            .id(id("file"))
            .tone(Tone::Accent)
            .hover(format!("{named} {stands} at the time the file says, with nothing else within a day")),
        Item::button(id("near"), MOVE_NEAR).hover(format!(
            "Move {named} beside the rest of the session. The lane keeps the file's own date in its info window, and undo puts {it} back."
        )),
        Item::button(id("leave"), LEAVE_FAR).hover(format!("Leave {named} at the file's own date: this does not ask again")),
    ]
}

#[cfg(test)]
mod tests {
    use super::{DAY, FarFilesOwned, days, key_of, named};
    use sw_api::sw_api_types::{RunId, SessionSpan, SessionTime};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn far(nonces: &[u64]) -> FarFilesOwned {
        let runs = nonces.iter().map(|nonce| RunId { record: [1; 16], nonce: *nonce }).collect();
        let at = SessionTime::new(Nanos::new(0));
        FarFilesOwned {
            runs: MaxLen::new(runs).expect("few"),
            name: Some(MaxLen::new("drive\n.mcap".to_owned()).expect("short")),
            start: at,
            own_date: None,
            away: DAY,
            near: at,
        }
    }

    #[test]
    fn an_offer_names_its_files_and_how_far_they_are() {
        assert_eq!(named(&far(&[1])), r"drive\u{a}.mcap", "a name stays on one line");
        assert_eq!(named(&far(&[1, 2])), "2 files");
        assert_ne!(key_of(&far(&[1])), key_of(&far(&[2])), "each offer has its own ids");
        assert_eq!(days(DAY), "1 day");
        assert_eq!(days(SessionSpan::new(40 * DAY.get() + 5)), "40 days");
    }
}
