//! What a panel does each frame before it draws: read the session when due, and take the answers of its commands.

use crate::Api;
use crate::calls::{self, Calls, Repaint};
use crate::changes::{self, Changes};
use crate::refresh::Refresh;
use egui::{Context, Ui};
use std::future::Future;
use std::sync::Arc;
use std::task::Waker;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use ve_theme::Tone;
use ww_si::Millis;

/// As many commands as fit wait for their answers already, so one more was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

/// Wakes `ctx` for a frame, for a call that is polled from the frames.
pub fn waker(ctx: &Context) -> Waker {
    Waker::from(Arc::new(Repaint(ctx.clone())))
}

/// What makes a panel's next read due.
enum Trigger {
    Timer(Refresh),
    Changes(Box<Changes>),
}

impl Trigger {
    fn start(&mut self, ctx: &Context) -> bool {
        match self {
            Self::Timer(refresh) => refresh.start(ctx),
            Self::Changes(changes) => changes.start(ctx),
        }
    }

    fn done(&mut self, ctx: &Context) {
        match self {
            Self::Timer(refresh) => refresh.done(),
            Self::Changes(changes) => changes.done(ctx),
        }
    }

    /// A command finished. What it changed comes over the change feed; a timer reads to find out.
    fn answered(&mut self, ctx: &Context) {
        match self {
            Self::Timer(refresh) => refresh.now(ctx),
            Self::Changes(_) => {}
        }
    }
}

/// A panel's reads and commands, run from its frames without blocking. Both give a `T`.
pub struct Feed<T> {
    trigger: Trigger,
    /// The read on its way, apart from the commands, so that they never keep one from starting.
    reading: Calls<T>,
    commands: Calls<T>,
}

impl<T> Feed<T> {
    /// A feed that reads each `period`, from the first frame on.
    pub fn new(period: Millis<u32>) -> Self {
        Self::on(Trigger::Timer(Refresh::new(period)))
    }

    /// A feed that reads in the first frame, then when the session of `api` changed in a way `shows` is true for.
    pub fn following(api: Api, shows: fn(&ChangeKind) -> bool) -> Self {
        Self::on(Trigger::Changes(Box::new(Changes::new(changes::opener(api), shows))))
    }

    fn on(trigger: Trigger) -> Self {
        Self { trigger, reading: Calls::default(), commands: Calls::default() }
    }

    /// Why the session's changes are not followed: they were refused, and the panel reads each second instead.
    pub fn refused(&self) -> Option<&str> {
        match &self.trigger {
            Trigger::Timer(_) => None,
            Trigger::Changes(changes) => changes.refused(),
        }
    }

    /// Has the next read start `after` from now at the latest, for what ends at a time without a change.
    pub fn read_within(&mut self, ctx: &Context, after: Duration) {
        match &mut self.trigger {
            Trigger::Timer(refresh) => refresh.within(ctx, after),
            Trigger::Changes(changes) => changes.read_within(ctx, after),
        }
    }

    /// Starts the read `read` makes when one is due, and returns what the finished reads and commands gave. A
    /// finished command has the next read start at once on a timer; a feed that follows the changes reads once they
    /// tell of one.
    pub fn poll<R>(&mut self, ctx: &Context, read: impl FnOnce() -> R) -> Vec<T>
    where
        R: Future<Output = T> + Send + 'static,
    {
        if self.trigger.start(ctx) && self.reading.start(read()).is_err() {
            self.trigger.done(ctx);
        }
        let mut done = self.reading.poll(ctx);
        if !done.is_empty() {
            self.trigger.done(ctx);
        }
        let answers = self.commands.poll(ctx);
        if !answers.is_empty() {
            self.trigger.answered(ctx);
        }
        done.extend(answers);
        done
    }

    /// Sends `command`.
    ///
    /// # Errors
    ///
    /// [Full] when too many commands wait already; this one is not sent.
    pub fn send(&mut self, command: impl Future<Output = T> + Send + 'static) -> Result<(), Full> {
        self.commands.start(command).map_err(|calls::Full| Full)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;

    /// What a frame at `at` seconds gives.
    fn frame(feed: &mut Feed<&'static str>, ctx: &Context, at: f64) -> Vec<&'static str> {
        let mut done = Vec::new();
        let input = egui::RawInput { time: Some(at), ..egui::RawInput::default() };
        let mut output = ctx.run_ui(input, |ui| done.extend(feed.poll(ui.ctx(), || ready("read"))));
        output.textures_delta.clear();
        done
    }

    #[test]
    fn a_finished_command_reads_again_before_the_period_is_over() {
        let ctx = Context::default();
        let mut feed = Feed::new(Millis::new(1_000));
        assert_eq!(frame(&mut feed, &ctx, 0.0), ["read"]);
        assert!(frame(&mut feed, &ctx, 0.1).is_empty(), "not due yet");
        feed.send(ready("answer")).expect("nothing waits");
        assert_eq!(frame(&mut feed, &ctx, 0.2), ["answer"]);
        assert_eq!(frame(&mut feed, &ctx, 0.3), ["read"]);
    }

    #[test]
    fn commands_that_wait_never_keep_a_read_from_starting() {
        let ctx = Context::default();
        let mut feed = Feed::new(Millis::new(1_000));
        for _ in 0..calls::CALLS_MAX {
            feed.send(std::future::pending()).expect("room for it");
        }
        assert_eq!(feed.send(ready("answer")), Err(Full));
        assert_eq!(frame(&mut feed, &ctx, 0.0), ["read"]);
    }
}
