//! One press of a button, carried out on several dongles.

use super::ask::Question;
use super::member::{Member, Request};
use std::collections::BTreeMap;
use sw_dfu::{Run, Stage, Step};
use sw_portwright::farm::{Act, Batch, Listing, Outcome, Target};
use ww_si::Millis;

/// How long after a dongle took the request to cut its plug it may still say that the plug is on.
const CUT_WITHIN: Millis<u64> = Millis::new(3_000);

/// A press under way, or over and not closed yet.
pub(super) struct Running {
    pub batch: Batch,
    /// Whether a question came before it; else one dongle was acted on at once.
    pub was_asked: bool,
    /// When each dongle took the request to cut its plug.
    accepted: BTreeMap<String, Millis<u64>>,
    /// How far each update is.
    updates: Vec<(Target, Run)>,
    /// The dongle that had left when its update was to start: the updates stop before it.
    missing: Option<String>,
}

impl Running {
    /// The press `question` was about, answered with yes.
    pub fn new(question: Question) -> Self {
        let updates = match question.act {
            Act::Update => question.targets.iter().map(|target| (target.clone(), Run::default())).collect(),
            Act::Cut | Act::Cycle => Vec::new(),
        };
        Self {
            batch: Batch::new(question.act, question.targets),
            was_asked: question.is_shown,
            accepted: BTreeMap::new(),
            updates,
            missing: None,
        }
    }

    /// The updates in their order, each with where it tells how far it is.
    pub fn updates(&self) -> &[(Target, Run)] {
        &self.updates
    }

    /// Notes that the update at `place` in the order cannot start: its dongle left.
    pub fn first_missing(&mut self, place: usize) {
        self.missing = self.updates.get(place).map(|(target, _)| target.key.clone());
    }

    /// Whether every dongle did what was asked.
    pub fn is_done(&self) -> bool {
        self.batch.targets().iter().all(|(_, outcome)| *outcome == Outcome::Done)
    }

    /// The step the update of `target` is at, in words; `None` where nothing is updated.
    pub fn step(&self, target: &Target) -> Option<String> {
        let (_, run) = self.updates.iter().find(|(of, _)| of == target)?;
        let progress = run.now();
        let Stage::At(step) = progress.stage else { return None };
        Some(match progress.written_text().filter(|_| step == Step::Write) {
            Some(written) => written,
            None => match step {
                Step::Check => "checks".to_owned(),
                Step::Restart => "restarts".to_owned(),
                Step::Write => "writes".to_owned(),
                Step::Back => "starts".to_owned(),
            },
        })
    }

    /// The dongle of `key` answered `request` with `result`.
    pub fn answered(&mut self, key: &str, request: Request, result: &Result<(), String>, now: Millis<u64>) {
        let is_of_this = matches!((self.batch.act(), request), (Act::Cut, Request::Switch(false)) | (Act::Cycle, Request::Cycle));
        if !is_of_this {
            return;
        }
        match result {
            Err(why) => self.batch.settle(key, Outcome::Refused(why.clone())),
            Ok(()) if self.batch.act() == Act::Cycle => self.batch.settle(key, Outcome::Done),
            // done once the dongle says that its plug is off
            Ok(()) => drop(self.accepted.insert(key.to_owned(), now)),
        }
    }

    /// Settles the dongles that did what was asked, left, or did not do it in time.
    pub fn look(&mut self, listing: &Listing, members: &BTreeMap<String, Member>, now: Millis<u64>) {
        if self.batch.act() == Act::Update {
            return self.look_at_updates();
        }
        let asked = self.batch.targets().iter().filter(|(_, outcome)| *outcome == Outcome::Asked);
        let settled = asked.filter_map(|(Target { key, .. }, _)| {
            let outcome = if has_left(listing, key) {
                Outcome::Left
            } else {
                self.cut(key, members.get(key)?, now)?
            };
            Some((key.clone(), outcome))
        });
        for (key, outcome) in settled.collect::<Vec<_>>() {
            self.batch.settle(&key, outcome);
        }
    }

    fn look_at_updates(&mut self) {
        for (target, run) in &self.updates {
            let outcome = match run.now().stage {
                Stage::Waiting => continue,
                Stage::At(_) => Outcome::Asked,
                Stage::Done(_) => Outcome::Done,
                Stage::Failed(failure) => Outcome::Refused(failure.to_string()),
            };
            self.batch.settle(&target.key, outcome);
        }
    }

    /// What the cut of the dongle of `key` came to; `None` while that is open.
    fn cut(&self, key: &str, member: &Member, now: Millis<u64>) -> Option<Outcome> {
        let accepted = *self.accepted.get(key)?;
        let why = match member.device() {
            Some(_) if !member.power().is_on() => return Some(Outcome::Done),
            Some(_) => "It took the request, but says that its plug is still on.",
            None => "It took the request, then it stopped answering.",
        };
        (now > accepted.saturating_add(CUT_WITHIN)).then(|| Outcome::Refused(why.to_owned()))
    }

    /// The updates ended: what never began does not begin any more, and one that did not tell its end was lost.
    pub fn updates_over(&mut self) {
        let has_failed = self.batch.has_refused();
        if let Some(missing) = self.missing.take().filter(|_| !has_failed) {
            self.batch.settle(&missing, Outcome::Left);
        }
        let open = self.batch.targets().iter().filter_map(|(target, outcome)| match outcome {
            Outcome::Waiting => Some((target.key.clone(), Outcome::NotStarted)),
            Outcome::Asked => Some((target.key.clone(), Outcome::Refused("The update ended without a word.".to_owned()))),
            _ => None,
        });
        for (key, outcome) in open.collect::<Vec<_>>() {
            self.batch.settle(&key, outcome);
        }
    }
}

/// Whether the dongle of `key` is no longer there.
pub(super) fn has_left(listing: &Listing, key: &str) -> bool {
    listing.get(key).is_none_or(sw_portwright::farm::Dongle::is_gone)
}
