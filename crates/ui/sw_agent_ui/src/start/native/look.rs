//! The look at the other PC that the person picked, off the UI's thread (AI-32): one at a time, once while the app runs.

use super::super::StartPage;
use super::super::looked::Look;
use super::super::shared::{begin_look, end_look};
use super::{env, read, remote};
use sw_across::Across;
use sw_agent::{Agents, LookError};
use sw_commands::Commands;
use sw_panels::Api;
use ve_basics::calls::im_promise::Promise;

/// A look that runs. However it ends, the windows hear of it, and the next one may begin.
struct Looking {
    across: Across,
    host: String,
    found: Option<Look>,
}

impl Drop for Looking {
    fn drop(&mut self) {
        let found = self.found.take().unwrap_or_else(|| Look::Unknown("the look was broken off".to_owned()));
        end_look(&self.across, &self.host, found);
    }
}

/// Which programs the PC `host` has. It blocks.
fn look(agents: &Agents, host: &str) -> Look {
    let (here, _said_on_the_page) = read(agents.host().kept_in.as_deref());
    let env = env();
    let found = remote::ssh(&here, env).map(|ssh| sw_agent::look_there(&ssh, host, env));
    match found {
        Ok(Ok(programs)) => Look::Has(programs),
        Ok(Err(LookError::NoLogin)) => Look::Asks,
        Ok(Err(why)) => Look::Unknown(why.to_string()),
        Err(why) => Look::Unknown(why),
    }
}

impl StartPage {
    /// Looks at the PC the person picked, unless that was done or another look runs: its end draws the window again.
    pub(crate) fn look_there(&mut self, (commands, api, ctx): (&Commands, &Api, &egui::Context)) {
        // the answer is held for all windows; here is only what ran it
        let _over = self.jobs.there.as_mut().and_then(Promise::take);
        let Some(pc) = self.picks.pc.as_ref().filter(|_| self.is_known && self.blind().is_none()) else {
            return;
        };
        if !begin_look(ctx, &pc.host) {
            return;
        }
        let mut looking = Looking { across: Across::of(ctx), host: pc.host.clone(), found: None };
        let commands = commands.clone();
        self.jobs.there = Some(sw_panels::spawn(api, "agents.look_there", move |_caller| async move {
            let agents = commands.agents().clone();
            let work = move || looking.found = Some(look(&agents, &looking.host));
            commands.blocking("sw-agent-look-there", work).await?;
            Ok(())
        }));
    }
}
