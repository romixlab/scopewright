//! The scripts of one project, as the commands show them.
//!
//! The project holds the scripts, as its items. A [Store] follows it: [Store::follow] takes what the project holds now,
//! whoever changed it and by which way, an undo included. An edit is planned here and written there: [Store::created],
//! [Store::edited] and [Store::renamed] say what to put. What the project must not hold lies here alone: the commands
//! the person saw, and the lines an agent changed since.

use crate::edit;
use crate::far::FarTexts;
use crate::known::{Known, TextHash};
use crate::since::Since;
use std::collections::{BTreeMap, BTreeSet};
use sw_actors::FarText;
use sw_api_types::{ActorId, EntryRef, LimitError};
use sw_items::project_script::{ProjectScriptOwned, ScriptPurpose};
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

/// A script as the project holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its item.
    pub item: EntryRef,
    /// What the item holds.
    pub script: ProjectScriptOwned,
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
    /// The item to change; `None` for a new one.
    pub item: Option<EntryRef>,
    /// What it holds then.
    pub script: ProjectScriptOwned,
}

/// A script of the project.
#[derive(Debug, Clone)]
struct Kept {
    item: EntryRef,
    name: MaxLen<String, SCRIPT_NAME_MAX>,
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
    /// The analyses and decoders whose text changed or went, until [Self::take_changed].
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
            let script = ScriptId(stored.script.id);
            let was = before.remove(&script);
            let text_was = was.as_ref().map(|kept| kept.text.clone());
            let kept = self.taken(script, was, stored, has_moved);
            if !is_first && kept.used_as != ScriptUse::Program && text_was.as_ref() != Some(&kept.text) {
                self.changed.insert(script);
            }
            self.scripts.insert(script, kept);
        }
        for (script, kept) in before {
            if kept.used_as != ScriptUse::Program {
                self.changed.insert(script);
            }
            self.gone.insert(script, (kept.revision, kept.far));
        }
        while self.gone.len() > GONE_MAX {
            self.gone.pop_first();
        }
        self.last = self.last.max(given);
        self.stamp = Some(stamp);
        self.is_changed |= !is_first && self.list(&Known::default()) != shown;
        has_moved
    }

    /// `stored` as it is kept, after what `was` kept of it. The revision never goes back, also when an undo brings an
    /// older text back: whoever read a revision and edits from it always meets the text they read.
    fn taken(&mut self, script: ScriptId, was: Option<Kept>, stored: Stored, has_moved: bool) -> Kept {
        let read = ScriptRevision(stored.script.revision.min(READ_REVISION_MAX));
        let next = |revision: ScriptRevision| ScriptRevision(revision.0.saturating_add(1));
        let text = stored.script.text;
        let same = was.as_ref().filter(|was| was.text == text).map(|was| was.hash);
        let hash = same.unwrap_or_else(|| TextHash::of(&text));
        let (revision, since, far) = match was {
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
            item: stored.item,
            name: stored.script.name,
            used_as: used_as(stored.script.used_as),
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

    /// The agent on another PC that wrote any of `script`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn far(&self, script: ScriptId) -> Result<FarText, ScriptsError> {
        Ok(self.kept(script)?.far.clone())
    }

    /// The analyses and decoders whose text changed, came back or went since the last call.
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
    pub fn created(
        &self,
        name: MaxLen<String, SCRIPT_NAME_MAX>,
        used_as: ScriptPurpose,
        text: MaxLen<String, SCRIPT_TEXT_MAX>,
    ) -> Result<Put, ScriptsError> {
        let full = |max| ScriptsError::Limit { limit: LimitError::TooMany { max } };
        if self.scripts.len() >= SCRIPTS_MAX {
            return Err(full(u32::try_from(SCRIPTS_MAX).unwrap_or(u32::MAX)));
        }
        self.free(&name, None)?;
        let ScriptId(id) = self.next_number().ok_or_else(|| full(u32::MAX))?;
        let given = self.last.max(id);
        let script = ProjectScriptOwned { id, given, name, used_as, revision: 1, text };
        Ok(Put { item: None, script })
    }

    /// Refuses `name` when a script other than `except` has it.
    fn free(&self, name: &str, except: Option<ScriptId>) -> Result<(), ScriptsError> {
        let taken = self.scripts.iter().any(|(id, kept)| Some(*id) != except && kept.name.as_str() == name);
        if taken { Err(ScriptsError::NameTaken) } else { Ok(()) }
    }

    /// `script` after `change`, made from the revision `base`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::Changed] when another edit came first, and those of [edit::changed].
    pub fn edited(&self, script: ScriptId, base: ScriptRevision, change: &TextChangeOwned) -> Result<Put, ScriptsError> {
        let kept = self.kept(script)?;
        if kept.revision != base {
            return Err(ScriptsError::Changed { now: kept.revision });
        }
        let mut put = self.put(script, kept);
        put.script.text = edit::changed(&kept.text, change)?;
        put.script.revision = kept.revision.0.saturating_add(1);
        Ok(put)
    }

    /// `script` with the name `name`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript], [ScriptsError::NameTaken].
    pub fn renamed(&self, script: ScriptId, name: MaxLen<String, SCRIPT_NAME_MAX>) -> Result<Put, ScriptsError> {
        let kept = self.kept(script)?;
        self.free(&name, Some(script))?;
        let mut put = self.put(script, kept);
        put.script.name = name;
        Ok(put)
    }

    /// The item of `script`, to delete it.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn item(&self, script: ScriptId) -> Result<EntryRef, ScriptsError> {
        self.kept(script).map(|kept| kept.item)
    }

    /// `kept` as its item holds it now.
    fn put(&self, script: ScriptId, kept: &Kept) -> Put {
        let script = ProjectScriptOwned {
            id: script.0,
            given: self.last,
            name: kept.name.clone(),
            used_as: purpose(kept.used_as).unwrap_or(ScriptPurpose::Program),
            revision: kept.revision.0,
            text: kept.text.clone(),
        };
        Put { item: Some(kept.item), script }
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
        ScriptUse::Unknown(_) => None,
    }
}

/// How the commands say `purpose`.
fn used_as(purpose: ScriptPurpose) -> ScriptUse {
    match purpose {
        ScriptPurpose::Program => ScriptUse::Program,
        ScriptPurpose::Analysis => ScriptUse::Analysis,
        ScriptPurpose::Decoder => ScriptUse::Decoder,
        ScriptPurpose::Unknown(use_) => ScriptUse::Unknown(use_),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ProjectId;
    use sw_api_types::eventfull_core::ProjectRef;

    const ROMAN: ActorId = ActorId(1);
    const AGENT: ActorId = ActorId(2);

    /// A project in memory: the items, and the store that follows them.
    #[derive(Default)]
    struct Bench {
        store: Store,
        items: Vec<Stored>,
        version: u64,
        project: u64,
        /// As whom on another PC the next write is made.
        writes: FarText,
    }

    fn name(name: &str) -> MaxLen<String, SCRIPT_NAME_MAX> {
        MaxLen::new(name.to_owned()).expect("short")
    }

    fn text(text: &str) -> MaxLen<String, SCRIPT_TEXT_MAX> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    fn whole(whole: &str) -> TextChangeOwned {
        TextChangeOwned::Whole(text(whole))
    }

    #[test]
    fn who_wrote_on_another_pc_stays_with_a_script() {
        let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
        let mut bench = Bench::default();
        let mut known = FarTexts::default();
        let script = bench.create("sweep", "one\n", ScriptPurpose::Program);
        assert!(bench.store.note_far(&known).is_empty());
        let edits = |bench: &mut Bench, to: &str, by: ActorId, far: FarText| {
            let put = bench
                .store
                .edited(script, bench.store.kept(script).expect("there").revision, &whole(to))
                .expect("edited");
            bench.writes = far;
            bench.write(put, by);
            bench.writes = FarText::Absent;
        };
        edits(&mut bench, "one\ntwo\n", ActorId(2), far.clone());
        let new = bench.store.note_far(&known);
        assert_eq!(new, [(TextHash::of("one\ntwo\n"), far.clone())]);
        new.into_iter().for_each(|(hash, far)| known.add(hash, far));
        bench.store.runs(script);
        edits(&mut bench, "three\n", ROMAN, FarText::Absent);
        assert_eq!(bench.store.note_far(&known).len(), 1, "a text made from it is noted too");
        assert_eq!(bench.store.far(script), Ok(far.clone()), "a run and an edit of the person take nothing off");
        edits(&mut bench, "\n", ROMAN, FarText::Absent);
        bench.store.note_far(&known);
        assert_eq!(bench.store.far(script), Ok(FarText::Absent), "an empty text is nobody's");

        let copy = bench.create("copy", "one\ntwo\n", ScriptPurpose::Program);
        bench.store.note_far(&known);
        assert_eq!(bench.store.far(copy), Ok(far), "the text is known wherever it is");
    }

    fn paths(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    impl Bench {
        /// Writes `put` as `by`, as the project does.
        fn write(&mut self, put: Put, by: ActorId) -> ScriptId {
            let id = ScriptId(put.script.id);
            let project = ProjectId([1; 16]);
            let item = put.item.unwrap_or(EntryRef::Project(ProjectRef { project, ordinal: u64::from(id.0) }));
            self.items.retain(|stored| stored.item != item);
            let agent = (by != ROMAN).then_some(by);
            self.items.push(Stored {
                item,
                script: put.script,
                changed_by: Some(by),
                agent,
                far: self.writes.clone(),
            });
            self.follow();
            id
        }

        fn follow(&mut self) {
            self.version += 1;
            let given = self.items.iter().map(|stored| stored.script.given).max().unwrap_or(0);
            let stamp = Stamp { project: self.project, version: self.version };
            self.store.follow(stamp, given, self.items.clone());
        }

        fn create(&mut self, called: &str, holds: &str, used_as: ScriptPurpose) -> ScriptId {
            let put = self.store.created(name(called), used_as, text(holds)).expect("it may be made");
            self.write(put, ROMAN)
        }

        fn edit(&mut self, script: ScriptId, to: &str, by: ActorId) {
            let base = self.revision(script);
            let put = self.store.edited(script, base, &whole(to)).expect("it may be changed");
            self.write(put, by);
        }

        fn revision(&self, script: ScriptId) -> ScriptRevision {
            self.store.get(script, &Known::default()).expect("it is there").info.revision
        }
    }

    #[test]
    fn an_edit_from_an_older_revision_is_refused() {
        let mut bench = Bench::default();
        let id = bench.create("a", "1", ScriptPurpose::Program);
        bench.edit(id, "2", ROMAN);
        let refused = bench.store.edited(id, ScriptRevision(1), &whole("3"));
        assert_eq!(refused, Err(ScriptsError::Changed { now: ScriptRevision(2) }), "the first edit made revision 2");
        let read = bench.store.get(id, &Known::default()).expect("it is there");
        assert_eq!(read.text.as_str(), "2", "nothing was written");
    }

    #[test]
    fn a_revision_never_comes_back_with_another_text() {
        let mut bench = Bench::default();
        let id = bench.create("a", "1", ScriptPurpose::Program);
        let before = bench.items.clone();
        bench.edit(id, "2", ROMAN);
        bench.items = before.clone();
        bench.follow();
        assert_eq!(bench.revision(id), ScriptRevision(3), "an undo is one more change");
        bench.items.clear();
        bench.follow();
        assert!(bench.store.is_empty(), "removed");
        bench.items = before;
        bench.follow();
        assert_eq!(bench.revision(id), ScriptRevision(4), "so is a script that comes back");
    }

    #[test]
    fn two_scripts_never_share_a_name() {
        let mut bench = Bench::default();
        let id = bench.create("a", "", ScriptPurpose::Program);
        let second = bench.store.created(name("a"), ScriptPurpose::Program, text(""));
        assert_eq!(second, Err(ScriptsError::NameTaken), "the name is in use");
        assert!(bench.store.renamed(id, name("a")).is_ok(), "its own name is free to it");
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let mut bench = Bench::default();
        let first = bench.create("a", "", ScriptPurpose::Program);
        bench.items.clear();
        bench.follow();
        let second = bench.create("a", "", ScriptPurpose::Program);
        assert!(second > first, "{second:?} is not the number of the removed {first:?}");
    }

    #[test]
    fn a_project_that_gave_its_greatest_number_takes_new_scripts() {
        let mut bench = Bench::default();
        let first = bench.create("a", "", ScriptPurpose::Program);
        bench.items[0].script.given = u32::MAX;
        bench.follow();
        let second = bench.create("b", "", ScriptPurpose::Program);
        bench.items.retain(|stored| stored.script.id != second.0);
        bench.follow();
        let third = bench.create("b", "", ScriptPurpose::Program);
        assert!(first != second && second != third && first != third, "{first:?}, {second:?}, {third:?}");
    }

    #[test]
    fn an_older_state_never_replaces_a_newer_one() {
        let mut bench = Bench::default();
        let id = bench.create("a", "1", ScriptPurpose::Program);
        bench.store.follow(Stamp { project: 0, version: 0 }, 0, Vec::new());
        assert!(bench.store.get(id, &Known::default()).is_ok(), "the script stays");
    }

    #[test]
    fn a_list_that_grew_is_not_seen() {
        let mut bench = Bench::default();
        let id = bench.create("a", "", ScriptPurpose::Program);
        assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(false), "nothing was seen yet");
        bench.store.sees(id, paths(&["x", "y"]));
        assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(true), "a shorter list needs no new look");
        assert_eq!(bench.store.saw(id, &paths(&["x", "z"])), Ok(false), "a longer one does");
    }

    #[test]
    fn what_was_seen_is_not_kept_for_another_projects_script() {
        let mut bench = Bench::default();
        let id = bench.create("a", "1", ScriptPurpose::Program);
        bench.store.sees(id, paths(&["x"]));
        bench.project += 1;
        bench.items[0].script.text = text("2");
        bench.follow();
        assert_eq!(bench.store.saw(id, &paths(&["x"])), Ok(false), "another text under the same number");
    }

    #[test]
    fn a_line_an_agent_changed_is_marked_until_the_person_runs_it() {
        let mut bench = Bench::default();
        let id = bench.create("a", "one\ntwo\nthree", ScriptPurpose::Program);
        bench.edit(id, "one\n2\nthree", AGENT);
        assert_eq!(bench.store.lines(id), Ok(&[None, Some(AGENT), None][..]), "the agent's line");
        bench.edit(id, "1\n2\n3", ROMAN);
        assert_eq!(bench.store.lines(id), Ok(&[None, Some(AGENT), None][..]), "the person's own edit hides it not");
        bench.store.runs(id);
        assert_eq!(bench.store.lines(id), Ok(&[None; 3][..]), "the person ran it");
    }

    #[test]
    fn only_an_unknown_analysis_or_decoder_waits() {
        let mut bench = Bench::default();
        let analysis = bench.create("a", "fn analyse(i, s) {}", ScriptPurpose::Analysis);
        let program = bench.create("b", "print(1)", ScriptPurpose::Program);
        let mut known = Known::default();
        let waits = |id, known: &Known| bench.store.get(id, known).expect("it is there").info.waits;
        assert!(waits(analysis, &known), "nobody ran it here");
        assert!(!waits(program, &known), "a program runs only by hand");
        known.add("fn analyse(i, s) {}");
        assert!(!waits(analysis, &known), "its text is known now");
        assert!(bench.store.has_foreign(&known), "the program's text is not");
        known.add("print(1)");
        assert!(!bench.store.has_foreign(&known), "now all are");
    }

    #[test]
    fn a_changed_analysis_is_told_once() {
        let mut bench = Bench::default();
        let id = bench.create("a", "1", ScriptPurpose::Analysis);
        bench.store.take_changed();
        let put = bench.store.renamed(id, name("b")).expect("free");
        bench.write(put, ROMAN);
        assert!(bench.store.take_changed().is_empty(), "a new name changes no result");
        bench.edit(id, "2", ROMAN);
        assert_eq!(bench.store.take_changed(), BTreeSet::from([id]), "a new text does");
        assert!(bench.store.take_changed().is_empty(), "it was told");
        bench.items.clear();
        bench.follow();
        assert_eq!(bench.store.take_changed(), BTreeSet::from([id]), "so does its removal");
    }

    #[test]
    fn a_new_version_of_the_project_with_the_same_scripts_is_no_change() {
        let mut bench = Bench::default();
        bench.follow();
        let id = bench.create("a", "1", ScriptPurpose::Program);
        assert!(bench.store.take_is_changed(), "a script came");
        bench.follow();
        assert!(!bench.store.take_is_changed(), "something else in the project changed");
        bench.edit(id, "2", ROMAN);
        assert!(bench.store.take_is_changed(), "its text changed");
        let put = bench.store.renamed(id, name("b")).expect("free");
        bench.write(put, ROMAN);
        assert!(bench.store.take_is_changed(), "its name changed");
        bench.items.clear();
        bench.follow();
        assert!(bench.store.take_is_changed(), "it went");
    }
}
