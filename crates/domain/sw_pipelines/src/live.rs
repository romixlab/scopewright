//! A source of a program: a job without an input, which records what the app opens for it (NET-8).

use crate::ports::plain;
use crate::results::{Named, ResultRuns};
use crate::run::{Starts, said};
use crate::settings;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use eventfull_feed_api::HowOwned;
use eventfull_feed_store::StoreRuns;
use eventfull_module_api::{GroupValueOwned, PermissionKindOwned, SettingsGroupOwned};
use eventfull_pipeline_api::{PipelineInfoOwned, RequestOwned};
use eventfull_pipeline_host::{Ended, HostError, Job, JobHandle, OpenState, Opener, Openers, Place, Policy, ToOpen, View};
use std::sync::Arc;
use sw_api_types::RunId;
use sw_capture::eventfull_store::{Pressure, RunOptions, Store};
use sw_capture::{Captures, ClockKey, Tick, TickSpan};
use sw_modules::{InUse, PipelineModule, StartedBy};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// How often a job is asked to stop and tells how far it is.
const LOOK: Duration = Duration::from_millis(100);

/// The sources of the programs among `modules`.
pub fn live_sources(modules: InUse) -> Vec<LiveSource> {
    let modules = modules.pipelines.into_iter().map(Arc::new);
    let of = |module: Arc<PipelineModule>| {
        let sources: Vec<_> = module.offers.iter().filter(|info| info.source.is_some()).cloned().collect();
        sources.into_iter().map(move |info| LiveSource { module: Arc::clone(&module), info })
    };
    modules.flat_map(of).collect()
}

/// A source of a program in use. Its texts are the program's own words: show them as such.
#[derive(Clone)]
pub struct LiveSource {
    module: Arc<PipelineModule>,
    info: PipelineInfoOwned,
}

/// What a recording of a source needs.
pub struct LiveWork {
    /// The project's captures, in whose store its run goes.
    pub captures: Captures,
    /// Tells its run from the others of the store.
    pub nonce: u64,
    /// The key of the clock it counts on.
    pub clock: ClockKey,
    /// Its settings, an object by group and field.
    pub settings: String,
    /// What opens the things it asks for.
    pub opener: Arc<dyn Opener>,
    /// What the person agreed to have opened, as [LiveSource::to_open] gave it.
    pub agreed: Vec<ToOpen>,
    /// Whether the person started it by hand.
    pub by_person: bool,
}

/// How a recording of a source stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveNews {
    /// What it asked for is open: before, the program starts, or the system asks the person.
    pub is_open: bool,
    /// Its run, once it began.
    pub run: Option<RunId>,
    /// The items it recorded.
    pub items: Count<Item, u64>,
    /// The items that were lost.
    pub lost: Count<Item, u64>,
    /// Items were lost, and nobody knows how many.
    pub is_loss_unknown: bool,
}

/// What a recording of a source came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEnd {
    /// The run it wrote and the time from its first item to its last, on its clock; `None` where nothing came.
    pub wrote: Option<(RunId, TickSpan)>,
    /// Why it ended, where nobody stopped it.
    pub failed: Option<String>,
}

impl LiveSource {
    /// The id of its program.
    pub fn program(&self) -> &str {
        &self.module.id
    }

    /// Its id among those of the program.
    pub fn id(&self) -> &str {
        &self.info.id
    }

    /// The program's name.
    pub fn program_label(&self) -> &str {
        &self.module.label
    }

    /// Its version.
    pub fn version(&self) -> &str {
        &self.module.version
    }

    /// Whether the program can open connections, so what it reads may leave this PC.
    pub fn has_network(&self) -> bool {
        self.module.has_network
    }

    /// The settings group and the field that say what `opener` opens for it; `None` where it asks for something else, or
    /// for more.
    pub fn opens(&self, opener: &str) -> Option<(&SettingsGroupOwned, &str)> {
        let [opens] = self.info.source.as_ref()?.opens.as_slice() else {
            return None;
        };
        let group = self.module.groups.iter().find(|group| group.id == opens.group)?;
        (opens.opener == opener).then_some((group, opens.field.as_str()))
    }

    /// The settings groups it has.
    pub fn settings(&self) -> Vec<SettingsGroupOwned> {
        let is_its = |group: &&SettingsGroupOwned| self.info.settings.contains(&group.id);
        self.module.groups.iter().filter(is_its).cloned().collect()
    }

    /// Why the program asks for `opener`, in its own words.
    pub fn reason(&self, opener: &str) -> Option<&str> {
        let asked = self.module.shape().needs.permissions.iter();
        let mut of = asked.filter(|asked| matches!(&asked.kind, PermissionKindOwned::Opener(id) if id == opener));
        of.next().map(|asked| asked.reason.as_str())
    }

    /// What `opener` opens for it with the settings `json`. Nothing is opened.
    ///
    /// # Errors
    ///
    /// The settings cannot be used, or name nothing to open.
    pub fn to_open(&self, opener: &Arc<dyn Opener>, json: &str) -> Result<Vec<ToOpen>, String> {
        self.openers(opener).to_open(&self.info, &self.values(json)?).map_err(|error| said(&error))
    }

    fn openers(&self, opener: &Arc<dyn Opener>) -> Openers {
        Openers::new(vec![Arc::clone(opener)], self.module.groups.clone())
    }

    fn values(&self, json: &str) -> Result<Vec<GroupValueOwned>, String> {
        settings::values(&self.module.groups, &self.info.settings, json)
    }

    /// Records it on this thread until `stopped` or until it ends by itself, and tells `tell` now and then. Its program and
    /// what was opened are gone when this ends.
    pub fn record(&self, work: LiveWork, stopped: &dyn Fn() -> bool, tell: &dyn Fn(&LiveNews)) -> LiveEnd {
        let named = Arc::new(Named::of_source(ww_tape::ClockKey::new(work.clock.0), (&self.module.id, &self.info.id)));
        let ended = self.run(work, Arc::clone(&named), (stopped, tell));
        let (run, failed) = match ended {
            Ok((run, failed)) => (run, failed),
            Err(why) => (None, Some(why)),
        };
        let span = named.written().span.and_then(|(first, last)| TickSpan::new(first, Tick(last.0.saturating_add(1))));
        LiveEnd { wrote: run.zip(span), failed }
    }

    /// Runs the job: its run, and why it ended where nobody stopped it.
    fn run(
        &self,
        work: LiveWork,
        named: Arc<Named>,
        (stopped, tell): (&dyn Fn() -> bool, &dyn Fn(&LiveNews)),
    ) -> Result<(Option<RunId>, Option<String>), String> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build();
        let runtime = runtime.map_err(|error| format!("no runtime starts for the program: {error}"))?;
        let request = RequestOwned {
            pipeline: self.info.id.clone(),
            settings: self.values(&work.settings)?,
            tracks: Vec::new(),
            on: vec![true; self.info.outputs.len()],
            wait_max: None,
        };
        let openers = self.openers(&work.opener).agreed(work.agreed);
        let runs = ResultRuns {
            runs: runs(&work.captures, work.nonce),
            named: Arc::clone(&named),
        };
        let over = Arc::new(AtomicBool::new(false));
        let by = if work.by_person { StartedBy::Person } else { StartedBy::Other };
        let (starts, is_ended) = Starts::of((Arc::clone(&self.module), by), Arc::clone(&over));
        let (job, handle) = Job::new(Place::Program(starts), request, runs, Policy::default());
        let stopped = || stopped() || is_ended();
        let watched = watch((&handle, &named), (&stopped, &over), tell);
        let ended = runtime.block_on(futures_lite::future::or(job.with_openers(openers).run(), watched));
        tell(&news(&handle, &named));
        let run = last_run(&handle.view());
        Ok((run, why(ended, over.load(Ordering::Acquire))))
    }
}

/// The run that a source writes into the store of `captures`, told from the others by `nonce`.
fn runs(captures: &Captures, nonce: u64) -> StoreRuns {
    let store = Arc::clone(captures.store());
    let (into, options) = (Arc::clone(&store), captures.run_options(nonce));
    let begin = move || {
        let options = RunOptions {
            nonce,
            bundles: options.bundles.clone(),
            ..RunOptions::deterministic()
        };
        Store::begin_run(&into, &sw_capture::record(None), options).map_err(Into::into)
    };
    // the session's own limit ends every recording once its memory is full
    StoreRuns::new(store, Vec::new(), Pressure::Everything, begin).with_bytes_max(Bytes::new(u64::MAX))
}

fn last_run(view: &View) -> Option<RunId> {
    view.runs.last().map(|run| RunId { record: run.record, nonce: run.nonce })
}

/// How the job of `handle` stands, which wrote what `named` counted.
fn news(handle: &JobHandle, named: &Named) -> LiveNews {
    // counted before the look at the rest: what has items is told as open
    let items = named.written().items;
    let view = &handle.view();
    LiveNews {
        is_open: !view.opened.is_empty() && view.opened.iter().all(|opened| opened.state != OpenState::Opens),
        run: last_run(view),
        items,
        lost: Count::new(view.status.lost.items),
        is_loss_unknown: view.status.lost.uncounted > 0,
    }
}

/// Tells how the job of `handle` stands and stops it once `stopped`, for as long as it runs.
async fn watch(
    (handle, named): (&JobHandle, &Named),
    (stopped, over): (&dyn Fn() -> bool, &AtomicBool),
    tell: &dyn Fn(&LiveNews),
) -> Result<Ended, HostError> {
    let mut last = None;
    loop {
        if stopped() && !over.swap(true, Ordering::AcqRel) {
            handle.stop();
        }
        let now = news(handle, named);
        if last.as_ref() != Some(&now) {
            tell(&now);
            last = Some(now);
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Why a job that `ended` did, `None` where it `is_stopped`.
fn why(ended: Result<Ended, HostError>, is_stopped: bool) -> Option<String> {
    let why = match ended {
        Ok(Ended { how: HowOwned::Failed(why), .. }) => why,
        Err(error) => said(&error),
        Ok(Ended { .. }) => "it ended by itself".to_owned(),
    };
    (!is_stopped).then(|| plain(why.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::{Ended, HowOwned, why};

    #[test]
    fn only_what_nobody_stopped_has_a_reason() {
        let ended = |how| Ok(Ended { runs: Vec::new(), how });
        assert_eq!(
            why(ended(HowOwned::Failed("the card is \"gone\"\n".into())), false).as_deref(),
            Some("the card is 'gone'")
        );
        assert_eq!(why(ended(HowOwned::Finished), false).as_deref(), Some("it ended by itself"));
        assert_eq!(why(ended(HowOwned::Finished), true), None);
        assert_eq!(why(ended(HowOwned::Failed("cut short".into())), true), None);
    }

    #[test]
    fn a_reason_ends_with_its_last_word() {
        let failed = Ended {
            runs: Vec::new(),
            how: HowOwned::Failed("cut short \r\n\n".into()),
        };
        assert_eq!(why(Ok(failed), false).as_deref(), Some("cut short"));
    }
}
