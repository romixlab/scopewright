//! `session.keep_rules`: how much of a recorded track is held, and what of it is kept longer (REC-27).

mod convert;
mod held;
mod kept;

use self::convert::{stored, told};
use super::{Reply, edit_in};
use crate::edits::Args;
use crate::process::Process;
use crate::state::Session;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{EntryRef, LookupError, RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::StoreError;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_items::keep_rule::TrackKeepRuleOwned;
use sw_keeps::{lets_go_by, takes_rule};
use sw_session::{ItemError, Tapes};
use sw_session_api::{
    ChangeKind, KEEP_MARGIN_MAX, KEEP_RULES_MAX, KEEP_WHY_MAX, KEPT_LISTED_MAX, KeepAroundOwned, KeepDisk, KeepFull, KeepHung,
    KeepItemsOwned, KeepRuleInfoOwned, KeepRuleOwned, KeepWorks, KeptByHand, KeptStretchInfoOwned, SessionError,
};
use sw_session_host::calls::{invalid, too_many, wrong_state};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_tape::TrackDefOwned;

/// The `keep_rules` level of `session`, as [Commands](crate::Commands) serves it.
pub struct KeepRulesLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> KeepRulesLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

/// The rules of `session` with what each did, by track.
pub(crate) fn infos(session: &Session) -> Vec<KeepRuleInfoOwned> {
    let tapes = session.tapes();
    let rules = tapes.keep_rules();
    rules.into_values().take(KEEP_RULES_MAX).map(|rule| info(&tapes, &rule)).collect()
}

/// `rule` with what it did.
fn info(tapes: &Tapes, rule: &TrackKeepRuleOwned) -> KeepRuleInfoOwned {
    let captures = tapes.captures();
    let works = works(tapes, rule);
    let held = held::newest(captures, rule.track);
    KeepRuleInfoOwned { track: rule.track, rule: told(rule), works, held }
}

/// Whether `rule` lets go of data now.
fn works(tapes: &Tapes, rule: &TrackKeepRuleOwned) -> KeepWorks {
    let (captures, track) = (tapes.captures(), rule.track);
    let store = captures.store();
    if !lets_go_by(store, rule) {
        return KeepWorks::OnDisk;
    }
    if !tapes.keep_runs(track).is_empty() {
        return KeepWorks::Now;
    }
    let is_recorded = sw_jobs::runs_over(store, track).into_iter().any(|run| store.is_written(run) && tapes.grows(run));
    if is_recorded {
        KeepWorks::AfterThisRecording
    } else {
        KeepWorks::NextRecording
    }
}

/// Why a track of `captures` takes no rule, in words; an error for one the session does not have.
pub(crate) fn lacks(captures: &Captures, track: TrackId) -> Result<Option<&'static str>, LookupError> {
    let lane = sw_chart_tracks::lane_of(captures.store(), track).ok_or(LookupError::UnknownTrack)?;
    let described = captures.store().described(lane.run).ok().ok_or(LookupError::UnknownTrack)?;
    let def = described.track_by_id(track).ok_or(LookupError::UnknownTrack)?;
    if is_computed(captures, lane) {
        return Ok(Some("a track computed from others stays whole"));
    }
    Ok((!takes_rule(def)).then_some("values that hold until the next take no rule"))
}

/// Whether `lane` was made from other tracks, by a decoder or an analysis.
fn is_computed(captures: &Captures, lane: TrackRef) -> bool {
    let store = captures.store();
    let described = store.described(lane.run).ok();
    let decoded = described.is_some_and(|described| described.track_by_id(lane.track).and_then(sw_decode::decoded_by).is_some());
    decoded || store.run_record(lane.run).is_ok_and(|record| !record.inputs.is_empty())
}

/// The tracks of `captures` that decoders made, each with its decoder and name.
pub(crate) fn decoded_tracks(captures: &Captures) -> Vec<(TrackId, String)> {
    tracks_named(captures, |_, def| sw_decode::decoded_by(def).map(|(role, output)| format!("{role} {output}")))
}

/// The decoders attached that read `track` of `captures` or what is made of it, by name: those whose errors a rule keeps it around.
pub(crate) fn readers_of(captures: &Captures, track: TrackId) -> Vec<String> {
    let store = captures.store();
    let described = sw_chart_tracks::lane_of(store, track).and_then(|lane| store.described(lane.run).ok());
    let def = described.as_ref().and_then(|described| described.track_by_id(track));
    def.map(|def| captures.keeps().names_of_readers(def)).unwrap_or_default()
}

/// Every track of the recordings of `tapes`, with its name.
pub(crate) fn recorded_tracks(tapes: &Tapes) -> Vec<(TrackId, String)> {
    tracks_named(tapes.captures(), |run, def| tapes.run(run).map(|_| def.label.clone()))
}

/// The tracks on the timeline and in the recording that runs to which `name` gives one.
fn tracks_named(captures: &Captures, name: impl Fn(RunId, &TrackDefOwned) -> Option<String>) -> Vec<(TrackId, String)> {
    let store = captures.store();
    let state = store.project().state();
    let written = store.snapshot().map(|shown| shown.runs.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
    let mut found = BTreeMap::new();
    for run in sw_capture::runs_on_timeline(store, &state).chain(written) {
        let Ok(described) = store.described(run) else { continue };
        for def in described.tracks.values() {
            if let Some(name) = name(run, def) {
                found.insert(track_def_id(def), name);
            }
        }
    }
    found.into_iter().collect()
}

/// Refuses a `rule` that holds nothing, lets go of nothing, or names what is not there.
fn check(captures: &Captures, rule: &KeepRuleOwned) -> Reply<()> {
    let no = |why: &str| Err(invalid(1, why));
    check_newest(rule)?;
    if rule.wait_max.get() == 0 {
        return no("with `wait_max` 0 no decoder could read the data");
    }
    if matches!(rule.hung, KeepHung::Unknown(_)) || matches!(rule.full, KeepFull::Unknown(_)) || matches!(rule.disk, KeepDisk::Unknown(_)) {
        return no("a choice of the rule is not known to this version");
    }
    if rule.disk == KeepDisk::Nothing && captures.lies_in_file() {
        return no("the project lies in a file, where all that stays is on the disk: `disk` cannot be `Nothing`");
    }
    rule.around.iter().try_for_each(|around| check_around(captures, around))
}

/// Refuses a `rule` whose newest part has no bound, or holds nothing.
fn check_newest(rule: &KeepRuleOwned) -> Reply<()> {
    if rule.age.is_none() && rule.bytes.is_none() {
        return Err(invalid(1, "a rule holds the newest part for a time or a size: give one"));
    }
    if rule.age.is_some_and(|age| age.get() <= 0) || rule.bytes.is_some_and(|bytes| bytes.get() == 0) {
        return Err(invalid(1, "the newest part is more than 0"));
    }
    Ok(())
}

/// Refuses an `around` with a time below zero, or on a track that no decoder made.
fn check_around(captures: &Captures, around: &KeepAroundOwned) -> Reply<()> {
    let no = |why: &str| Err(invalid(1, why));
    if around.before.get() < 0 || around.after.get() < 0 {
        return no("a time before or after an item is at least 0");
    }
    if around.before > KEEP_MARGIN_MAX || around.after > KEEP_MARGIN_MAX {
        return no("a time before or after an item is at most an hour");
    }
    if matches!(around.items, KeepItemsOwned::Unknown(_)) {
        return no("the items are not known to this version");
    }
    let Some(on) = around.on else { return Ok(()) };
    if matches!(around.items, KeepItemsOwned::Markers) {
        return no("markers are on no track: leave `on` out");
    }
    let lane = sw_chart_tracks::lane_of(captures.store(), on);
    if !lane.is_some_and(|lane| is_computed(captures, lane)) {
        return no("`on` names the track of a decoder");
    }
    Ok(())
}

/// The answer once the store took a rule of the project, or did not.
fn followed(done: Result<(), StoreError>) -> Reply<()> {
    done.map_err(|error| Error::internal(format!("the rule is saved, and the recording that runs does not follow it: {error}")).into())
}

impl sw_session_api::keep_rules::KeepRules for KeepRulesLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<KeepRuleInfoOwned>, KEEP_RULES_MAX>> {
        let session = self.process.session(cx)?;
        Ok(MaxLen::new(infos(&session)).expect("at most KEEP_RULES_MAX"))
    }

    async fn set(&self, cx: &CallContext, track: TrackId, rule: KeepRuleOwned) -> Reply<()> {
        let session = self.process.session(cx)?;
        let captures = session.tapes().captures().clone();
        match lacks(&captures, track) {
            Err(lookup) => return Err(CallError::Api(SessionError::Lookup { lookup })),
            Ok(Some(why)) => return Err(invalid(0, why)),
            Ok(None) => {}
        }
        check(&captures, &rule)?;
        let rule = stored(track, rule);
        let had = session.tapes().keep_rules();
        // the same rule again is no edit
        if had.get(&track) == Some(&rule) {
            return Ok(());
        }
        if had.len() >= KEEP_RULES_MAX && !had.contains_key(&track) {
            return Err(too_many(KEEP_RULES_MAX));
        }
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.set_keep_rule(by, &rule))?;
        let done = session.tapes().follow_keep_rules();
        followed(done)
    }

    async fn clear(&self, cx: &CallContext, track: TrackId) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.clear_keep_rule(by, track))?;
        let done = session.tapes().follow_keep_rules();
        followed(done)
    }

    async fn keep(
        &self,
        cx: &CallContext,
        track: TrackId,
        range: TimeRange,
        why: Option<MaxLen<String, KEEP_WHY_MAX>>,
    ) -> Reply<KeptByHand> {
        let session = self.process.session(cx)?;
        if !session.tapes().keep_rules().contains_key(&track) {
            return Err(wrong_state("the track has no keep rule: all of it stays"));
        }
        let who = session.who(cx)?;
        let why = why.as_ref().map(|why| why.as_str());
        let kept = session.edit_as(&who, |tapes, by| tapes.keep_by_hand(by, (track, range), why));
        let kept = kept.map_err(|error: ItemError| Error::internal(error.to_string()))?;
        let Some(kept) = kept else {
            return Err(wrong_state("its keep rule is not at work now: all of it stays"));
        };
        if let Some(entry) = kept.entry {
            session.note(ChangeKind::Entry(entry));
        }
        let gone = kept.gone.iter().map(|hole| hole.bytes.get()).fold(0, u64::saturating_add);
        Ok(KeptByHand { is_kept: kept.entry.is_some(), gone: Count::new(gone) })
    }

    async fn keep_recent(&self, cx: &CallContext) -> Reply<MaxLen<Vec<EntryRef>, KEEP_RULES_MAX>> {
        let session = self.process.session(cx)?;
        let who = session.who(cx)?;
        let made = session.edit_as(&who, |tapes, by| tapes.keep_recent(by));
        let made = made.map_err(|error: ItemError| Error::internal(error.to_string()))?;
        let Some(made) = made else {
            return Err(wrong_state("no track is recorded under a keep rule: nothing would go"));
        };
        if made.is_empty() {
            return Err(wrong_state("nothing is recorded yet"));
        }
        for entry in &made {
            session.note(ChangeKind::Entry(*entry));
        }
        MaxLen::new(made).map_err(|_more| too_many(KEEP_RULES_MAX))
    }

    async fn kept(
        &self,
        cx: &CallContext,
        track: TrackId,
        from: Option<SessionTime>,
    ) -> Reply<MaxLen<Vec<KeptStretchInfoOwned>, KEPT_LISTED_MAX>> {
        let session = self.process.session(cx)?;
        let captures = session.tapes().captures().clone();
        if sw_chart_tracks::lane_of(captures.store(), track).is_none() {
            let lookup = LookupError::UnknownTrack;
            return Err(CallError::Api(SessionError::Lookup { lookup }));
        }
        Ok(MaxLen::new(kept::listed(&captures, track, from)).expect("at most KEPT_LISTED_MAX"))
    }

    async fn let_go(&self, cx: &CallContext, entry: EntryRef) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.let_go(by, entry))?;
        Ok(())
    }
}
