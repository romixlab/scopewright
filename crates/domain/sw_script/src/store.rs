//! The scripts of one project.

use crate::edit;
use crate::known::Known;
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::{ActorId, LimitError};
use sw_script_api::{
    NewScriptOwned, SCRIPT_NAME_MAX, SCRIPTS_MAX, ScriptId, ScriptInfoOwned, ScriptRevision, ScriptTextOwned, ScriptUse, ScriptsError,
    TextChangeOwned,
};
use ww_api::prelude::MaxLen;

/// A script of the project.
#[derive(Debug, Clone)]
struct Kept {
    name: MaxLen<String, SCRIPT_NAME_MAX>,
    used_as: ScriptUse,
    text: String,
    revision: ScriptRevision,
    changed_by: Option<ActorId>,
    /// The risky commands the person saw and ran it with.
    seen: BTreeSet<String>,
}

/// The scripts of one project.
#[derive(Debug, Default)]
pub struct Store {
    scripts: BTreeMap<ScriptId, Kept>,
    last: u32,
    known: Known,
}

impl Store {
    /// Whether it has no script.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }

    /// The scripts, by name.
    #[must_use]
    pub fn list(&self) -> MaxLen<Vec<ScriptInfoOwned>, SCRIPTS_MAX> {
        let mut all: Vec<_> = self.scripts.iter().map(|(id, kept)| self.info(*id, kept)).collect();
        all.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
        MaxLen::new(all).expect("no more than SCRIPTS_MAX are kept")
    }

    fn info(&self, script: ScriptId, kept: &Kept) -> ScriptInfoOwned {
        ScriptInfoOwned {
            script,
            name: kept.name.clone(),
            used_as: kept.used_as,
            revision: kept.revision,
            changed_by: kept.changed_by,
            waits: kept.used_as != ScriptUse::Program && !self.known.holds(&kept.text),
        }
    }

    fn kept(&self, script: ScriptId) -> Result<&Kept, ScriptsError> {
        self.scripts.get(&script).ok_or(ScriptsError::UnknownScript)
    }

    /// `script` with its text.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn get(&self, script: ScriptId) -> Result<ScriptTextOwned, ScriptsError> {
        let kept = self.kept(script)?;
        Ok(ScriptTextOwned {
            info: self.info(script, kept),
            text: MaxLen::new(kept.text.clone()).expect("a text is bounded as it is written"),
        })
    }

    /// Adds `new`, written by `actor`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::NameTaken], [ScriptsError::Limit] past [SCRIPTS_MAX].
    pub fn create(&mut self, new: NewScriptOwned, actor: ActorId) -> Result<ScriptId, ScriptsError> {
        if self.scripts.len() >= SCRIPTS_MAX {
            let max = u32::try_from(SCRIPTS_MAX).unwrap_or(u32::MAX);
            return Err(ScriptsError::Limit { limit: LimitError::TooMany { max } });
        }
        self.free(&new.name, None)?;
        self.known.add(&new.text);
        self.last += 1;
        let script = ScriptId(self.last);
        let kept = Kept {
            name: new.name,
            used_as: new.used_as,
            text: new.text.to_string(),
            revision: ScriptRevision(1),
            changed_by: Some(actor),
            seen: BTreeSet::new(),
        };
        self.scripts.insert(script, kept);
        Ok(script)
    }

    /// Refuses `name` when a script other than `except` has it.
    fn free(&self, name: &str, except: Option<ScriptId>) -> Result<(), ScriptsError> {
        let taken = self.scripts.iter().any(|(id, kept)| Some(*id) != except && kept.name.as_str() == name);
        if taken { Err(ScriptsError::NameTaken) } else { Ok(()) }
    }

    /// Changes the text of `script`, made by `actor` from the revision `base`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::Changed] when another edit came first, and those of [edit::changed].
    pub fn edit(
        &mut self,
        script: ScriptId,
        base: ScriptRevision,
        change: &TextChangeOwned,
        actor: ActorId,
    ) -> Result<ScriptRevision, ScriptsError> {
        let kept = self.scripts.get_mut(&script).ok_or(ScriptsError::UnknownScript)?;
        if kept.revision != base {
            return Err(ScriptsError::Changed { now: kept.revision });
        }
        kept.text = edit::changed(&kept.text, change)?;
        kept.revision = ScriptRevision(kept.revision.0.wrapping_add(1));
        kept.changed_by = Some(actor);
        self.known.add(&kept.text);
        Ok(kept.revision)
    }

    /// Calls `script` `name`.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript], [ScriptsError::NameTaken].
    pub fn rename(&mut self, script: ScriptId, name: MaxLen<String, SCRIPT_NAME_MAX>) -> Result<(), ScriptsError> {
        self.free(&name, Some(script))?;
        self.scripts.get_mut(&script).ok_or(ScriptsError::UnknownScript)?.name = name;
        Ok(())
    }

    /// Takes `script` out.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn remove(&mut self, script: ScriptId) -> Result<(), ScriptsError> {
        self.scripts.remove(&script).map(drop).ok_or(ScriptsError::UnknownScript)
    }

    /// Whether the person saw every risky command of `now` before and ran `script` with them.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript].
    pub fn saw(&self, script: ScriptId, now: &BTreeSet<String>) -> Result<bool, ScriptsError> {
        Ok(!crate::effects::grew(&self.kept(script)?.seen, now))
    }

    /// Notes that the person saw `now` and runs `script`.
    pub fn sees(&mut self, script: ScriptId, now: BTreeSet<String>) {
        if let Some(kept) = self.scripts.get_mut(&script) {
            self.known.add(&kept.text);
            kept.seen = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROMAN: ActorId = ActorId(1);

    fn new(name: &str, text: &str) -> NewScriptOwned {
        NewScriptOwned {
            name: MaxLen::new(name.to_owned()).expect("short"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(text.to_owned()).expect("short"),
        }
    }

    fn whole(text: &str) -> TextChangeOwned {
        TextChangeOwned::Whole(MaxLen::new(text.to_owned()).expect("short"))
    }

    #[test]
    fn an_edit_from_an_older_revision_is_refused() {
        let mut store = Store::default();
        let id = store.create(new("a", "1"), ROMAN).expect("it is added");
        let second = store.edit(id, ScriptRevision(1), &whole("2"), ROMAN).expect("the first edit");
        assert_eq!(store.edit(id, ScriptRevision(1), &whole("3"), ROMAN), Err(ScriptsError::Changed { now: second }));
        assert_eq!(store.get(id).expect("it is there").text.as_str(), "2");
    }

    #[test]
    fn two_scripts_never_share_a_name() {
        let mut store = Store::default();
        let id = store.create(new("a", ""), ROMAN).expect("it is added");
        assert_eq!(store.create(new("a", ""), ROMAN), Err(ScriptsError::NameTaken));
        let same = MaxLen::new("a".to_owned()).expect("short");
        assert_eq!(store.rename(id, same), Ok(()), "its own name is free to it");
    }

    #[test]
    fn a_list_that_grew_is_not_seen() {
        let mut store = Store::default();
        let id = store.create(new("a", ""), ROMAN).expect("it is added");
        let paths = |paths: &[&str]| paths.iter().map(|path| (*path).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(store.saw(id, &paths(&["x"])), Ok(false));
        store.sees(id, paths(&["x", "y"]));
        assert_eq!(store.saw(id, &paths(&["x"])), Ok(true), "a shorter list needs no new look");
        assert_eq!(store.saw(id, &paths(&["x", "z"])), Ok(false));
    }
}
