//! The short notice the session's keeping and its recovery bar each put on the bottom bar, starting a feed's due
//! read, and sending a command of their own model through its feed without blocking (PLAT-8, PLAT-20).

use std::future::Future;
use sw_panels::Api;
use ve_basics::calls::{Feed, Trigger};
use ve_theme::Tone;

/// A short notice for the bottom bar's messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Its tone, said in the text too.
    pub tone: Tone,
    /// What happened.
    pub text: String,
}

/// Starts the read `read` makes of `api` when `feed`'s trigger says one is due, and returns what the finished
/// reads and commands gave. Call it once per frame, before drawing.
pub(crate) fn poll_feed<T, G: Trigger, F>(feed: &mut Feed<T, G>, ctx: &egui::Context, api: Api, read: impl FnOnce(Api) -> F) -> Vec<T>
where
    F: Future<Output = T> + Send + 'static,
{
    feed.poll(ctx, || read(api))
}

/// Sends `command` through `feed`, and gives whether it went; when too many commands wait it is not sent, and a
/// notice naming `what` is pushed to `notices` instead.
pub(crate) fn send_or_notice<T, G: Trigger>(
    feed: &mut Feed<T, G>,
    command: impl Future<Output = T> + Send + 'static,
    what: String,
    notices: &mut Vec<Notice>,
) -> bool {
    let sent = feed.send(command).is_ok();
    if !sent {
        notices.push(Notice {
            tone: Tone::Crit,
            text: format!("{what} was not sent: too many commands wait"),
        });
    }
    sent
}
