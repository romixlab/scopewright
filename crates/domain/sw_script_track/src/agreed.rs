//! What the entries of a project would do, as one report, and what the person agrees to: each entry with the text of its
//! script and what that calls, and with its place and options where the script drives a device.

use crate::entries::{EntriesArea, of_script};
use crate::host::TrackHost;
use crate::list::{Held, held};
use core::fmt::Write as _;
use std::collections::BTreeMap;
use sw_api_types::Effects;
use sw_script::effects::is_harmless;
use sw_script::known::TextHash;
use sw_script_api::{
    CallListId, CommandCallOwned, ENTRIES_MAX, ENTRY_CALLS_MAX, ENTRY_SCRIPTS_MAX, EntriesError, EntriesReportOwned, EntryCallOwned,
    EntryRuns, EntryScriptOwned, ScriptId,
};
use sw_scripts::Look;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// Whether `entry` waits for an item. What starts it is part of what it does, so the person agrees to that also where the script
/// comes with the app, and where they are asked for no other: a project that is opened arms nothing.
pub(crate) fn waits_for_item(entry: &Held) -> bool {
    entry.when.runs == EntryRuns::OnItem
}

/// What the person agrees to of one entry whose script is as `look` says.
pub(crate) fn part(entry: &Held, look: &Look) -> String {
    let mut part = format!("{:?}\0{}", entry.shown.id, look.report.list.0);
    if look.drives_a_device() || waits_for_item(entry) {
        // where it is, when it runs and what it waits for decide what becomes of it
        write!(part, "\0{:?}\0{:?}\0{}", entry.place, entry.when, entry.shown.entry.settings.as_str()).expect("a string takes all");
    }
    part
}

/// What the entries of a project that are on do.
pub(crate) struct Looked {
    /// What the person sees.
    pub(crate) report: EntriesReportOwned,
    /// What they agree to.
    pub(crate) parts: Vec<String>,
}

/// What the person agrees to, as [part] says it of each entry.
#[derive(Default)]
struct Parts {
    all: Vec<String>,
    /// Those asked for whatever the settings say.
    always: Vec<String>,
    /// Those asked for where the settings have the person confirm.
    asked: Vec<String>,
}

impl Parts {
    /// Adds the `entries` of one script, which is as `look` says.
    fn add(&mut self, entries: &[Held], look: &Look) {
        for entry in entries {
            let part = part(entry, look);
            if waits_for_item(entry) {
                self.always.push(part.clone());
            } else if !look.is_shipped {
                self.asked.push(part.clone());
            }
            self.all.push(part);
        }
    }
}

impl<H: TrackHost> EntriesArea<'_, H> {
    /// Looks at the scripts of every entry that is on, in the project the call of `cx` is for. Those that come with the app are
    /// in the report, and the person is not asked for them.
    pub(crate) async fn look_at_all(&self, cx: &CallContext) -> Result<Looked, CallError<EntriesError>> {
        let session = self.host.session_of(cx)?;
        let mut entries = held::<H>(&session);
        entries.truncate(ENTRIES_MAX);
        // a check calls no command: its script runs as any analysis does
        entries.retain(|entry| entry.shown.entry.is_on && entry.when.runs != EntryRuns::AsCheck);
        let mut by_script: BTreeMap<ScriptId, Vec<Held>> = BTreeMap::new();
        for entry in entries {
            by_script.entry(entry.script()).or_default().push(entry);
        }
        let (mut looks, mut parts) = (Vec::new(), Parts::default());
        for (script, entries) in by_script {
            // a script that is gone, or no program, starts nothing
            let look = match self.scripts().look(cx, script).await {
                Ok(look) => look,
                Err(CallError::Api(_)) => continue,
                Err(error) => return Err(of_script(error)),
            };
            parts.add(&entries, &look);
            looks.push((script, entries.len(), look));
        }
        parts.all.sort();
        looks.sort_by(|(_, _, a), (_, _, b)| a.name.as_str().cmp(b.name.as_str()));
        let is_quiet = self.scripts().never_confirms() && looks.iter().all(|(_, _, look)| look.is_known);
        let has_agreed = |parts: &[String]| parts.iter().all(|part| self.scripts().has_agreed(&session, part));
        let is_agreed = has_agreed(&parts.always) && (is_quiet || has_agreed(&parts.asked));
        let list = CallListId(TextHash::of(&parts.all.join("\n")).first());
        Ok(Looked { report: report((list, is_agreed), &looks), parts: parts.all })
    }
}

fn report((list, is_agreed): (CallListId, bool), looks: &[(ScriptId, usize, Look)]) -> EntriesReportOwned {
    let script = |(script, entries, look): &(ScriptId, usize, Look)| EntryScriptOwned {
        script: *script,
        name: look.name.clone(),
        revision: look.report.revision,
        entries: Count::new(u32::try_from(*entries).unwrap_or(u32::MAX)),
        error: look.error().cloned(),
    };
    let mut calls: Vec<EntryCallOwned> = looks.iter().flat_map(|(script, _, look)| calls_of(*script, look)).collect();
    // what reaches a device comes first: a list cut short never leaves that out before the rest
    calls.sort_by_key(|call| !call.effects.contains(Effects::ACTUATE));
    let more = calls.len() > ENTRY_CALLS_MAX || looks.len() > ENTRY_SCRIPTS_MAX || looks.iter().any(|(_, _, look)| look.report.more);
    calls.truncate(ENTRY_CALLS_MAX);
    EntriesReportOwned {
        list,
        is_agreed,
        scripts: MaxLen::new(looks.iter().take(ENTRY_SCRIPTS_MAX).map(script).collect()).expect("at most ENTRY_SCRIPTS_MAX were taken"),
        calls: MaxLen::new(calls).expect("cut to ENTRY_CALLS_MAX"),
        more,
    }
}

/// The calls of `script` that do more than read, each path once.
fn calls_of(script: ScriptId, look: &Look) -> Vec<EntryCallOwned> {
    let mut calls: Vec<EntryCallOwned> = Vec::new();
    let needs_a_look = |call: &&CommandCallOwned| !is_harmless(call.path.as_ref().map(|path| path.as_str()), call.effects);
    for call in look.report.calls.iter().filter(needs_a_look) {
        match calls.iter_mut().find(|had| had.path == call.path) {
            Some(had) => had.count = Count::new(had.count.get().saturating_add(1)),
            None => calls.push(EntryCallOwned {
                script,
                at: call.at,
                count: Count::new(1),
                path: call.path.clone(),
                effects: call.effects,
            }),
        }
    }
    calls
}
