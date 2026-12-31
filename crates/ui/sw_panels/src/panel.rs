//! A panel's feed that follows the session, and the frame of a panel in its widget.

use crate::changes::{self, Changes};
use crate::{Api, Failed, Home};
use egui::{Context, Ui};
use sw_api::sw_session_api::ChangeKind;
use ve_basics::calls::{Feed, Trigger};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_si::Millis;

/// A feed of reads and commands that reads in the first frame, then when the session of `api` changed in a way
/// `shows` is true for.
pub fn following<T>(api: Api, shows: fn(&ChangeKind) -> bool) -> Feed<T, Failed, Changes> {
    Feed::with_trigger(change_feed(api, shows))
}

/// The change feed of the session of `api`, for a widget that reads the session itself in each frame: it wakes the
/// widget's window for a change `shows` is true for.
pub fn change_feed(api: Api, shows: fn(&ChangeKind) -> bool) -> Changes {
    Changes::new(changes::opener(api), shows)
}

/// Why the last read of `feed` failed, once its tries are spent, with the next read due `again` from now at the
/// latest; `None` while it did not fail. Call it after each poll: a panel keeps the text until a read succeeds.
pub fn failed_read<T, G: Trigger>(feed: &mut Feed<T, Failed, G>, ctx: &Context, again: Millis<u32>) -> Option<String> {
    let failure = feed.read_failure()?.to_string();
    feed.read_within(ctx, again.into());
    Some(failure)
}

/// The line under a panel's controls: what its last request came to, `last`, done in muted text or why it failed as a
/// notice; nothing before the first.
pub fn outcome(ui: &mut Ui, last: Option<&Result<String, String>>) {
    match last {
        Some(Ok(done)) => {
            Tip::new("Last request").text("What the last request came to").show(ui.muted_label(done.as_str()));
        }
        Some(Err(why)) => {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
        None => {}
    }
}

/// What a widget's `panel` does outside its frame, by `logic`, in the window `home`; nothing without a panel or a window.
pub fn work<P>(panel: Option<&mut P>, home: &Home, logic: impl FnOnce(&mut P, &Context)) {
    if let Some((panel, ctx)) = panel.zip(home.ctx()) {
        logic(panel, &ctx);
    }
}

/// A frame of a widget's `panel`, drawn by `draw`; without one, the reason: the widget's context holds no session.
pub fn show<P>(panel: Option<&mut P>, ui: &mut Ui, draw: impl FnOnce(&mut P, &mut Ui)) {
    match panel {
        Some(panel) => draw(panel, ui),
        None => {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this panel no command API.");
        }
    }
}
