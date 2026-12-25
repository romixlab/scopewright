//! The line between the `reports` commands and the window: a command asks on a task of its own, the app answers at its
//! next frame.

use eframe::egui;
use futures_channel::oneshot;
use std::sync::{Arc, Mutex, Weak};
use sw_api::sw_report_api::ReportError;
use sw_commands::{ReportAnswer, ReportAsked, ReportDesk};
use wire_weaver::call::BoxFuture;

/// Most asks waiting for a frame.
const ASKS_MAX: usize = 8;

/// What a command gets back.
pub(super) type Answered = Result<ReportAnswer, ReportError>;

/// An ask with the place its answer goes to.
pub(super) struct Ask {
    pub(super) asked: ReportAsked,
    pub(super) answer: oneshot::Sender<Answered>,
}

/// The app's end.
pub(super) struct Inbox {
    asks: Arc<Mutex<Vec<Ask>>>,
}

/// The commands' end.
struct Desk {
    asks: Weak<Mutex<Vec<Ask>>>,
    ctx: egui::Context,
}

impl Inbox {
    /// The app's end, and the one for the session's commands, which wakes `ctx` at each ask.
    pub(super) fn new(ctx: &egui::Context) -> (Self, Arc<dyn ReportDesk>) {
        let asks = Arc::new(Mutex::new(Vec::new()));
        let desk = Desk { asks: Arc::downgrade(&asks), ctx: ctx.clone() };
        (Self { asks }, Arc::new(desk))
    }

    /// What was asked since the last frame.
    pub(super) fn take(&self) -> Vec<Ask> {
        self.asks.lock().map(|mut asks| std::mem::take(&mut *asks)).unwrap_or_default()
    }
}

impl ReportDesk for Desk {
    fn ask(&self, asked: ReportAsked) -> BoxFuture<'static, Answered> {
        let (answer, answered) = oneshot::channel();
        if let Some(asks) = self.asks.upgrade()
            && let Ok(mut asks) = asks.lock()
            && asks.len() < ASKS_MAX
        {
            asks.push(Ask { asked, answer });
        }
        self.ctx.request_repaint();
        // an ask that found no room, or an app that went away, dropped its answer
        Box::pin(async move { answered.await.unwrap_or(Err(ReportError::Busy)) })
    }
}
