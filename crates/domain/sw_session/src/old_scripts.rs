//! The scripts of a project of an older version (SCR-1): user items of the project, one per script.
//!
//! They are read here and never written: a project keeps them as they are, also when it is saved again. A script runs once
//! [Tapes::bring_in] put a copy at a path. The copy keeps the number, so an old script counts as brought in while a script at
//! a path has its number.
//!
//! One item stays in use, the app's own with the number 0 and no text: it keeps the greatest number given.

use crate::item::put_payload;
use crate::scripts::LeftOut;
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use std::collections::BTreeSet;
use sw_api_types::ActorId;
use sw_api_types::eventfull_core::{EntryRef, TypedItemOwned, UserItemOwned};
use sw_items::ITEMS_CRATE;
use sw_items::project_script::{PROJECT_SCRIPT_PATH, ProjectScriptOwned, ScriptPurpose};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

/// The number of the app's item that keeps the greatest number given. No script has it.
pub(crate) const KEEPER: u32 = 0;

/// A script that an item holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldScript {
    /// What the item holds.
    pub script: ProjectScriptOwned,
    /// Who made the entry it is as of.
    pub changed_by: Option<ActorId>,
}

/// What the items hold.
#[derive(Debug, Default)]
pub(crate) struct OldScripts {
    /// The scripts, in the order their items were made; each number once.
    pub(crate) scripts: Vec<OldScript>,
    /// The greatest number given that an item says.
    pub(crate) given: u32,
    /// The items left out.
    pub(crate) left_out: Vec<(String, LeftOut)>,
}

impl Tapes {
    /// The scripts the items hold, at most `room`, without those whose number is among `brought`.
    pub(crate) fn old_scripts(&self, brought: &BTreeSet<u32>, room: usize) -> OldScripts {
        let project = self.captures().store().project();
        let mut found = OldScripts::default();
        let mut numbers = BTreeSet::new();
        for (item, version) in project.user_items().into_iter().filter(|(item, _)| is_script(item)) {
            let mut leave_out = |why| found.left_out.push((named(item.id), why));
            let Some(script) = read(&item) else {
                leave_out(LeftOut::Unreadable);
                continue;
            };
            found.given = found.given.max(script.given).max(script.id);
            if is_keeper(&script) || brought.contains(&script.id) {
                continue;
            }
            if script.id == KEEPER || !numbers.insert(script.id) {
                leave_out(LeftOut::SameNumber);
            } else if found.scripts.len() >= room {
                leave_out(LeftOut::TooMany);
            } else {
                found.scripts.push(OldScript { script, changed_by: project.actor_of(version) });
            }
        }
        found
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

/// How a log names the item `id`.
fn named(id: EntryRef) -> String {
    match id {
        EntryRef::Project(at) => format!("item {}", at.ordinal),
        _ => "an item".to_owned(),
    }
}

/// Whether `item` is of the type of a script of an older version.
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

/// `script` as the payload of its item.
fn payload(script: &ProjectScriptOwned) -> Result<TypedItemOwned, ww_api::shrink_wrap::Error> {
    let value = script.to_ww_bytes_owned()?;
    Ok(TypedItemOwned { ty: sw_items::type_ref_owned(PROJECT_SCRIPT_PATH), value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::clock;
    use sw_capture::Captures;

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory(clock([7; 16])).expect("a store in memory"), [7; 16])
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

    /// Puts an item of a script's type that holds `value`, as the older version would.
    fn put_bytes(tapes: &Tapes, value: Vec<u8>) -> EntryRef {
        let ty = sw_items::type_ref_owned(PROJECT_SCRIPT_PATH);
        put_payload(tapes.captures(), None, TypedItemOwned { ty, value }).expect("put")
    }

    fn put(tapes: &Tapes, script: &ProjectScriptOwned) -> EntryRef {
        put_bytes(tapes, script.to_ww_bytes_owned().expect("it encodes"))
    }

    #[test]
    fn what_cannot_be_read_stays_and_stops_nothing() {
        const MOST: usize = 128;
        let tapes = tapes();
        let odd = put_bytes(&tapes, vec![0xff; 40]);
        for number in 1..=200 {
            put(&tapes, &script(number, "x"));
        }
        let twice = put(&tapes, &script(7, "another"));
        put(&tapes, &script(201, &"\0".repeat(1000)));
        put_bytes(&tapes, vec![0; 64]);
        let items = tapes.captures().store().project().user_items().len();

        let found = tapes.scripts();
        assert_eq!((found.scripts.len(), found.old.len()), (0, MOST), "no more than the most are read");
        assert_eq!(found.given, 201, "a number of a script left out is given too");
        assert!(found.left_out.contains(&(named(odd), LeftOut::Unreadable)), "the damaged one is named");
        assert!(found.left_out.contains(&(named(twice), LeftOut::SameNumber)), "so is the second one of a number");
        assert_eq!(found.old[6].script.text.as_str(), "x", "the first one of the number is read");
        assert_eq!(tapes.captures().store().project().user_items().len(), items, "reading changes nothing");
    }

    #[test]
    fn a_script_under_the_apps_own_number_is_never_written_over() {
        let mut tapes = tapes();
        let odd = put(&tapes, &script(KEEPER, "print(1)"));
        let held = |tapes: &Tapes| {
            let items = tapes.captures().store().project().user_items();
            items.iter().find(|(item, _)| item.id == odd).map(|(item, _)| item.payload.value.clone())
        };
        let before = held(&tapes);
        assert!(before.is_some(), "it is there");
        tapes.keep_script_number(5).expect("kept");
        assert_eq!(held(&tapes), before, "it stays as it is");
        let found = tapes.scripts();
        assert_eq!((found.old.len(), found.given), (0, 5), "the number is kept beside it");
        assert_eq!(found.left_out, [(named(odd), LeftOut::SameNumber)], "and it is told");
    }

    #[test]
    fn a_smaller_number_is_not_written_over_a_greater_one() {
        let mut tapes = tapes();
        tapes.keep_script_number(2).expect("kept");
        let version = tapes.project_version();
        tapes.keep_script_number(1).expect("kept already");
        assert_eq!(tapes.project_version(), version);
    }
}
