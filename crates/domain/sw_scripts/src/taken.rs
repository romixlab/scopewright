//! Scripts taken into a project from outside: from what this PC keeps, or from another project (DATA-8).

use crate::texts::{self, Write};
use crate::{Reply, ScriptHost, ScriptsArea, invalid, names};
use sw_script::{Store, store};
use sw_script_api::{SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX, ScriptUse, TextChangeOwned};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// A script from outside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Its name.
    pub name: MaxLen<String, SCRIPT_NAME_MAX>,
    /// What it is for; where that is not known, what the script it replaces is for, and a program else.
    pub used_as: Option<ScriptUse>,
    /// Its text.
    pub text: MaxLen<String, SCRIPT_TEXT_MAX>,
}

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// Puts `scripts` into the project of the caller of `cx`, each in an entry of its own. With `replace` one takes the place of
    /// the script of its name, as an edit of it. They get no rights: a text that is not known on this PC waits, or shows what
    /// it does, as a script that came with a project.
    ///
    /// # Errors
    ///
    /// The first that is refused, with those before it in the project: as `scripts.create` and `scripts.edit`.
    pub async fn take_in(&self, cx: &CallContext, scripts: &[Taken], replace: bool) -> Reply<()> {
        let session = self.read(cx).await?;
        for script in scripts {
            names::check(&script.name).map_err(|why| invalid(0, &why))?;
        }
        for script in scripts {
            let used_as = script.used_as.unwrap_or(ScriptUse::Program);
            let purpose = store::purpose(used_as).ok_or_else(|| invalid(0, "this version does not know this use of a script"))?;
            let plan = |store: &Store| {
                let there = store.named(&script.name).filter(|_| replace);
                let Some((there, revision)) = there.and_then(|there| Some((there, store.revision_of(there)?))) else {
                    return store.created(script.name.clone(), purpose, script.text.clone()).map(Write::Taken);
                };
                let mut put = store.edited(there, revision, &TextChangeOwned::Whole(script.text.clone()))?;
                if script.used_as.is_some() {
                    put.value.used_as = purpose;
                }
                Ok(Write::Taken(put))
            };
            texts::change(&**self.host, cx, &session, plan)?;
        }
        Ok(())
    }
}
