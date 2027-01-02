//! What the person agreed that play starts (SCR-13), kept on this PC and never in a project, so no project brings its own
//! agreement.

// TODO(SCR-13): hold the scripts that came with a project until the person agrees.

use super::texts::{self, List, Place};
use super::{Reply, ScriptHost, ScriptsArea};
use sw_script_api::ScriptId;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// Whether the person agreed to `part` of the project of `session`: an entry with what its script is and does.
    pub fn has_agreed(&self, session: &H::Session, part: &str) -> bool {
        let place = Place::of(session);
        let texts = locked(&self.host.scripting().texts);
        place.names().any(|project| texts.agreed.holds(&named(project, part)))
    }

    /// Remembers that the person agreed to `parts` of the project of `session`. Without a file that holds until the
    /// project closes.
    pub async fn agree_to(&self, session: &H::Session, parts: &[String]) {
        let place = Place::of(session);
        {
            let mut texts = locked(&self.host.scripting().texts);
            for project in place.names() {
                parts.iter().for_each(|part| texts.agreed.add(&named(project, part)));
            }
        }
        let kept: Vec<String> = place.file.iter().flat_map(|file| parts.iter().map(|part| named(file, part))).collect();
        texts::remember(&**self.host, List::Agreed, &kept).await;
    }

    /// Notes that the person looked at what `scripts` of the caller's session do and lets them run: their texts are known on
    /// this PC from now on.
    ///
    /// # Errors
    ///
    /// The project closed, or this app runs no scripts.
    pub async fn let_run(&self, cx: &CallContext, scripts: &[ScriptId]) -> Reply<()> {
        let session = self.here(cx).await?;
        let read = |script: &ScriptId| self.text(&session, *script).map(|read| read.text.text.into_inner()).ok();
        let known: Vec<String> = scripts.iter().filter_map(read).collect();
        texts::remember(&**self.host, List::Known, &known).await;
        Ok(())
    }
}

fn named(project: &str, part: &str) -> String {
    format!("{project}\0{part}")
}
