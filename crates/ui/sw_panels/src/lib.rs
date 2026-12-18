//! What every panel shares: the session's commands and the wgpu render state, handed to each widget through its
//! context.
//!
//! The app builds the widgets' shared context with [context]; a widget of any `_ui` crate takes what it needs in
//! `Widget::init` with [commands] and [render_state]. A panel calls the command API through [Commands::caller], so
//! every call passes the gate on its window's connection; it may read track data from [Commands::captures]. A panel's feed runs its reads and
//! commands from its frames, without blocking: on a timer with `ve_basics::calls::Feed`, or as the session's change
//! feed tells of changes with [following]. [show] draws a panel in its widget. [WidgetKind] names a widget a layout
//! opens on a source, such as a device's view; [Opener] hands the app each widget the layout gained.

pub mod clock;

mod changes;
mod kinds;
mod opener;
mod panel;

use egui_wgpu::RenderState;
use sw_commands::Commands;
use ve_widget::context::Context;

pub use changes::Changes;
pub use kinds::{DEVICE_API, TraitName, WidgetKind, device_source, views_of, widget_kind, widget_kinds};
pub use opener::Opener;
pub use panel::{following, show};

/// The command API a panel calls: `sw_commands`' root behind its gate, on the connection of the panel's window.
pub type Api = sw_api::Caller;

/// What the context holds.
struct Shared {
    commands: Commands,
    render_state: Option<RenderState>,
}

/// The widgets' shared context, holding the session's `commands` and the window's wgpu `render_state`, when it
/// draws through wgpu.
pub fn context(commands: Commands, render_state: Option<RenderState>) -> Context {
    Context::new(Box::new(Shared { commands, render_state }))
}

/// The session's commands in the widgets' context `cx`.
///
/// `None` when `cx` was not made by [context], or while something writes it.
pub fn commands(cx: &Context) -> Option<Commands> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>().map(|shared| shared.commands.clone())
}

/// The window's wgpu render state in the widgets' context `cx`, for what draws on the GPU.
///
/// `None` when the window draws without wgpu, when `cx` was not made by [context], or while something writes it.
pub fn render_state(cx: &Context) -> Option<RenderState> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>().and_then(|shared| shared.render_state.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_commands::{Clock as _, SystemClock, Threads};

    #[test]
    fn a_widget_takes_the_commands_the_app_put_in_its_context() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let made = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let taken = commands(&context(made.clone(), None)).expect("the commands");
        assert!(Arc::ptr_eq(taken.actors(), made.actors()), "the same session, not a copy");
        assert!(commands(&Context::new(Box::new(()))).is_none(), "another context holds none");
        assert!(render_state(&context(made, None)).is_none(), "a window without wgpu has none");
    }
}
