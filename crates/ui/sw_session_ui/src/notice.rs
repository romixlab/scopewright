//! The short notice the session's keeping and its recovery bar each put on the bottom bar, starting a feed's due
//! read, and sending a command of their own model through its feed without blocking (PLAT-8, PLAT-20).

use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::SessionId;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_basics::calls::{Feed, Trigger};
use ve_theme::Tone;

/// A short notice for the bottom bar's messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Its tone, said in the text too.
    pub tone: Tone,
    /// What happened.
    pub text: String,
    /// The action it offers, as its button's label and its id.
    pub offer: Option<(&'static str, &'static str)>,
    /// The session whose save failed: the message ends once a later save of it works.
    pub unsaved: Option<SessionId>,
}

impl Notice {
    /// A notice of `text` in `tone` that offers nothing. The text may hold names of files and projects: characters that
    /// do not show are written out.
    pub fn new(tone: Tone, text: String) -> Self {
        Self { tone, text: sw_panels::shown(&text), offer: None, unsaved: None }
    }

    /// The notice with a button `label` that runs the action `id`.
    pub(crate) fn offering(self, label: &'static str, id: &'static str) -> Self {
        Self { offer: Some((label, id)), ..self }
    }

    /// The notice as one of a save of `session` that failed, where that is known.
    pub(crate) fn of_save(self, session: Option<SessionId>) -> Self {
        Self { unsaved: session, ..self }
    }
}

/// Starts the read `read` makes on `api`, the read `name`, when `feed`'s trigger says one is due, and returns what
/// the finished reads and commands gave; a failed read's text goes to `read_error`, kept until a read succeeds. Call
/// it once per frame, before drawing.
pub(crate) fn poll_feed<T, G, M, F>(
    (feed, read_error): (&mut Feed<T, Failed, G>, &mut Option<String>),
    ctx: &egui::Context,
    api: &Api,
    name: &'static str,
    read: M,
) -> Vec<Result<T, Failure<Failed>>>
where
    T: Send + 'static,
    G: Trigger,
    M: FnMut(Caller) -> F + Send + 'static,
    F: Future<Output = Result<T, Failed>> + Send + 'static,
{
    let done = feed.poll(ctx, || sw_panels::run(api, Spec::read(name), read));
    if let Some(failure) = feed.read_failure() {
        *read_error = Some(failure.to_string());
    }
    done
}

/// Sends the command `name` that `command` makes on `api` through `feed`, and gives whether it went; when too many
/// commands wait it is not sent, and a notice naming `what` is pushed to `notices` instead.
pub(crate) fn send_or_notice<T, G, M, F>(
    feed: &mut Feed<T, Failed, G>,
    api: &Api,
    name: &'static str,
    command: M,
    what: String,
    notices: &mut Vec<Notice>,
) -> bool
where
    T: Send + 'static,
    G: Trigger,
    M: FnMut(Caller) -> F + Send + 'static,
    F: Future<Output = Result<T, Failed>> + Send + 'static,
{
    let sent = feed.send(|| sw_panels::run(api, Spec::command(name), command)).is_ok();
    if !sent {
        notices.push(Notice::new(Tone::Crit, format!("{what} was not sent: too many commands wait")));
    }
    sent
}

/// A command of a panel's own model, said in words for a notice.
pub(crate) trait What: Clone + Send + 'static {
    /// The command in words.
    fn what(&self) -> String;
}

/// [send_or_notice] for `command` of a model whose `send` makes its call, the command `name`.
pub(crate) fn send_command<T, G, C, F>(
    (feed, notices): (&mut Feed<T, Failed, G>, &mut Vec<Notice>),
    api: &Api,
    name: &'static str,
    command: C,
    send: fn(Caller, C) -> F,
) -> bool
where
    T: Send + 'static,
    G: Trigger,
    C: What,
    F: Future<Output = Result<T, Failed>> + Send + 'static,
{
    let what = command.what();
    send_or_notice(feed, api, name, move |api| send(api, command.clone()), what, notices)
}

/// A list of this crate read on a timer through a feed of its own, each answer taken by [Reads::finish].
pub(crate) trait Reads {
    /// What a read or command of the list gives.
    type Done: Send + 'static;
    /// The read's name in the calls log.
    const READ: &'static str;
    /// The feed, the text of the last failed read, and the API the read runs on.
    fn parts(&mut self) -> (&mut Feed<Self::Done, Failed>, &mut Option<String>, &Api);
    /// The read.
    fn read(api: Caller) -> impl Future<Output = Result<Self::Done, Failed>> + Send + 'static;
    /// Takes the answer of a finished read or command.
    fn finish(&mut self, done: Result<Self::Done, Failure<Failed>>);
}

/// Takes the answers of `list`'s finished reads and commands, and starts its read when one is due; never blocks.
pub(crate) fn poll_reads<R: Reads + 'static>(list: &mut R, ctx: &egui::Context) {
    let (feed, read_error, api) = list.parts();
    for done in poll_feed((feed, read_error), ctx, api, R::READ, R::read) {
        list.finish(done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_shows_every_character_of_a_name() {
        let notice = Notice::new(Tone::Good, "Opened the project a\nb\u{202e}".to_owned());
        assert_eq!(notice.text, r"Opened the project a\u{a}b\u{202e}");
        assert_eq!(Notice::new(Tone::Good, notice.text.clone()), notice, "what is written out stays so");
    }
}
