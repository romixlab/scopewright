//! What the session says of the scripts on its timeline, read again as it changes.

use crate::stage::Stage;
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Changes, Failed, Started};
use sw_script_api::{
    ChecksOwned, EntriesReportOwned, EntriesSwitch, EntryListOwned, EntryRuns, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptId,
};
use sw_session_clock::Placement;
use ve_basics::calls::Trigger as _;
use ww_si::Millis;

/// How often a script that runs or waits is looked at: how it goes is no change of the project.
const LOOK_AGAIN: Millis<u64> = Millis::new(100);

/// What the scripts that play starts do, as far as it was read.
pub(crate) enum Report<'a> {
    /// It is being read.
    Reading,
    Known(&'a Arc<EntriesReportOwned>),
    /// Why it could not be read.
    Failed(&'a str),
}

/// The state of the project a report was read in, and how often it was asked for anew since.
type ReportOf = ((u64, u64), u32);

/// The scripts of the session's timeline.
#[derive(Default)]
pub(crate) struct Known {
    /// The session's store, the project's version and the clocks' places the list was read at.
    at: Option<((u64, u64), Arc<Placement>)>,
    changes: Option<Changes>,
    list: Option<Arc<EntryListOwned>>,
    /// The checks and what each found; `None` without one.
    checks: Option<Arc<ChecksOwned>>,
    report: Option<(ReportOf, Result<Arc<EntriesReportOwned>, String>)>,
    reading: Started<EntriesReportOwned>,
    /// What the report under way is of.
    reads: Option<ReportOf>,
    /// How often the report was asked for anew.
    renewed: u32,
}

/// Whether play starts the script of `entry`, as far as the entry says.
fn is_met(entry: &ScriptEntryInfoOwned) -> bool {
    entry.is_on && entry.when.runs == EntryRuns::InPlay && entry.place.is_some()
}

impl Known {
    /// Reads what changed since the last frame; whether the list or what the checks found is another now.
    pub(crate) fn follow(&mut self, stage: &Stage<'_>) -> bool {
        let is_news = self.is_news(stage);
        let captures = stage.commands.captures();
        let now = ((stage.commands.stores(), captures.store().project().version()), captures.placement());
        let is_same = self.at.as_ref().is_some_and(|(at, placement)| *at == now.0 && Arc::ptr_eq(placement, &now.1));
        let is_active = self.is_active();
        let mut is_other = false;
        if !is_same || is_news || is_active {
            self.at = Some(now);
            let list = stage.commands.script_entries();
            is_other = self.list.as_deref() != Some(&list);
            if is_other {
                self.list = Some(Arc::new(list));
            }
            let is_check = |entry: &ScriptEntryInfoOwned| entry.when.runs == EntryRuns::AsCheck;
            let checks = self.entries().iter().any(is_check).then(|| stage.commands.script_checks());
            if self.checks.as_deref() != checks.as_ref() {
                self.checks = checks.map(Arc::new);
                is_other = true;
            }
        }
        if self.is_active() {
            stage.ctx.request_repaint_after(Duration::from_millis(LOOK_AGAIN.get()));
        }
        self.read_report(stage);
        is_other
    }

    /// Whether the session told of a change of its scripts.
    fn is_news(&mut self, stage: &Stage<'_>) -> bool {
        let Some(api) = stage.api else { return false };
        let changes = self
            .changes
            .get_or_insert_with(|| sw_panels::change_feed(api.clone(), |kind| matches!(kind, ChangeKind::Scripts)));
        let is_news = changes.start(stage.ctx);
        if is_news {
            changes.done(stage.ctx);
            if !matches!(self.report(), Report::Known(report) if report.is_agreed) {
                self.renew();
            }
        }
        is_news
    }

    /// Reads what the scripts do, one read at a time.
    fn read_report(&mut self, stage: &Stage<'_>) {
        for done in self.reading.poll() {
            if let Some(of) = self.reads.take() {
                self.report = Some((of, done.map(Arc::new).map_err(|why| why.to_string())));
            }
        }
        let Some(of) = self.wanted().filter(|_| self.reads.is_none()) else {
            return;
        };
        if self.report.as_ref().is_some_and(|(read, _)| *read == of) {
            return;
        }
        let started = stage.api.ok_or_else(|| "no session answers here".to_owned()).and_then(|api| {
            let read = |caller: sw_api::Caller| async move { caller.scripts().entries().check(&caller.cx()).await.map_err(Failed::from) };
            let start = self.reading.start(|| sw_panels::spawn(api, "scripts.entries.check", read));
            start.map_err(|full| full.to_string())
        });
        match started {
            Ok(()) => self.reads = Some(of),
            Err(why) => self.report = Some((of, Err(why))),
        }
    }

    /// The report wanted now: none for a timeline without a script.
    fn wanted(&self) -> Option<ReportOf> {
        let (at, _) = self.at.as_ref()?;
        (!self.entries().is_empty()).then_some((*at, self.renewed))
    }

    /// Reads the report again: what the person agreed to may be another.
    pub(crate) fn renew(&mut self) {
        self.renewed = self.renewed.wrapping_add(1);
    }

    pub(crate) fn report(&self) -> Report<'_> {
        match &self.report {
            Some((of, report)) if self.wanted() == Some(*of) => match report {
                Ok(report) => Report::Known(report),
                Err(why) => Report::Failed(why),
            },
            _ => Report::Reading,
        }
    }

    pub(crate) fn list(&self) -> Option<&Arc<EntryListOwned>> {
        self.list.as_ref()
    }

    pub(crate) const fn checks(&self) -> Option<&Arc<ChecksOwned>> {
        self.checks.as_ref()
    }

    pub(crate) fn entries(&self) -> &[ScriptEntryInfoOwned] {
        self.list.as_ref().map_or(&[], |list| &list.entries)
    }

    /// Whether the scripts are switched off.
    pub(crate) fn is_off(&self) -> bool {
        let switch = self.list.as_ref().map(|list| list.switch);
        matches!(switch, Some(EntriesSwitch::Off | EntriesSwitch::Circling { .. }))
    }

    /// Whether an entry that is on has `script` run as `runs` says.
    pub(crate) fn has(&self, script: ScriptId, runs: EntryRuns) -> bool {
        let is_so = |entry: &ScriptEntryInfoOwned| entry.is_on && entry.script == script && entry.when.runs == runs;
        self.entries().iter().any(is_so)
    }

    /// Whether a play of the person's would start a script once they agreed.
    pub(crate) fn would_start(&self) -> bool {
        let is_on = self.list.as_ref().is_some_and(|list| list.switch == EntriesSwitch::On);
        is_on && self.entries().iter().any(is_met)
    }

    /// Whether a script of the timeline runs or waits, or a check runs.
    fn is_active(&self) -> bool {
        use ScriptEntryStateOwned::{Armed, Ending, Running, Waiting, Watching};
        let active = |entry: &ScriptEntryInfoOwned| {
            matches!(entry.state, Running(_) | Ending(_) | Waiting | Armed { .. } | Watching { is_on: true, .. })
        };
        // a check that runs again for a new text ends without a note
        let checks = || self.checks.as_ref().is_some_and(|checks| checks.running.get() > 0);
        self.entries().iter().any(active) || checks()
    }
}
