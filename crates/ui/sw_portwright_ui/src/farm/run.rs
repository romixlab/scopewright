//! One press of a button, carried out on several dongles.

use super::ask::Question;
use super::member::{Member, Request};
use std::collections::BTreeMap;
use sw_api::sw_firmware_api::UpdateId;
use sw_device_panels::firmware::Firmwares;
use sw_dfu::{Progress, Stage, Step};
use sw_portwright_farm::{Act, Batch, Listing, Outcome, Target};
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
    /// Whether its updates also take dongles that record or drive something: the person saw what.
    pub is_anyway: bool,
    /// The session's number of its update, once that began.
    update: Option<UpdateId>,
    /// How far each update is, by the key of its dongle.
    progress: BTreeMap<String, Progress>,
    /// The dongle that had left when the updates began: they stop before it.
    missing: Option<String>,
}

impl Running {
    /// The press `question` was about, answered with yes.
    pub fn new(question: Question) -> Self {
        Self {
            is_anyway: question.uses.is_seen(),
            batch: Batch::new(question.act, question.targets),
            was_asked: question.is_shown,
            accepted: BTreeMap::new(),
            update: None,
            progress: BTreeMap::new(),
            missing: None,
        }
    }

    /// The roles of the dongles to update, in their order, up to the first that `is_there` says has left.
    pub fn to_update(&mut self, is_there: impl Fn(&Target) -> bool) -> Vec<String> {
        let targets = || self.batch.targets().iter().map(|(target, _)| target);
        let there: Vec<String> = targets().take_while(|target| is_there(target)).map(|target| target.role.clone()).collect();
        self.missing = targets().nth(there.len()).map(|target| target.key.clone());
        there
    }

    /// The session began the updates under a number, or refused them all: then the first dongle says why.
    pub fn updates_began(&mut self, began: Result<UpdateId, String>) {
        match began {
            Ok(update) => self.update = Some(update),
            Err(why) => {
                let first = self.batch.targets().first().map(|(target, _)| target.key.clone());
                if let Some(first) = first {
                    self.batch.settle(&first, Outcome::Refused(why));
                }
                self.updates_over();
            }
        }
    }

    /// Whether the session was asked for the updates and has not answered.
    pub fn is_beginning(&self) -> bool {
        self.batch.act() == Act::Update && self.update.is_none() && !self.batch.is_over()
    }

    /// Whether every dongle did what was asked.
    pub fn is_done(&self) -> bool {
        self.batch.targets().iter().all(|(_, outcome)| *outcome == Outcome::Done)
    }

    /// The step the update of `target` is at, in words; `None` where nothing is updated.
    pub fn step(&self, target: &Target) -> Option<String> {
        let progress = self.progress.get(&target.key)?;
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

    /// Takes how far the updates are, as `firmwares` tells it.
    pub fn look_at_updates(&mut self, firmwares: &Firmwares) {
        let (Some(update), Some(last)) = (self.update, firmwares.last()) else {
            return;
        };
        if last.0 < update.0 {
            // the session's word of it is on its way
            return;
        }
        if last == update {
            let targets: Vec<Target> = self.batch.targets().iter().map(|(target, _)| target.clone()).collect();
            for target in targets {
                let progress = firmwares.update_of(&target.role).and_then(|update| Progress::of(&update.stage));
                if let Some(progress) = progress {
                    self.take_progress(&target.key, progress);
                }
            }
        }
        if last != update || !firmwares.is_updating() {
            self.updates_over();
        }
    }

    /// The update of the dongle of `key` is at `progress`.
    fn take_progress(&mut self, key: &str, progress: Progress) {
        let outcome = match &progress.stage {
            Stage::Waiting | Stage::NotStarted => None,
            Stage::At(_) => Some(Outcome::Asked),
            Stage::Done(_) => Some(Outcome::Done),
            Stage::Failed(stopped) => Some(Outcome::Refused(format!("{stopped} {}", stopped.next))),
        };
        if let Some(outcome) = outcome {
            self.batch.settle(key, outcome);
        }
        self.progress.insert(key.to_owned(), progress);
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
    listing.get(key).is_none_or(sw_portwright_farm::Dongle::is_gone)
}
