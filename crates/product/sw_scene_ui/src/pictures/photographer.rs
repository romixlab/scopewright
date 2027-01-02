//! The session's side of the pictures: each `picture` command becomes an ask that the app answers in its next frames.

use super::{ASKS_MAX, Answer, Order, Shared, SvgTaken, Taken};
use futures_channel::oneshot;
use std::sync::{Mutex, Weak};
use sw_api::sw_picture_api::PictureError;
use sw_commands::{Photographer, TileSeen, Wanted};
use wire_weaver::call::BoxFuture;

/// Puts `wanted`, whose picture goes to `answer`, among the pictures of `shared` and wakes `ctx` for it.
pub(super) fn order(shared: &Mutex<Shared>, ctx: &egui::Context, (wanted, answer): (Order, Answer)) {
    let refused = match shared.lock() {
        Ok(mut shared) if shared.wanted.len() < ASKS_MAX => {
            shared.wanted.push((wanted, answer));
            None
        }
        Ok(_) | Err(_) => Some(answer),
    };
    if let Some(answer) = refused {
        answer.refuse(PictureError::Busy);
    }
    ctx.request_repaint();
}

/// The session's side: the `picture` commands reach the app's windows through it.
pub(super) struct AppPhotographer {
    pub(super) shared: Weak<Mutex<Shared>>,
    pub(super) ctx: egui::Context,
}

impl AppPhotographer {
    /// Orders the picture that is `wanted`, its answer sent as `of` says.
    fn ordered<W: Send + 'static>(
        &self,
        wanted: Wanted,
        of: impl FnOnce(oneshot::Sender<Result<W, PictureError>>) -> Answer,
    ) -> BoxFuture<'static, Result<W, PictureError>> {
        let answered = self.shared.upgrade().map(|shared| {
            let (answer, answered) = oneshot::channel();
            order(&shared, &self.ctx, (Order::Of(wanted), of(answer)));
            answered
        });
        Box::pin(async move {
            match answered {
                // the app went away with the ask
                Some(answered) => answered.await.unwrap_or(Err(PictureError::Late)),
                None => Err(PictureError::Late),
            }
        })
    }
}

impl Photographer for AppPhotographer {
    fn tiles(&self) -> BoxFuture<'static, Option<Vec<TileSeen>>> {
        let (answer, answered) = oneshot::channel();
        if let Some(shared) = self.shared.upgrade()
            && let Ok(mut shared) = shared.lock()
            && shared.listed.len() < ASKS_MAX
        {
            shared.listed.push(answer);
        }
        self.ctx.request_repaint();
        Box::pin(async move { answered.await.ok().flatten() })
    }

    fn photograph(&self, wanted: Wanted) -> BoxFuture<'static, Taken> {
        self.ordered(wanted, Answer::Picture)
    }

    fn draw(&self, wanted: Wanted) -> BoxFuture<'static, SvgTaken> {
        self.ordered(wanted, Answer::Svg)
    }
}
