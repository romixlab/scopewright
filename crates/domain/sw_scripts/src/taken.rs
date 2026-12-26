//! Scripts taken into a project from outside: from what this PC keeps, or from another project (DATA-8); and those of an
//! older version brought to where they run (SCR-1).

use crate::texts::{self, Write};
use crate::{Reply, ScriptHost, ScriptedSession as _, ScriptsArea, invalid, names};
use sw_api_types::eventfull_core::PathEditOwned;
use sw_items::project_script::{ScriptPurpose, StoredScriptOwned};
use sw_script::{Store, store};
use sw_script_api::{SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX, ScriptRevision, ScriptUse, ScriptsError, TextChangeOwned};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Most bytes of the texts of an older version that one entry brings in: a project takes entries of 3 MiB. It is far more than
/// one script has.
const BROUGHT_IN_MAX: usize = 2 << 20;

/// What a script from outside takes the place of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    /// Whatever has its name.
    Any,
    /// This script alone; `None` for a name that is free.
    Only(Option<StoredScriptOwned>),
}

impl Over {
    /// Refuses the place of the script called `name` in `store` where it is another. One that is gone has the revision 0.
    fn check(&self, store: &Store, name: &str) -> Result<(), ScriptsError> {
        match self {
            Self::Only(over) if !store.holds(name, over.as_ref()) => {
                let now = store.named(name).and_then(|there| store.revision_of(there));
                Err(ScriptsError::Changed { now: now.unwrap_or(ScriptRevision(0)) })
            }
            _ => Ok(()),
        }
    }
}

/// A script from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Its name.
    pub name: MaxLen<String, SCRIPT_NAME_MAX>,
    /// What it is for; where that is not known, what the script it replaces is for, and a program else.
    pub used_as: Option<ScriptUse>,
    /// Its text.
    pub text: MaxLen<String, SCRIPT_TEXT_MAX>,
    /// What it takes the place of.
    pub over: Over,
}

impl Taken {
    /// Its change of `store`, for `purpose`; with `replace` in the place of the script of its name.
    fn planned(&self, store: &Store, purpose: ScriptPurpose, replace: bool) -> Result<Write, ScriptsError> {
        self.over.check(store, &self.name)?;
        let there = store.named(&self.name).filter(|_| replace);
        let Some((there, revision)) = there.and_then(|there| Some((there, store.revision_of(there)?))) else {
            return store.created(self.name.clone(), purpose, self.text.clone()).map(Write::Taken);
        };
        let mut put = store.edited(there, revision, &TextChangeOwned::Whole(self.text.clone()))?;
        if self.used_as.is_some() {
            put.value.used_as = purpose;
        }
        Ok(Write::Taken(put))
    }
}

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// Puts `scripts` into the project of the caller of `cx`, each in an entry of its own. With `replace` one takes the place of
    /// the script of its name, as an edit of it. They get no rights: a text that is not known on this PC waits, or shows what
    /// it does, as a script that came with a project.
    ///
    /// # Errors
    ///
    /// The first that is refused, with those before it in the project: as `scripts.create` and `scripts.edit`, and
    /// [ScriptsError::Changed] where another script has its name than [Taken::over] says.
    pub async fn take_in(&self, cx: &CallContext, scripts: &[Taken], replace: bool) -> Reply<()> {
        let session = self.read(cx).await?;
        for script in scripts {
            names::check(&script.name).map_err(|why| invalid(0, &why))?;
        }
        for script in scripts {
            let used_as = script.used_as.unwrap_or(ScriptUse::Program);
            let purpose = store::purpose(used_as).ok_or_else(|| invalid(0, "this version does not know this use of a script"))?;
            let plan = |store: &Store| script.planned(store, purpose, replace);
            texts::change(&**self.host, cx, &session, plan)?;
            texts::remember_far(&**self.host).await;
        }
        Ok(())
    }

    /// Puts scripts of an older version at their paths, and `beside` with them, in one entry of the caller of `cx`. They keep
    /// their numbers and get no rights: each waits, or shows what it does, as a script that came with a project. It answers
    /// how many it put: as many as one entry holds, the rest at the next call.
    ///
    /// # Errors
    ///
    /// Nothing is put then: what the project refused.
    pub async fn bring_in_old(&self, cx: &CallContext, beside: Option<PathEditOwned>) -> Reply<Count<Item, u32>> {
        let session = self.read(cx).await?;
        let plan = |store: &Store| {
            let mut left = BROUGHT_IN_MAX;
            let mut scripts = store.old();
            scripts.retain(|(_, script)| {
                left = left.saturating_sub(script.text.len());
                left > 0
            });
            Ok(Write::BringIn(scripts, beside.clone()))
        };
        if beside.is_none() && locked(&self.host.scripting().texts).read(session.id()).0.old().is_empty() {
            return Ok(Count::new(0));
        }
        let (write, _) = texts::change(&**self.host, cx, &session, plan)?;
        texts::remember_far(&**self.host).await;
        let Write::BringIn(scripts, _) = write else {
            return Err(Error::internal("scripts were to be brought in and something else was written").into());
        };
        Ok(Count::new(u32::try_from(scripts.len()).unwrap_or(u32::MAX)))
    }
}
