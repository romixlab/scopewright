//! The scripts of a project (SCR-1): a `sw_items::project_script::StoredScript` at each path `scripts/<name>`.
//!
//! A script is put, renamed and removed as an entry of whoever does it, as any value at a path is. So its actor undoes it,
//! the project has unsaved changes at once, and a save seals it. Scripts run from these paths alone: those that a project of
//! an older version keeps in items (`old_scripts`) are read beside them.
//!
//! No number is given twice in a project. A script goes when it is removed or its making is undone, so
//! [Tapes::keep_script_number] first keeps each new number in an item of the app's own.
//!
//! A project may come from anyone. [Tapes::scripts] leaves out what it cannot take, says why, and never changes it.

use crate::items::{Editor, ItemError, is_note};
use crate::old_scripts::{KEEPER, OldScripts, is_script};
use crate::tapes::Tapes;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{
    CallOwned, EditPathsOwned, EntryRef, PathContentOwned, PathEditOwned, PathValueOwned, ProjectModel, PutPathOwned, RemovePathOwned,
    TypedItemOwned,
};
use sw_api_types::{ActorId, DataRoot, LookupError};
use sw_items::project_script::{self, SCRIPT_NAME_MAX, STORED_SCRIPT_PATH, StoredScriptOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;

pub use crate::old_scripts::OldScript;

/// Most scripts read from a project, those of an older version with them; the others stay in it, unread.
const PROJECT_SCRIPTS_MAX: usize = 128;
/// Most paths below `scripts/` looked at: what a hand-made project holds there beside scripts does not hold up who opens it.
const PATHS_READ_MAX: Count<Item, u32> = Count::new(1024);

/// A script at its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathScript {
    /// Its name, the path below `scripts/`.
    pub name: MaxLen<String, SCRIPT_NAME_MAX>,
    /// What lies there.
    pub value: StoredScriptOwned,
    /// Who made the entry it is as of.
    pub changed_by: Option<ActorId>,
}

/// Why a path or an item is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// It does not decode: it is no script, it is damaged, or a later version wrote it.
    Unreadable,
    /// One before it has its number, or it has the app's own.
    SameNumber,
    /// The project has `PROJECT_SCRIPTS_MAX` before it.
    TooMany,
    /// Its name is longer than a script's may be.
    LongName,
}

impl core::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "it cannot be read",
            Self::SameNumber => "another script has its number",
            Self::TooMany => "the project has too many scripts",
            Self::LongName => "its name is too long",
        })
    }
}

/// The scripts a project holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredScripts {
    /// The scripts, by path; each number once.
    pub scripts: Vec<PathScript>,
    /// Those of an older version that are not brought in, in the order their items were made.
    pub old: Vec<OldScript>,
    /// The greatest number given that the project says.
    pub given: u32,
    /// The paths and items left out, which stay in the project as they are.
    pub left_out: Vec<(String, LeftOut)>,
}

impl Tapes {
    /// Whether the project holds a comment, a marker or a script of an older version.
    pub fn has_items(&self) -> bool {
        self.captures()
            .store()
            .project()
            .user_items()
            .iter()
            .any(|(item, _)| is_note(&item.payload) || is_script(item))
    }

    /// Whether the project holds what a person would miss: a tape, a comment, a marker, an attached decoder, or anything at a path.
    pub fn holds_something(&self) -> bool {
        let store = self.captures().store();
        let one = Count::new(1);
        let has_path = || DataRoot::ALL.iter().any(|root| !store.paths_below(root.prefix(), None, one).paths.is_empty());
        !self.list().is_empty() || self.has_items() || self.keeps_decoders() || has_path()
    }

    /// How many entries the project took since it was opened: while it is the same, [Self::scripts] is too.
    pub fn project_version(&self) -> u64 {
        self.captures().store().project().version()
    }

    /// The scripts of the project, at most `PROJECT_SCRIPTS_MAX`, those of an older version last.
    pub fn scripts(&self) -> StoredScripts {
        let store = self.captures().store();
        let mut found = StoredScripts::default();
        let mut numbers = BTreeSet::new();
        for path in store.paths_below(DataRoot::Scripts.prefix(), None, PATHS_READ_MAX).paths {
            let value = store.path_value(&path).as_ref().and_then(read);
            let Some(value) = value else {
                found.left_out.push((path, LeftOut::Unreadable));
                continue;
            };
            found.given = found.given.max(value.id);
            let name = path.strip_prefix(DataRoot::Scripts.prefix()).unwrap_or_default();
            let Ok(name) = MaxLen::new(name.to_owned()) else {
                found.left_out.push((path, LeftOut::LongName));
                continue;
            };
            if value.id == KEEPER || !numbers.insert(value.id) {
                found.left_out.push((path, LeftOut::SameNumber));
            } else if found.scripts.len() >= PROJECT_SCRIPTS_MAX {
                found.left_out.push((path, LeftOut::TooMany));
            } else {
                let newest = store.path_trail(&path, Count::new(1)).steps.pop();
                let changed_by = newest.map(|step| step.version.by.actor);
                found.scripts.push(PathScript { name, value, changed_by });
            }
        }
        let room = PROJECT_SCRIPTS_MAX.saturating_sub(found.scripts.len());
        let OldScripts { scripts, given, left_out } = self.old_scripts(&numbers, room);
        found.given = found.given.max(given);
        found.left_out.extend(left_out);
        found.old = scripts;
        found
    }

    /// Puts `script` at the path of `name` as an entry of `by`: a new one, or in place of the one called `had`, which moves
    /// there when that is another name.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `had` is no script of the project, [ItemError::PathTaken] when something else lies at the
    /// path, [ItemError::Encode] and [ItemError::Store] when the project refuses it.
    pub fn put_script(&mut self, by: Editor<'_>, had: Option<&str>, name: &str, script: &StoredScriptOwned) -> Result<EntryRef, ItemError> {
        let value = value(script)?;
        self.edit(by, |model, _| {
            if let Some(had) = had {
                held(model, had)?;
            }
            let moved_from = had.filter(|had| *had != name).map(path_of);
            if had != Some(name) {
                check_free(model, name)?;
            }
            let removed = moved_from.clone().map(|path| PathEditOwned::Remove(RemovePathOwned { path }));
            let put = PathEditOwned::Put(PutPathOwned { path: path_of(name), value, moved_from });
            Ok(edit_paths(core::iter::once(put).chain(removed).collect()))
        })
    }

    /// Removes the script called `name` as an entry of `by`.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `name` is no script of the project, [ItemError::Store] when the project refuses.
    pub fn delete_script(&mut self, by: Editor<'_>, name: &str) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _| {
            held(model, name)?;
            Ok(edit_paths(vec![PathEditOwned::Remove(RemovePathOwned { path: path_of(name) })]))
        })
    }

    /// Puts each of `scripts` at the path of its name, and `beside` with them, by one entry of `by`. The items of an older
    /// version they may come from stay as they are.
    ///
    /// # Errors
    ///
    /// Nothing is put then: [ItemError::PathTaken] when something lies at a path, [ItemError::Encode] and
    /// [ItemError::Store] when the project refuses.
    pub fn bring_in(
        &mut self,
        by: Editor<'_>,
        scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)],
        beside: Option<PathEditOwned>,
    ) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _| put_all(model, scripts, beside))
    }

    /// Whether each of `scripts` is in the project as given, whatever its revision.
    pub fn has_scripts(&self, scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)]) -> bool {
        let now = self.scripts().scripts;
        scripts.iter().all(|given| now.iter().any(|had| is_as(had, given)))
    }

    /// Puts each of `scripts` that is not as given ([Self::has_scripts]) back so, by one entry of `by`: its text, and its name
    /// where the script of its number has another.
    ///
    /// # Errors
    ///
    /// Nothing is put then: [ItemError::PathTaken] when another script, or what is no script, lies at a path,
    /// [ItemError::Encode] and [ItemError::Store] when the project refuses.
    pub fn restore_scripts(
        &mut self,
        by: Editor<'_>,
        scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)],
    ) -> Result<EntryRef, ItemError> {
        let now = self.scripts().scripts;
        let names: BTreeSet<&str> = scripts.iter().map(|(name, _)| name.as_str()).collect();
        let numbers: BTreeSet<u32> = scripts.iter().map(|(_, script)| script.id).collect();
        if now.iter().any(|had| names.contains(had.name.as_str()) && !numbers.contains(&had.value.id)) {
            return Err(ItemError::PathTaken);
        }
        let (mut puts, mut left) = (Vec::new(), Vec::new());
        for given in scripts {
            let (name, script) = given;
            let had = now.iter().find(|had| had.value.id == script.id);
            if had.is_some_and(|had| is_as(had, given)) {
                continue;
            }
            // whoever read the text as of a revision sees that it is another one now
            let before = now.iter().filter(|other| other.value.id == script.id || other.name == *name);
            let revision = before.map(|other| other.value.revision.saturating_add(1)).fold(script.revision, u32::max);
            let value = value(&StoredScriptOwned { revision, ..script.clone() })?;
            // a path that another of `scripts` takes is not left
            let moved_from = had.map(|had| had.name.as_str()).filter(|had| !names.contains(had)).map(path_of);
            left.extend(moved_from.clone());
            puts.push((name.as_str(), PutPathOwned { path: path_of(name), value, moved_from }));
        }
        self.edit(by, |model, _| {
            for (name, _) in &puts {
                if held(model, name).is_err() {
                    check_free(model, name)?;
                }
            }
            let puts = puts.into_iter().map(|(_, put)| PathEditOwned::Put(put));
            let left = left.into_iter().map(|path| PathEditOwned::Remove(RemovePathOwned { path }));
            Ok(edit_paths(puts.chain(left).collect()))
        })
    }

    /// Puts each of `scripts` at the path of its name as the app's own entry, which comes with what the app wrote: no undo
    /// meets it, and it is no unsaved change.
    ///
    /// # Errors
    ///
    /// As [Self::bring_in].
    pub(crate) fn bring_own(&mut self, scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)]) -> Result<(), ItemError> {
        let given = scripts.iter().map(|(_, script)| script.id).max().unwrap_or(KEEPER);
        self.keep_script_number(given).map_err(ItemError::Tape)?;
        let app = self.captures().actor();
        self.captures().store().call_made_as(app, |model, _| put_all(model, scripts, None))?;
        Ok(())
    }
}

/// The entry that puts each of `scripts` at the path of its name in `model`, and `beside` with them.
fn put_all(
    model: &ProjectModel,
    scripts: &[(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)],
    beside: Option<PathEditOwned>,
) -> Result<CallOwned, ItemError> {
    let mut edits = Vec::with_capacity(scripts.len() + 1);
    for (name, script) in scripts {
        check_free(model, name)?;
        let put = PutPathOwned { path: path_of(name), value: value(script)?, moved_from: None };
        edits.push(PathEditOwned::Put(put));
    }
    edits.extend(beside);
    Ok(edit_paths(edits))
}

/// Whether `had` is the script `given`, whatever its revision.
fn is_as(had: &PathScript, (name, given): &(MaxLen<String, SCRIPT_NAME_MAX>, StoredScriptOwned)) -> bool {
    let is_same = had.value.id == given.id && had.value.used_as == given.used_as;
    is_same && had.name == *name && had.value.text == given.text
}

/// The path of the script called `name`.
fn path_of(name: &str) -> String {
    format!("{}{name}", DataRoot::Scripts.prefix())
}

fn edit_paths(edits: Vec<PathEditOwned>) -> CallOwned {
    CallOwned::EditPaths(EditPathsOwned { edits })
}

/// The script that `value` holds; `None` for another value, and for one this version cannot read.
fn read(value: &PathValueOwned) -> Option<StoredScriptOwned> {
    let PathContentOwned::Typed(item) = &value.content else {
        return None;
    };
    project_script::read(&item.ty.krate.crate_id, &item.ty.path, &item.value)
}

/// Refuses a `name` that is no script of `model`.
fn held(model: &ProjectModel, name: &str) -> Result<(), ItemError> {
    let script = model.state.paths.get(&path_of(name)).and_then(read);
    script.map(drop).ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

/// Refuses a `name` where something lies in `model`, read as a script or not.
fn check_free(model: &ProjectModel, name: &str) -> Result<(), ItemError> {
    if model.state.paths.contains_key(&path_of(name)) {
        return Err(ItemError::PathTaken);
    }
    Ok(())
}

/// `script` as the value of its path.
fn value(script: &StoredScriptOwned) -> Result<PathValueOwned, ItemError> {
    let value = script.to_ww_bytes_owned().map_err(ItemError::Encode)?;
    let item = TypedItemOwned { ty: sw_items::type_ref_owned(STORED_SCRIPT_PATH), value };
    Ok(PathValueOwned {
        content: PathContentOwned::Typed(item),
        runs: Vec::new(),
        blobs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_capture::Captures;
    use sw_items::project_script::ScriptPurpose;

    const ANNA: ActorId = ActorId(1);
    const AGENT: ActorId = ActorId(2);

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
    }

    /// The session number `session` on the project file at `path`.
    fn on(path: &Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    fn by(actor: ActorId) -> Editor<'static> {
        let name = if actor == ANNA { "anna" } else { "agent" };
        Editor { actor, doer: doer(name), now: at(100) }
    }

    fn script(id: u32, text: &str) -> StoredScriptOwned {
        StoredScriptOwned {
            id,
            used_as: ScriptPurpose::Program,
            revision: 1,
            text: MaxLen::new(text.to_owned()).expect("short"),
        }
    }

    fn name(name: &str) -> MaxLen<String, SCRIPT_NAME_MAX> {
        MaxLen::new(name.to_owned()).expect("short")
    }

    /// Each script's name and text.
    fn texts(tapes: &Tapes) -> Vec<(String, String)> {
        let scripts = tapes.scripts().scripts.into_iter();
        scripts.map(|stored| (stored.name.to_string(), stored.value.text.to_string())).collect()
    }

    fn pair(name: &str, text: &str) -> (String, String) {
        (name.to_owned(), text.to_owned())
    }

    #[test]
    fn a_script_reads_back_from_its_file() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        tapes.put_script(by(AGENT), None, "bench/power", &script(1, "print(1)")).expect("put");
        assert!(tapes.unstored(), "a new script is an unsaved change");
        drop(tapes);
        let stored = on(&path, 2).scripts();
        let expected = PathScript {
            name: name("bench/power"),
            value: script(1, "print(1)"),
            changed_by: Some(AGENT),
        };
        assert_eq!(stored.scripts, [expected], "the same script, with who wrote it");
        assert_eq!(stored.given, 1, "and the number given");
    }

    #[test]
    fn each_actor_undoes_its_own_edit_of_a_script() {
        let mut tapes = tapes();
        tapes.put_script(by(ANNA), None, "a", &script(1, "a")).expect("put");
        tapes.put_script(by(ANNA), Some("a"), "a", &script(1, "b")).expect("changed");
        assert!(tapes.undo(by(AGENT)).is_err(), "the agent did nothing to undo");
        tapes.undo(by(ANNA)).expect("the change");
        assert_eq!(texts(&tapes), [pair("a", "a")], "the text before the change");
        tapes.put_script(by(ANNA), Some("a"), "b", &script(1, "a")).expect("renamed");
        assert_eq!(texts(&tapes), [pair("b", "a")], "under its new name alone");
        tapes.undo(by(ANNA)).expect("the rename");
        tapes.delete_script(by(ANNA), "a").expect("deleted");
        assert!(texts(&tapes).is_empty(), "gone");
        tapes.undo(by(ANNA)).expect("the delete");
        assert_eq!(texts(&tapes), [pair("a", "a")], "back, with its number");
    }

    #[test]
    fn a_number_stays_given_after_its_script_is_gone() {
        let mut tapes = tapes();
        for (number, name) in [(1, "a"), (2, "b")] {
            tapes.keep_script_number(number).expect("kept");
            tapes.put_script(by(ANNA), None, name, &script(number, "x")).expect("put");
        }
        tapes.undo(by(ANNA)).expect("the app's own item is in nobody's way");
        assert_eq!(texts(&tapes), [pair("a", "x")], "the making of the second one is undone");
        assert_eq!(tapes.scripts().given, 2, "its number stays given");
        tapes.delete_script(by(ANNA), "a").expect("deleted");
        assert_eq!((tapes.scripts().scripts.len(), tapes.scripts().given), (0, 2), "no script, and the number");
    }

    #[test]
    fn a_path_in_use_is_never_written_over() {
        let mut tapes = tapes();
        tapes.put_script(by(ANNA), None, "a", &script(1, "a")).expect("put");
        tapes.put_script(by(ANNA), None, "b", &script(2, "b")).expect("put");
        for refused in [
            tapes.put_script(by(ANNA), None, "a", &script(3, "c")),
            tapes.put_script(by(ANNA), Some("a"), "b", &script(1, "a")),
            tapes.bring_in(by(ANNA), &[(name("c"), script(3, "c")), (name("b"), script(4, "d"))], None),
        ] {
            assert!(matches!(refused, Err(ItemError::PathTaken)), "refused: {refused:?}");
        }
        assert_eq!(texts(&tapes), [pair("a", "a"), pair("b", "b")]);
    }

    #[test]
    fn scripts_put_back_are_as_given_in_one_step_that_undo_takes_back() {
        let mut tapes = tapes();
        let given = [
            (name("a"), script(1, "a")),
            (name("b"), script(2, "b")),
            (name("c"), script(3, "c")),
        ];
        tapes.bring_in(by(ANNA), &given, None).expect("put");
        assert!(tapes.has_scripts(&given));
        tapes
            .put_script(by(ANNA), Some("a"), "a", &StoredScriptOwned { revision: 5, ..script(1, "changed") })
            .expect("changed");
        // it has the name of another one, which is gone
        tapes.delete_script(by(ANNA), "c").expect("deleted");
        tapes.put_script(by(ANNA), Some("b"), "c", &script(2, "b")).expect("renamed");
        tapes.put_script(by(ANNA), None, "own", &script(5, "own")).expect("put");
        let before = texts(&tapes);
        assert!(!tapes.has_scripts(&given));

        tapes.restore_scripts(by(ANNA), &given).expect("put back");
        assert!(tapes.has_scripts(&given));
        assert_eq!(texts(&tapes), [pair("a", "a"), pair("b", "b"), pair("c", "c"), pair("own", "own")]);
        let first = tapes.scripts().scripts.into_iter().find(|had| had.value.id == 1).expect("it is there");
        assert_eq!(first.value.revision, 6, "whoever read the text before sees that it is another one");
        tapes.undo(by(ANNA)).expect("one step");
        assert_eq!(texts(&tapes), before);

        tapes.put_script(by(ANNA), None, "b", &script(4, "d")).expect("put");
        let refused = tapes.restore_scripts(by(ANNA), &given);
        assert!(
            matches!(refused, Err(ItemError::PathTaken)),
            "one of the person's own is not written over: {refused:?}"
        );
    }

    #[test]
    fn a_second_script_of_a_number_and_another_value_are_left_out() {
        let mut tapes = tapes();
        for (name, number) in [("a", 1), ("b", 1), ("c", KEEPER)] {
            tapes.put_script(by(ANNA), None, name, &script(number, "x")).expect("put");
        }
        let long = "n".repeat(SCRIPT_NAME_MAX + 1);
        tapes.put_script(by(ANNA), None, &long, &script(2, "x")).expect("the project takes the path");
        let odd = PathValueOwned {
            content: PathContentOwned::Typed(TypedItemOwned {
                ty: sw_items::type_ref_owned(STORED_SCRIPT_PATH),
                value: vec![0xff; 40],
            }),
            runs: Vec::new(),
            blobs: Vec::new(),
        };
        let odd = PathEditOwned::Put(PutPathOwned { path: path_of("d"), value: odd, moved_from: None });
        tapes.bring_in(by(ANNA), &[], Some(odd)).expect("put");
        let found = tapes.scripts();
        assert_eq!(texts(&tapes), [pair("a", "x")], "the first one of the number");
        let left_out = [
            (path_of("b"), LeftOut::SameNumber),
            (path_of("c"), LeftOut::SameNumber),
            (path_of("d"), LeftOut::Unreadable),
            (path_of(&long), LeftOut::LongName),
        ];
        assert_eq!(found.left_out, left_out);
    }

    #[test]
    fn what_is_no_script_is_not_changed() {
        let mut tapes = tapes();
        for refused in [
            tapes.put_script(by(ANNA), Some("a"), "a", &script(1, "a")),
            tapes.delete_script(by(ANNA), "a"),
        ] {
            assert!(matches!(refused, Err(ItemError::Lookup(_))), "refused: {refused:?}");
        }
    }
}
