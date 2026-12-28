//! The steps of a bench run: which entries of the span it starts, and when.

use super::{between, later};
use crate::engine::{Entry, Met};
use crate::entries::{EntriesArea, Reply, of_script};
use crate::host::TrackHost;
use crate::list::{Held, held};
use crate::stage::allowed;
use crate::track::By;
use std::collections::BTreeSet;
use std::collections::btree_map::{BTreeMap, Entry as Slot};
use sw_api::Caller;
use sw_api_types::{SessionTime, TimeRange};
use sw_script_api::{
    BenchStepOwned, ENTRIES_MAX, EntriesError, EntryPlace, EntryRuns, EntryWays, SCRIPT_NAME_MAX, ScriptEntryStateOwned, ScriptId,
    ScriptRunId, ScriptsError,
};
use sw_scripts::Look;
use sw_session_host::calls::cut;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Where the devices' own commands lie.
const DEVICES: &str = "devices.";
/// How the check of a script ends its warning about a name no device has: such a call has no path.
const NOT_CONNECTED: &str = "is connected";

/// A start of the run.
pub(super) struct Step {
    pub(super) entry: Entry,
    pub(super) name: String,
    /// From the start of the span.
    pub(super) planned: Nanos<i64>,
    /// When its stretch is left, from the start of the span; `None` for a moment.
    pub(super) until: Option<Nanos<i64>>,
    /// The roles of the devices its script names.
    pub(super) roles: BTreeSet<String>,
    pub(super) run: Option<ScriptRunId>,
    /// When it started.
    pub(super) started: Option<SessionTime>,
    /// Its script runs no more.
    pub(super) is_over: bool,
    /// Its stretch was left, so its script was stopped on purpose.
    pub(super) is_left: bool,
}

impl Step {
    pub(super) fn told(&self) -> BenchStepOwned {
        BenchStepOwned {
            entry: self.entry.entry,
            name: MaxLen::new(cut(&self.name, SCRIPT_NAME_MAX).to_owned()).expect("cut at the limit"),
            planned: self.planned,
            late: None,
            state: ScriptEntryStateOwned::Idle,
        }
    }

    /// Whether its script runs.
    pub(super) const fn is_alive(&self) -> bool {
        self.run.is_some() && !self.is_over
    }
}

/// The steps of `span`, in their order; refused where one could not run as it is now.
pub(super) async fn plan<H: TrackHost>(
    area: &EntriesArea<'_, H>,
    (cx, api): (&CallContext, &Caller),
    (session, by): (&H::Session, By),
    span: TimeRange,
) -> Reply<Vec<Step>> {
    let there = roles_there(api).await?;
    let mut looks: BTreeMap<ScriptId, Look> = BTreeMap::new();
    let mut steps = Vec::new();
    for held in held::<H>(session).into_iter().take(ENTRIES_MAX) {
        let Some((entry, planned, until)) = in_span(&held, span) else {
            continue;
        };
        let look: &Look = match looks.entry(entry.script) {
            Slot::Occupied(slot) => slot.into_mut(),
            Slot::Vacant(slot) => slot.insert(area.scripts().look(cx, entry.script).await.map_err(of_script)?),
        };
        if let Some(error) = look.error() {
            let why = ScriptsError::Faulty { at: error.at };
            return Err(CallError::Api(EntriesError::Script { why }));
        }
        let roles = roles_of(look);
        // before the agreement: without its device a script does something else than the person agreed to
        if names_no_device(look) || !roles.is_subset(&there) {
            return Err(CallError::Api(EntriesError::NoDevice));
        }
        if !reaches_a_device(look) {
            continue;
        }
        let met = Met { entry, planned: later(span.start, planned), speed: 1 };
        if allowed(area, session, (by, &met), (&held, look)).is_err() {
            return Err(CallError::Api(EntriesError::Unseen));
        }
        steps.push(Step {
            entry,
            name: look.name.to_string(),
            planned,
            until,
            roles,
            run: None,
            started: None,
            is_over: false,
            is_left: false,
        });
    }
    steps.sort_by_key(|step| step.planned.get());
    Ok(steps)
}

/// `held` as a start of a run over `span`: how far from its start it begins, and a stretch ends. `None` for one that play
/// forwards over the span would not start.
fn in_span(held: &Held, span: TimeRange) -> Option<(Entry, Nanos<i64>, Option<Nanos<i64>>)> {
    let place = held.place?;
    let is_played = held.when.runs == EntryRuns::InPlay && !matches!(held.when.ways, EntryWays::Unknown(_));
    let (start, end) = match place {
        EntryPlace::Moment(at) => (at, None),
        EntryPlace::Stretch(range) => (range.start, Some(range.end.min(span.end))),
        EntryPlace::OnTrack { .. } | EntryPlace::Unknown(_) => return None,
    };
    if !held.shown.entry.is_on || !is_played || !span.contains(start) {
        return None;
    }
    let entry = Entry {
        entry: held.shown.id,
        script: held.script(),
        place,
        when: held.when,
    };
    Some((entry, between(span.start, start), end.map(|end| between(span.start, end))))
}

/// The paths `look` names; `None` for a call it cannot name.
fn paths(look: &Look) -> impl Iterator<Item = Option<&str>> {
    look.report.calls.iter().map(|call| call.path.as_ref().map(|path| path.as_str()))
}

/// Whether the script of `look` drives or reads a device, or may.
fn reaches_a_device(look: &Look) -> bool {
    paths(look).any(|path| path.is_none_or(|path| path.starts_with(DEVICES)))
}

/// Whether the check of `look` found a name that no device has now.
fn names_no_device(look: &Look) -> bool {
    look.report.findings.iter().any(|finding| finding.error.message.as_str().ends_with(NOT_CONNECTED))
}

/// The roles of the devices whose commands `look` names.
fn roles_of(look: &Look) -> BTreeSet<String> {
    paths(look).flatten().filter_map(role).map(str::to_owned).collect()
}

/// The role in the path of a device's command.
fn role(path: &str) -> Option<&str> {
    path.strip_prefix(DEVICES)?.split(['.', '[']).next().filter(|role| !role.is_empty() && *role != "*")
}

/// The roles whose device is connected.
pub(super) async fn roles_there(api: &Caller) -> Result<BTreeSet<String>, Error> {
    let cx = api.cx();
    let mut there = BTreeSet::new();
    for index in api.devices_valid_indices(&cx).await?.iter() {
        let slot = api.devices(&cx, index).await?;
        if matches!(slot.presence(&cx).await?, MountPresenceOwned::Up { .. }) {
            there.insert(api.devices_key(&cx, index).await?.0.to_string());
        }
    }
    Ok(there)
}

/// What a run does at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Leave(usize),
    Start(usize),
}

/// What the run of `steps` does, by time: at one time a stretch is left before the next start.
pub(super) fn acts(steps: &[Step]) -> Vec<(Nanos<i64>, Act)> {
    let starts = steps.iter().enumerate().map(|(n, step)| (step.planned, Act::Start(n)));
    let leaves = steps.iter().enumerate().filter_map(|(n, step)| Some((step.until?, Act::Leave(n))));
    let mut acts: Vec<_> = leaves.chain(starts).collect();
    // stable: what was put first stays first
    acts.sort_by_key(|(at, _)| at.get());
    acts
}

#[cfg(test)]
mod tests {
    use super::{Act, Step, acts, role};
    use crate::engine::Entry;
    use std::collections::BTreeSet;
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{EntryRef, SessionTime};
    use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptId};
    use ww_si::Nanos;

    fn step(planned: i64, until: Option<i64>) -> Step {
        let when = EntryWhen {
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
        };
        Step {
            entry: Entry {
                entry: EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 }),
                script: ScriptId(1),
                place: EntryPlace::Moment(SessionTime::new(Nanos::new(planned))),
                when,
            },
            name: "power".to_owned(),
            planned: Nanos::new(planned),
            until: until.map(Nanos::new),
            roles: BTreeSet::new(),
            run: None,
            started: None,
            is_over: false,
            is_left: false,
        }
    }

    #[test]
    fn a_stretch_is_left_before_what_starts_at_its_end() {
        let steps = [step(0, Some(20)), step(10, None), step(20, None)];
        let acts: Vec<_> = acts(&steps).into_iter().map(|(at, act)| (at.get(), act)).collect();
        assert_eq!(acts, [(0, Act::Start(0)), (10, Act::Start(1)), (20, Act::Leave(0)), (20, Act::Start(2))]);
    }

    #[test]
    fn the_role_of_a_command_is_its_devices() {
        assert_eq!(role("devices.pw0.plug.vbus_cycle"), Some("pw0"));
        assert_eq!(role("devices.pw0"), Some("pw0"));
        assert_eq!(role("session.history.undo"), None);
        assert_eq!(role("devices[*].plug"), None);
    }
}
