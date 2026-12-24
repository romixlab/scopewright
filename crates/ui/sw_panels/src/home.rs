//! The window a widget is in ([Home]): what wakes it, and its GPU.

use crate::across::{Across, Joined};
use egui_wgpu::RenderState;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use ve_basics::calls::im_promise::Wake;
use ve_widget::context::Context;

/// The window a widget is in now.
struct Seat {
    ctx: egui::Context,
    render_state: Option<RenderState>,
    joined: Joined,
}

/// The window a widget is in. The widget makes one in `Widget::init` ([Home::of]) and says in `Widget::moved` that it
/// arrived in another window ([Home::moved]). Every wake the widget hands out goes through it ([Home::wake]), so the
/// answer to a call made before the move wakes the window the widget is in now, and none keeps the context of another.
///
/// A clone is the same home.
#[derive(Clone, Default)]
pub struct Home(Arc<Mutex<Option<Seat>>>);

impl std::fmt::Debug for Home {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Home").field("in_a_window", &self.held().is_some()).finish()
    }
}

impl Home {
    /// The home of a widget made in the widgets' context `cx`: the window of the shell that made it, until it moves.
    /// Nowhere when `cx` was not made by [crate::context], or while something writes it.
    pub fn of(cx: &Context) -> Self {
        let home = Self::default();
        if let Some((ctx, render_state)) = crate::window_of(cx) {
            home.sit(&ctx, render_state);
        }
        home
    }

    /// The widget arrived in the window of `ctx`.
    pub fn moved(&self, ctx: &egui::Context) {
        self.sit(ctx, ve_native::render_state(ctx));
    }

    fn sit(&self, ctx: &egui::Context, render_state: Option<RenderState>) {
        // the widget shares with the new window what it shared with the last one
        let across = self.held().as_ref().map(|seat| seat.joined.across().clone());
        let joined = across.unwrap_or_else(|| Across::of(ctx)).join(ctx);
        let last = self.held().replace(Seat { ctx: ctx.clone(), render_state, joined });
        // the last window's context may go with it, without the lock
        drop(last);
    }

    /// The egui context of the window, for what a widget does outside its frame. Not to be kept: the widget may move.
    pub fn ctx(&self) -> Option<egui::Context> {
        self.held().as_ref().map(|seat| seat.ctx.clone())
    }

    /// The window's wgpu render state; `None` when it draws without wgpu.
    pub fn render_state(&self) -> Option<RenderState> {
        self.held().as_ref().and_then(|seat| seat.render_state.clone())
    }

    /// Asks for a frame of the window the widget is in.
    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx() {
            ctx.request_repaint();
        }
    }

    /// What wakes the window the widget is in when it is called.
    pub fn wake(&self) -> Wake {
        let home = self.clone();
        Wake::from_fn(move || home.repaint())
    }

    fn held(&self) -> MutexGuard<'_, Option<Seat>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
