//! The scripts of one project, as the commands show them.
//!
//! The project holds the scripts, each at a path. A [Store] follows it: [Store::follow] takes what the project holds now,
//! whoever changed it and by which way, an undo included. An edit is planned here and written there: [Store::created],
//! [Store::edited] and [Store::renamed] say what to put. What the project must not hold lies here alone: the commands
//! the person saw, and the lines an agent changed since.
//!
//! Scripts of an older version, which the project keeps in items, are listed and read here too. Nothing is planned for them,
//! and they do not run, before they are brought in.

use crate::edit;
use crate::far::FarTexts;
use crate::known::{Known, TextHash};
use crate::since::Since;
use std::collections::{BTreeMap, BTreeSet};
use sw_actors::FarText;
use sw_api_types::{ActorId, LimitError};
use sw_items::project_script::{ScriptPurpose, StoredScriptOwned};
use sw_script_api::{
    SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX, SCRIPTS_MAX, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptTextOwned, ScriptUse, ScriptsError,
    TextChangeOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// Most removed scripts whose last revision is remembered, for one that an undo brings back.
const GONE_MAX: usize = 1024;
/// The greatest revision taken from a project, so that a made-up one leaves room for edits.
const READ_REVISION_MAX: u32 = 1 << 30;

/// Which state of which project a store follows: a later one is greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    /// How many times the session's project moved to another file.
    pub project: u64,
    /// The version of the project there.
    pub version: u64,
}

/// The name of a script.
pub type Name = MaxLen<String, SCRIPT_NAME_MAX>;

/// A script as the project holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its name; for one of an older version the name it gets when it is brought in.
    pub name: Name,
    /// The rest of it.
    pub value: StoredScriptOwned,
    /// Whether it is in the way of an older version.
    pub is_old: bool,
    /// Who changed it last.
    pub changed_by: Option<ActorId>,
    /// The same when it is no person: an agent, or a script.
    pub agent: Option<ActorId>,
    /// The same where it is an agent on another PC, or a script with its text.
    pub far: FarText,
}

/// What to put into the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put {
    /// The name of the script to change; `None` for a new one.
    pub had: Option<Name>,
    /// Its name then.
    pub name: Name,
    /// The rest of it then.
    pub value: StoredScriptOwned,
}

/// A script of the project.
#[derive(Debug, Clone)]
struct Kept {
    name: Name,
    is_old: bool,
    used_as: ScriptUse,
    text: MaxLen<String, SCRIPT_TEXT_MAX>,
    /// Of the text: whether it waits is asked far more often than it changes.
    hash: TextHash,
    revision: ScriptRevision,
    changed_by: Option<ActorId>,
    since: Since,
    /// The agents on other PCs that wrote any of it since it was made, or was last empty.
    far: FarText,
}

/// The scripts of one project.
#[derive(Debug, Default)]
pub struct Store {
    /// The state followed; `None` before the first.
    stamp: Option<Stamp>,
    scripts: BTreeMap<ScriptId, Kept>,
    /// The greatest number given.
    last: u32,
    /// The last revision of each script that is gone, and who on another PC wrote any of it.
    gone: BTreeMap<ScriptId, (ScriptRevision, FarText)>,
    /// The analyses, decoders and looks whose text changed or went, until [Self::take_changed].
    changed: BTreeSet<ScriptId>,
    /// Whether a script came, went or changed, until [Self::take_is_changed].
    is_changed: bool,
}

impl Store {
    /// Whether it has no script.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    /// The state it follows; `None` before the first.
    #[must_use]
    pub fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }

    /// Takes `scripts`, all the project holds in the state `stamp`, and `given`, the greatest number it says was given.
    /// An older state than the one followed is passed over. Whether this is the first of its project.
    pub fn follow(&mut self, stamp: Stamp, given: u32, scripts: Vec<Stored>) -> bool {
        if self.stamp.is_some_and(|followed| followed >= stamp) {
            return false;
        }
        let is_first = self.stamp.is_none();
        let has_moved = self.stamp.is_none_or(|followed| followed.project != stamp.project);
        let shown = self.list(&Known::default());
        let mut before = core::mem::take(&mut self.scripts);
        for stored in scripts.into_iter().take(SCRIPTS_MAX) {
            let script = ScriptId(stored.value.id);
            let was = before.remove(&script);
            let state_was = was.as_ref().map(|kept| (kept.text.clone(), kept.is_old));
            let kept = self.taken(script, was, stored, has_moved);
            if !is_first
                && kept.used_as != ScriptUse::Program
                && state_was.is_none_or(|(text, is_old)| text != kept.text || is_old != kept.is_old)
            {
                self.changed.insert(script);
            }
            self.scripts.insert(script, kept);
        }
        self.put_away(before);
        self.last = self.last.max(given);
        self.stamp = Some(stamp);
        self.is_changed |= !is_first && self.list(&Known::default()) != shown;
        has_moved
    }

    /// Takes `scripts` as no longer in the project: of each only its revision is kept, for one that comes back.
    fn put_away(&mut self, scripts: BTreeMap<ScriptId, Kept>) {
        for (script, kept) in scripts {
            if kept.used_as != ScriptUse::Program {
                self.changed.insert(script);
            }
            self.gone.insert(script, (kept.revision, kept.far));
        }
        while self.gone.len() > GONE_MAX {
            self.gone.pop_first();
        }
    }

    /// `stored` as it is kept, after what `was` kept of it. The revision never goes back, also when an undo brings an
    /// older text back: whoever read a revision and edits from it always meets the text they read.
    fn taken(&mut self, script: ScriptId, was: Option<Kept>, stored: Stored, has_moved: bool) -> Kept {
        let read = ScriptRevision(stored.value.revision.min(READ_REVISION_MAX));
        let next = |revision: ScriptRevision| ScriptRevision(revision.0.saturating_add(1));
        let text = stored.value.text;
        let same = was.as_ref().filter(|was| was.text == text).map(|was| was.hash);
        let hash = same.unwrap_or_else(|| TextHash::of(&text));
        let (revision, since, far) = match was {
            // brought in, or the bringing in undone: nothing seen or run of one says anything of the other
            Some(was) if was.is_old != stored.is_old => {
                let far = if was.text == text {
                    // who wrote it stays with it
                    was.far
                } else if has_moved {
                    FarText::Absent
                } else {
                    was.far.with(stored.far)
                };
                (read.max(was.revision), Since::new(&text, None), far)
            }
            Some(was) if was.text == text => (read.max(was.revision), was.since, was.far),
            // another project may have another script of this number
            Some(was) if has_moved => (read.max(next(was.revision)), Since::new(&text, None), FarText::Absent),
            Some(was) => {
                let since = was.since.changed((was.text.as_str(), text.as_str()), stored.agent);
                (read.max(next(was.revision)), since, was.far.with(stored.far))
            }
            None => {
                let gone = self.gone.remove(&script);
                let (revision, far) = gone.map_or((read, FarText::Absent), |(gone, far)| (read.max(next(gone)), far));
                if has_moved {
                    // who wrote a line before this session is not known, but for what [Self::note_far] finds
                    (revision, Since::new(&text, None), FarText::Absent)
                } else {
                    (revision, Since::new(&text, stored.agent), far.with(stored.far))
                }
            }
        };
        Kept {
            name: stored.name,
            is_old: stored.is_old,
            used_as: used_as(stored.value.used_as),
            text,
            hash,
            revision,
            changed_by: stored.changed_by,
            since,
            far,
        }
    }

    /// Marks the scripts whose text `known` names, and those written from one, as of the agent on another PC that wrote it.
    /// Returns the texts that are to be added to `known`. An empty text is nobody's.
    pub fn note_far(&mut self, known: &FarTexts) -> Vec<(TextHash, FarText)> {
        let mut new = Vec::new();
        for kept in self.scripts.values_mut() {
            if kept.text.trim().is_empty() {
                kept.far = FarText::Absent;
                continue;
            }
            let named = known.of(kept.hash);
            kept.far = core::mem::take(&mut kept.far).with(named.clone());
            if kept.far != named {
                new.push((kept.hash, kept.far.clone()));
            }
        }
        new
    }

    /// Takes the mark of [Self::note_far] off every script, also off one that an undo may bring back.
    pub fn forget_far(&mut self) {
        self.scripts.values_mut().for_each(|kept| kept.far = FarText::Absent);
        self.gone.values_mut().for_each(|(_, far)| *far = FarText::Absent);
    }

    /// The agent on another PC that wrote any of `script`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn far(&self, script: ScriptId) -> Result<FarText, ScriptsError> {
        Ok(self.kept(script)?.far.clone())
    }

    /// The analyses, decoders and looks whose text changed, came back or went since the last call.
    pub fn take_changed(&mut self) -> BTreeSet<ScriptId> {
        core::mem::take(&mut self.changed)
    }

    /// Whether a script came, went or changed, its name or its text, since the last call.
    pub fn take_is_changed(&mut self) -> bool {
        core::mem::take(&mut self.is_changed)
    }

    /// The scripts, by name. `known` says which of them wait for a first run.
    #[must_use]
    pub fn list(&self, known: &Known) -> MaxLen<Vec<ScriptInfoOwned>, SCRIPTS_MAX> {
        let mut all: Vec<_> = self.scripts.iter().map(|(id, kept)| kept.info(*id, known)).collect();
        all.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
        MaxLen::new(all).expect("no more than SCRIPTS_MAX are followed")
    }

    fn kept(&self, script: ScriptId) -> Result<&Kept, ScriptsError> {
        self.scripts.get(&script).ok_or(ScriptsError::UnknownScript)
    }

    /// [Self::kept] of a script that may run and change: not one of an older version.
    fn usable(&self, script: ScriptId) -> Result<&Kept, ScriptsError> {
        let kept = self.kept(script)?;
        if kept.is_old { Err(ScriptsError::Old) } else { Ok(kept) }
    }

    /// The scripts of an older version, each with the name it gets, as they are brought in: with their numbers.
    #[must_use]
    pub fn old(&self) -> Vec<(Name, StoredScriptOwned)> {
        let old = self.scripts.iter().filter(|(_, kept)| kept.is_old);
        old.map(|(script, kept)| (kept.name.clone(), kept.value(*script))).collect()
    }

    /// The number of the script called `name`, one of an older version not among them.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<ScriptId> {
        let mut at_paths = self.scripts.iter().filter(|(_, kept)| !kept.is_old);
        at_paths.find(|(_, kept)| kept.name.as_str() == name).map(|(script, _)| *script)
    }

    /// The revision of `script`; `None` when there is none.
    #[must_use]
    pub fn revision_of(&self, script: ScriptId) -> Option<ScriptRevision> {
        self.scripts.get(&script).map(|kept| kept.revision)
    }

    /// Whether the script called `name` is `script`, or none has the name where that is `None`.
    #[must_use]
    pub fn holds(&self, name: &str, script: Option<&StoredScriptOwned>) -> bool {
        let there = self.named(name).and_then(|there| Some(self.scripts.get(&there)?.value(there)));
        there.as_ref() == script
    }

    /// `script` with its text.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn get(&self, script: ScriptId, known: &Known) -> Result<ScriptTextOwned, ScriptsError> {
        let kept = self.kept(script)?;
        Ok(ScriptTextOwned { info: kept.info(script, known), text: kept.text.clone() })
    }

    /// The bytes of the text of `script`; 0 for one that is not there.
    #[must_use]
    pub fn size_of(&self, script: ScriptId) -> Count<Byte, u64> {
        Count::new(self.scripts.get(&script).map_or(0, |kept| kept.text.len() as u64))
    }

    /// Whether a script, a program too, has a text that nobody wrote or ran on this PC.
    #[must_use]
    pub fn has_foreign(&self, known: &Known) -> bool {
        self.scripts.values().any(|kept| !known.holds_hash(kept.hash))
    }

    /// The agent that changed each line of `script` since the person last ran it.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn lines(&self, script: ScriptId) -> Result<&[Option<ActorId>], ScriptsError> {
        Ok(self.kept(script)?.since.lines())
    }

    /// What agents did to `script` since the person last ran it, in words: the lines that went, the lines that came.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn by_agents(&self, script: ScriptId) -> Result<Vec<String>, ScriptsError> {
        let kept = self.kept(script)?;
        Ok(kept.since.by_agents(&kept.text))
    }

    /// The number of a new script: the one after the greatest given. A project from elsewhere may say that the greatest
    /// one there is was given; then it is the smallest that no script has or had here.
    fn next_number(&self) -> Option<ScriptId> {
        let is_free = |id: &ScriptId| !self.scripts.contains_key(id) && !self.gone.contains_key(id);
        let next = self.last.checked_add(1).map(ScriptId);
        next.or_else(|| (1..=u32::MAX).map(ScriptId).find(is_free))
    }

    /// A new script called `name`, with a number no script of the project had.
    ///
    /// # Errors
    ///
    /// [ScriptsError::NameTaken], [ScriptsError::Limit] past [SCRIPTS_MAX] and when no number is left.
    pub fn created(&self, name: Name, used_as: ScriptPurpose, text: MaxLen<String, SCRIPT_TEXT_MAX>) -> Result<Put, ScriptsError> {
        let full = |max| ScriptsError::Limit { limit: LimitError::TooMany { max } };
        if self.scripts.values().filter(|kept| !kept.is_old).count() >= SCRIPTS_MAX {
            return Err(full(u32::try_from(SCRIPTS_MAX).unwrap_or(u32::MAX)));
        }
        self.free(&name, None)?;
        let ScriptId(id) = self.next_number().ok_or_else(|| full(u32::MAX))?;
        let value = StoredScriptOwned { id, used_as, revision: 1, text };
        Ok(Put { had: None, name, value })
    }

    /// Refuses `name` when a script other than `except` has it. One of an older version gives way: it gets another name.
    fn free(&self, name: &str, except: Option<ScriptId>) -> Result<(), ScriptsError> {
        let is_taken = self.named(name).is_some_and(|script| Some(script) != except);
        if is_taken { Err(ScriptsError::NameTaken) } else { Ok(()) }
    }

    /// `script` after `change`, made from the revision `base`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::Changed] when another edit came first, [ScriptsError::Old] for one of an older version, and those of
    /// [edit::changed].
    pub fn edited(&self, script: ScriptId, base: ScriptRevision, change: &TextChangeOwned) -> Result<Put, ScriptsError> {
        let kept = self.usable(script)?;
        if kept.revision != base {
            return Err(ScriptsError::Changed { now: kept.revision });
        }
        let value = StoredScriptOwned {
            text: edit::changed(&kept.text, change)?,
            revision: kept.revision.0.saturating_add(1),
            ..kept.value(script)
        };
        Ok(Put { had: Some(kept.name.clone()), name: kept.name.clone(), value })
    }

    /// `script` with the name `name`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript], [ScriptsError::NameTaken], [ScriptsError::Old].
    pub fn renamed(&self, script: ScriptId, name: Name) -> Result<Put, ScriptsError> {
        let kept = self.usable(script)?;
        self.free(&name, Some(script))?;
        Ok(Put { had: Some(kept.name.clone()), name, value: kept.value(script) })
    }

    /// The name of `script`, to remove it.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript], [ScriptsError::Old].
    pub fn to_remove(&self, script: ScriptId) -> Result<Name, ScriptsError> {
        self.usable(script).map(|kept| kept.name.clone())
    }

    /// Whether the person saw every risky command of `now` before and ran `script` with them, and no agent changed its
    /// text since.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn saw(&self, script: ScriptId, now: &BTreeSet<String>) -> Result<bool, ScriptsError> {
        Ok(self.kept(script)?.since.saw(now))
    }

    /// Notes that the person saw `now` and runs `script`.
    pub fn sees(&mut self, script: ScriptId, now: BTreeSet<String>) {
        if let Some(kept) = self.scripts.get_mut(&script) {
            kept.since.sees(now);
        }
    }

    /// Notes that the person runs `script`: no line of it is an agent's change since.
    pub fn runs(&mut self, script: ScriptId) {
        if let Some(kept) = self.scripts.get_mut(&script) {
            kept.since.runs();
        }
    }
}

impl Kept {
    /// What the project holds of `script` beside its name.
    fn value(&self, script: ScriptId) -> StoredScriptOwned {
        StoredScriptOwned {
            id: script.0,
            used_as: purpose(self.used_as).unwrap_or(ScriptPurpose::Program),
            revision: self.revision.0,
            text: self.text.clone(),
        }
    }

    /// Whether it may not run before the person ran it here.
    fn waits(&self, known: &Known) -> bool {
        self.used_as != ScriptUse::Program && !known.holds_hash(self.hash)
    }

    fn info(&self, script: ScriptId, known: &Known) -> ScriptInfoOwned {
        ScriptInfoOwned {
            script,
            name: self.name.clone(),
            used_as: self.used_as,
            revision: self.revision,
            changed_by: self.changed_by,
            waits: self.waits(known),
            is_old: self.is_old,
        }
    }
}

/// How a project says `used_as`; `None` for a use a later version added.
#[must_use]
pub fn purpose(used_as: ScriptUse) -> Option<ScriptPurpose> {
    match used_as {
        ScriptUse::Program => Some(ScriptPurpose::Program),
        ScriptUse::Analysis => Some(ScriptPurpose::Analysis),
        ScriptUse::Decoder => Some(ScriptPurpose::Decoder),
        ScriptUse::Look => Some(ScriptPurpose::Look),
        ScriptUse::Unknown(_) => None,
    }
}

/// How the commands say `purpose`.
#[must_use]
pub fn used_as(purpose: ScriptPurpose) -> ScriptUse {
    match purpose {
        ScriptPurpose::Program => ScriptUse::Program,
        ScriptPurpose::Analysis => ScriptUse::Analysis,
        ScriptPurpose::Decoder => ScriptUse::Decoder,
        ScriptPurpose::Look => ScriptUse::Look,
        ScriptPurpose::Unknown(use_) => ScriptUse::Unknown(use_),
    }
}

#[cfg(test)]
mod tests;
