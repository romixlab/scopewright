//! The scripts of a project as its user items (SCR-1): `sw_items::project_script`, one item per script.
//!
//! A script is put, changed and deleted as an entry of whoever does it, as a comment is (`crate::items`). So its actor
//! undoes it, the project has unsaved changes at once, and a save seals it.
//!
//! No number is given twice in a project. Each item says the greatest number given when it was put, but an item goes
//! when its script is removed or its making is undone. So [Tapes::keep_script_number] first keeps each new number in one
//! item of the app's own, which has the number 0 and no text.
//!
//! A project may come from anyone. [Tapes::scripts] leaves out what it cannot take, says why, and never changes it.

use crate::item::put_payload;
use crate::items::{Editor, ItemError, Placed, is_note};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use std::collections::BTreeSet;
use sw_api_types::eventfull_core::{
    CallOwned, DeleteItem, EditItemsOwned, EntryRef, ItemEditOwned, NewItemOwned, ProjectModel, PutItemsOwned, TypedItemOwned,
    UserItemOwned,
};
use sw_api_types::{ActorId, DataRoot, LookupError};
use sw_items::ITEMS_CRATE;
use sw_items::project_script::{PROJECT_SCRIPT_PATH, ProjectScriptOwned, ScriptPurpose};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

/// Most scripts read from a project; the others stay in it, unread.
const PROJECT_SCRIPTS_MAX: usize = 128;

/// The number of the app's item that keeps the greatest number given. No script has it.
const KEEPER: u32 = 0;

/// A script of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredScript {
    /// Its item.
    pub item: EntryRef,
    /// What the item holds.
    pub script: ProjectScriptOwned,
    /// Who made the entry it is as of.
    pub changed_by: Option<ActorId>,
}

/// Why an item is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    /// It does not decode: it is damaged, its text is too long, or a later version wrote it.
    Unreadable,
    /// An item before it has its number, or it has the app's own.
    SameNumber,
    /// The project has `PROJECT_SCRIPTS_MAX` before it.
    TooMany,
}

impl core::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "it cannot be read",
            Self::SameNumber => "another script has its number",
            Self::TooMany => "the project has too many scripts",
        })
    }
}

/// The scripts a project holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredScripts {
    /// The scripts, in the order their items were made; each number once.
    pub scripts: Vec<StoredScript>,
    /// The greatest number given that an item says.
    pub given: u32,
    /// The items left out, which stay in the project as they are.
    pub left_out: Vec<(EntryRef, LeftOut)>,
}

impl Tapes {
    /// Whether the project holds a comment, a marker or a script.
    pub fn has_items(&self) -> bool {
        self.captures()
            .store()
            .project()
            .user_items()
            .iter()
            .any(|(item, _)| is_note(&item.payload) || is_script(item))
    }

    /// Whether the project holds what a person would miss: a tape, a comment, a marker, a script, or anything at a path.
    pub fn holds_something(&self) -> bool {
        let store = self.captures().store();
        let one = ww_si::Count::new(1);
        let has_path = || DataRoot::ALL.iter().any(|root| !store.paths_below(root.prefix(), None, one).paths.is_empty());
        !self.list().is_empty() || self.has_items() || has_path()
    }

    /// How many entries the project took since it was opened: while it is the same, [Self::scripts] is too.
    pub fn project_version(&self) -> u64 {
        self.captures().store().project().version()
    }

    /// The scripts of the project, at most `PROJECT_SCRIPTS_MAX`.
    pub fn scripts(&self) -> StoredScripts {
        let project = self.captures().store().project();
        let mut found = StoredScripts::default();
        let mut numbers = BTreeSet::new();
        for (item, version) in project.user_items().into_iter().filter(|(item, _)| is_script(item)) {
            let Some(script) = read(&item) else {
                found.left_out.push((item.id, LeftOut::Unreadable));
                continue;
            };
            found.given = found.given.max(script.given).max(script.id);
            if is_keeper(&script) {
                continue;
            }
            if script.id == KEEPER || !numbers.insert(script.id) {
                found.left_out.push((item.id, LeftOut::SameNumber));
            } else if found.scripts.len() >= PROJECT_SCRIPTS_MAX {
                found.left_out.push((item.id, LeftOut::TooMany));
            } else {
                let changed_by = project.actor_of(version);
                found.scripts.push(StoredScript { item: item.id, script, changed_by });
            }
        }
        found
    }

    /// Puts `script` as an entry of `by`: in place of what the item `had` holds, or as a new item.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `had` is no script of the project, [ItemError::Encode] and [ItemError::Store] when the
    /// project refuses it.
    pub fn put_script(&mut self, by: Editor<'_>, had: Option<EntryRef>, script: &ProjectScriptOwned) -> Result<Placed, ItemError> {
        let payload = payload(script).map_err(ItemError::Encode)?;
        let entry = self.edit(by, |model, at| {
            let Some(id) = had else {
                let item = crate::item::item(at.item_id(0).ok_or(ItemError::ItemIds)?, payload);
                return Ok(CallOwned::PutItems(PutItemsOwned { items: vec![NewItemOwned { item, credit: None }] }));
            };
            let changed = UserItemOwned { payload, ..held(model, id)?.clone() };
            Ok(CallOwned::EditItems(EditItemsOwned { edits: vec![ItemEditOwned::Put(changed)] }))
        })?;
        let item = had.or_else(|| entry.item_id(0)).ok_or(ItemError::ItemIds)?;
        Ok(Placed { item, entry })
    }

    /// Deletes the script `item` as an entry of `by`.
    ///
    /// # Errors
    ///
    /// [ItemError::Lookup] when `item` is no script of the project, [ItemError::Store] when the project refuses.
    pub fn delete_script(&mut self, by: Editor<'_>, item: EntryRef) -> Result<EntryRef, ItemError> {
        self.edit(by, |model, _| {
            held(model, item)?;
            Ok(CallOwned::EditItems(EditItemsOwned { edits: vec![ItemEditOwned::Delete(DeleteItem { id: item })] }))
        })
    }

    /// Keeps in the project that `given` is the greatest number given, before a script gets it. The entry is the app's
    /// own, so nobody's undo meets it and a number stays given when its script goes.
    ///
    /// # Errors
    ///
    /// [TapeError] when the project refuses the item.
    pub fn keep_script_number(&mut self, given: u32) -> Result<(), TapeError> {
        let items = self.captures().store().project().user_items();
        let mut scripts = items.iter().map(|(item, _)| item).filter(|item| is_script(item));
        let had = scripts.find_map(|item| read(item).filter(is_keeper).map(|script| (item.id, script.given)));
        if had.is_some_and(|(_, kept)| kept >= given) {
            return Ok(());
        }
        let keeper = ProjectScriptOwned {
            id: KEEPER,
            given,
            name: MaxLen::new(String::new()).expect("an empty name fits"),
            used_as: ScriptPurpose::Program,
            revision: 0,
            text: MaxLen::new(String::new()).expect("an empty text fits"),
        };
        put_payload(self.captures(), had.map(|(item, _)| item), payload(&keeper).map_err(TapeError::Encode)?)?;
        Ok(())
    }
}

/// Whether `item` is of the type of a script.
pub(crate) fn is_script(item: &UserItemOwned) -> bool {
    let ty = &item.payload.ty;
    ty.krate.crate_id == ITEMS_CRATE && ty.path == PROJECT_SCRIPT_PATH
}

/// Whether `script` is the app's own item, which holds no script. One with a text or a name came from elsewhere and is
/// never written over.
fn is_keeper(script: &ProjectScriptOwned) -> bool {
    script.id == KEEPER && script.name.is_empty() && script.text.is_empty()
}

/// The script `item` holds; `None` when this version cannot read it.
fn read(item: &UserItemOwned) -> Option<ProjectScriptOwned> {
    let script = ProjectScriptOwned::from_ww_bytes_owned(&item.payload.value).ok()?;
    (!matches!(script.used_as, ScriptPurpose::Unknown(_))).then_some(script)
}

/// The item `id` of `model`, when it is a script.
fn held(model: &ProjectModel, id: EntryRef) -> Result<&UserItemOwned, ItemError> {
    let item = model.state.items.get(&id).filter(|item| is_script(item));
    item.ok_or(ItemError::Lookup(LookupError::UnknownEntry))
}

/// `script` as the payload of its item.
fn payload(script: &ProjectScriptOwned) -> Result<TypedItemOwned, ww_api::shrink_wrap::Error> {
    let value = script.to_ww_bytes_owned()?;
    Ok(TypedItemOwned { ty: sw_items::type_ref_owned(PROJECT_SCRIPT_PATH), value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{at, clock, doer};
    use std::path::Path;
    use sw_capture::Captures;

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

    fn script(id: u32, text: &str) -> ProjectScriptOwned {
        ProjectScriptOwned {
            id,
            given: id,
            name: MaxLen::new(format!("script {id}")).expect("short"),
            used_as: ScriptPurpose::Program,
            revision: 1,
            text: MaxLen::new(text.to_owned()).expect("short"),
        }
    }

    /// Each script's number and text.
    fn texts(tapes: &Tapes) -> Vec<(u32, String)> {
        let scripts = tapes.scripts().scripts.into_iter();
        scripts.map(|stored| (stored.script.id, stored.script.text.as_str().to_owned())).collect()
    }

    /// Puts an item of a script's type that holds `value`, as another program would.
    fn put_bytes(tapes: &Tapes, value: Vec<u8>) -> EntryRef {
        let ty = sw_items::type_ref_owned(PROJECT_SCRIPT_PATH);
        put_payload(tapes.captures(), None, TypedItemOwned { ty, value }).expect("put")
    }

    #[test]
    fn a_script_reads_back_from_its_file() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let path = folder.path().join("bench.wwt");
        let mut tapes = on(&path, 1);
        let put = tapes.put_script(by(AGENT), None, &script(1, "print(1)")).expect("put");
        assert!(tapes.unstored(), "a new script is an unsaved change");
        drop(tapes);
        let stored = on(&path, 2).scripts();
        let expected = StoredScript {
            item: put.item,
            script: script(1, "print(1)"),
            changed_by: Some(AGENT),
        };
        assert_eq!(stored.scripts, [expected], "the same script, with who wrote it");
        assert_eq!(stored.given, 1, "and the number given");
    }

    #[test]
    fn each_actor_undoes_its_own_edit_of_a_script() {
        let mut tapes = tapes();
        let put = tapes.put_script(by(ANNA), None, &script(1, "a")).expect("put");
        tapes.put_script(by(ANNA), Some(put.item), &script(1, "b")).expect("changed");
        assert!(tapes.undo(by(AGENT)).is_err(), "the agent did nothing to undo");
        tapes.undo(by(ANNA)).expect("the change");
        assert_eq!(texts(&tapes), [(1, "a".to_owned())], "the text before the change");
        tapes.delete_script(by(ANNA), put.item).expect("deleted");
        assert!(texts(&tapes).is_empty(), "gone");
        tapes.undo(by(ANNA)).expect("the delete");
        assert_eq!(texts(&tapes), [(1, "a".to_owned())], "back, with its number");
    }

    #[test]
    fn a_number_stays_given_after_its_script_is_gone() {
        let mut tapes = tapes();
        for number in [1, 2] {
            tapes.keep_script_number(number).expect("kept");
            tapes.put_script(by(ANNA), None, &script(number, "a")).expect("put");
        }
        let version = tapes.project_version();
        tapes.keep_script_number(1).expect("kept already");
        assert_eq!(tapes.project_version(), version, "a smaller number is not written over a greater one");
        tapes.undo(by(ANNA)).expect("the app's own item is in nobody's way");
        assert_eq!(texts(&tapes), [(1, "a".to_owned())], "the making of the second one is undone");
        assert_eq!(tapes.scripts().given, 2, "its number stays given");
        let item = tapes.scripts().scripts[0].item;
        tapes.delete_script(by(ANNA), item).expect("deleted");
        assert_eq!((tapes.scripts().scripts.len(), tapes.scripts().given), (0, 2), "no script, and the number");
    }

    #[test]
    fn what_cannot_be_read_stays_and_stops_nothing() {
        let tapes = tapes();
        let odd = put_bytes(&tapes, vec![0xff; 40]);
        for number in 1..=200 {
            put_bytes(&tapes, script(number, "x").to_ww_bytes_owned().expect("it encodes"));
        }
        let twice = put_bytes(&tapes, script(7, "another").to_ww_bytes_owned().expect("it encodes"));
        let zeros = "\0".repeat(1000);
        put_bytes(&tapes, script(201, &zeros).to_ww_bytes_owned().expect("it encodes"));
        put_bytes(&tapes, vec![0; 64]);
        let items = tapes.captures().store().project().user_items().len();

        let found = tapes.scripts();
        assert_eq!(found.scripts.len(), PROJECT_SCRIPTS_MAX, "no more than the most are read");
        assert_eq!(found.given, 201, "a number of a script left out is given too");
        assert!(found.left_out.contains(&(odd, LeftOut::Unreadable)), "the damaged one is named");
        assert!(found.left_out.contains(&(twice, LeftOut::SameNumber)), "so is the second one of a number");
        assert_eq!(found.scripts[6].script.text.as_str(), "x", "the first one of the number is read");
        assert_eq!(tapes.captures().store().project().user_items().len(), items, "reading changes nothing");
    }

    #[test]
    fn a_script_under_the_apps_own_number_is_never_written_over() {
        let mut tapes = tapes();
        let odd = put_bytes(&tapes, script(KEEPER, "print(1)").to_ww_bytes_owned().expect("it encodes"));
        let held = |tapes: &Tapes| {
            let items = tapes.captures().store().project().user_items();
            items.iter().find(|(item, _)| item.id == odd).map(|(item, _)| item.payload.value.clone())
        };
        let before = held(&tapes);
        assert!(before.is_some(), "it is there");
        tapes.keep_script_number(5).expect("kept");
        assert_eq!(held(&tapes), before, "it stays as it is");
        let found = tapes.scripts();
        assert_eq!((found.scripts.len(), found.given), (0, 5), "the number is kept beside it");
        assert_eq!(found.left_out, [(odd, LeftOut::SameNumber)], "and it is told");
    }

    #[test]
    fn a_comment_is_no_script_to_change() {
        let mut tapes = tapes();
        let comment = tapes.comment(by(ANNA), &[], "a note", Vec::new()).expect("put");
        for refused in [
            tapes.put_script(by(ANNA), Some(comment.item), &script(1, "a")).map(drop),
            tapes.delete_script(by(ANNA), comment.item).map(drop),
        ] {
            assert!(matches!(refused, Err(ItemError::Lookup(_))), "refused: {refused:?}");
        }
    }
}
