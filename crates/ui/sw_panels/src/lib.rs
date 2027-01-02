//! What every panel shares: the session's commands, handed to each widget through its context, the window the widget
//! is in ([Home]), and what all windows show alike ([sw_across::Across]).
//!
//! The app builds the widgets' shared context with [context]; a widget of any `_ui` crate takes what it needs in
//! `Widget::init` with [Home::of], [api], [asking] and [commands]. A panel calls the command API through [Api], the
//! promise client: each call runs on the session runtime, never in a frame, passes the gate on its window's
//! connection and fails with [Failed] (PLAT-53); it may read track data from [Commands::captures]. A panel's feed
//! starts its reads and commands from its frames and takes their answers: on a timer with `ve_basics::calls::Feed`,
//! or as the session's change feed tells of changes with [following]. [show] draws a panel in its widget. [WidgetKind] names a widget a layout
//! opens on a source, such as a device's view. [Opener] hands
//! the app each widget the layout gained. What a widget gives the window's Inspector to show goes through [inspected]. A
//! panel that shows what a camera sees tells where through [preview]. What the panels of
//! a device share on top of this is in `sw_device_panels`, a field dragged by its name in `sw_fields_ui`, and the way to a
//! terminal in `sw_terminal_ask`.

pub mod carry;
pub mod clock;
#[cfg(not(target_arch = "wasm32"))]
pub mod dialog;
pub mod every;
pub mod inspected;
pub mod notice;
pub mod pictured;
pub mod preview;
pub mod puck;
pub mod tile;

mod changes;
mod closed;
mod closing;
mod failed;
mod home;
mod kinds;
mod lanes;
mod made;
mod opener;
mod panel;
mod project_file;
mod started;
mod still;
mod take_layout;
mod typing;
mod unknown;
mod whole;

use egui_wgpu::RenderState;
use std::future::Future;
use sw_api::Caller;
use sw_commands::Commands;
use ve_basics::calls::im_promise::{Promise, Runtime, Spec};
use ve_widget::context::Context;

pub use changes::{Changes, window_time};
pub use closed::{closed_project, outlived_project};
pub use closing::{Closing, ask_to_close, take_closing};
pub use failed::Failed;
pub use home::Home;
pub use kinds::{
    DEVICE_API, TraitName, WidgetKind, bus_source, device_source, open_widget, project_path, views_of, views_of_crate, widget_kind,
    widget_kinds,
};
pub use lanes::{LaneHost, LaneLooks};
pub use made::{MadePanel, take_made, tell_made};
pub use opener::{Finder, Opened, Opener};
pub use panel::{change_feed, failed_read, following, outcome, show, work};
pub use project_file::{put_file, read_file};
pub use started::Started;
pub use still::image_of;
pub use take_layout::{NEW_TRACKS, SAME_TRACKS, TRACK_EACH, TRACKS, take_layout_summary};
pub use typing::put_cursor;
pub use unknown::unknown_parts;
pub use whole::{approve, no_always, no_grant, not_whole, project_of, refusal_only, shown, shown_name, whole};

/// For what submits a [WidgetKind] by a macro of another crate.
#[doc(hidden)]
pub use inventory;

/// The command API a panel calls: `sw_commands`' root behind its gate, on the connection of the panel's window, its
/// calls promises on the session runtime.
pub type Api = sw_api::ScopewrightPromises;

/// What the context holds.
struct Shared {
    commands: Commands,
    runtime: Runtime,
    ctx: egui::Context,
    render_state: Option<RenderState>,
}

/// The shared context of a shell's widgets, holding the session's `commands`, the `runtime` their calls run on, the
/// egui `ctx` of the shell's window and its wgpu `render_state`, when it draws through wgpu. Tiles of the shell in
/// other windows have the same context, so what belongs to a window comes from the widget's [Home].
pub fn context(commands: Commands, runtime: Runtime, (ctx, render_state): (egui::Context, Option<RenderState>)) -> Context {
    Context::new(Box::new(Shared { commands, runtime, ctx, render_state }))
}

/// Runs the calls `make` builds on a caller of `api`'s root, in `api`'s context, as one promise on `api`'s runtime, as
/// `spec` says: a panel's read of several calls, or a command of its model. `make` builds them again for each try.
pub fn run<T, M, F>(api: &Api, spec: Spec<Failed>, mut make: M) -> Promise<T, Failed>
where
    T: Send + 'static,
    M: FnMut(Caller) -> F + Send + 'static,
    F: Future<Output = Result<T, Failed>> + Send + 'static,
{
    api.run(spec, move |root, cx| make(Caller::in_context(root, cx)))
}

/// Runs the command `command` makes on a caller of `api`'s root, in `api`'s context, once, on `api`'s runtime: a
/// command whose arguments are taken, not copied, so neither a failure nor Retry runs it again.
pub fn spawn<T, F>(api: &Api, name: &'static str, command: impl FnOnce(Caller) -> F) -> Promise<T, Failed>
where
    T: Send + 'static,
    F: Future<Output = Result<T, Failed>> + Send + 'static,
{
    Promise::spawn(api.runtime(), name, command(caller(api)))
}

/// `call` as the call of a promise that never fails: for a call that says its failures in its answer.
///
/// # Errors
///
/// Never.
pub async fn answered<T>(call: impl Future<Output = T>) -> Result<T, Failed> {
    Ok(call.await)
}

/// A caller of `api`'s root in `api`'s context, for calls a promise of `api`'s runtime makes.
pub fn caller(api: &Api) -> Caller {
    Caller::in_context(std::sync::Arc::clone(api.inner()), *api.context())
}

/// The command API for a panel in the widgets' context `cx`, on the connection of the session's commands; its answers
/// wake the window the panel's widget is in, `home`.
///
/// `None` when `cx` was not made by [context], or while something writes it.
pub fn api(cx: &Context, home: &Home) -> Option<Api> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>()
        .map(|shared| shared.commands.caller().promises(shared.runtime.with_wake(home.wake())))
}

/// The session's commands in the widgets' context `cx`.
///
/// `None` when `cx` was not made by [context], or while something writes it.
pub fn commands(cx: &Context) -> Option<Commands> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>().map(|shared| shared.commands.clone())
}

/// The window of the shell that made the widgets' context `cx`, and how it draws: where a widget is until it moves.
fn window_of(cx: &Context) -> Option<(egui::Context, Option<RenderState>)> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>().map(|shared| (shared.ctx.clone(), shared.render_state.clone()))
}

/// What the calls of the widgets in the context `cx` run on.
fn runtime_of(cx: &Context) -> Option<Runtime> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Shared>().map(|shared| shared.runtime.clone())
}

/// A panel's command API on a caller of its own that asks the person's questions where the panel shows them
/// (DEV-27): the person's calls on it that the policy asks about wait for their answer. It leaves when dropped,
/// withdrawing what waits.
pub struct Asking {
    api: Api,
    held: sw_commands::Asking,
}

impl Asking {
    /// A caller of `commands`' person that asks its own questions, its calls promises on `runtime`.
    ///
    /// # Errors
    ///
    /// [sw_commands::AskingError] when too many are open, or `commands`' caller is no person.
    pub fn of(commands: &Commands, runtime: Runtime) -> Result<Self, sw_commands::AskingError> {
        Ok(Self::on(commands.asking()?, runtime))
    }

    /// The API on the caller `held`, its calls promises on `runtime`: as [Self::of], for one that leaves some effects
    /// unasked.
    pub fn on(held: sw_commands::Asking, runtime: Runtime) -> Self {
        Self { api: held.caller().promises(runtime), held }
    }

    /// Has the next calls go to the project that the window of `commands` shows now: the caller began in the one it showed
    /// then.
    pub fn follow(&self, commands: &Commands) {
        self.held.follow(commands);
    }

    /// The command API on this caller.
    pub fn api(&self) -> &Api {
        &self.api
    }
}

impl std::fmt::Debug for Asking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Asking").field("held", &self.held).finish_non_exhaustive()
    }
}

/// A caller of the person in the widgets' context `cx` that asks its own questions, for a panel that shows them, its
/// widget in the window `home`.
///
/// `None` when `cx` was not made by [context], or while something writes it.
///
/// # Errors
///
/// [sw_commands::AskingError] when too many are open, or the context's caller is no person.
pub fn asking(cx: &Context, home: &Home) -> Option<Result<Asking, sw_commands::AskingError>> {
    let user = cx.user.try_read().ok()?;
    let shared = user.downcast_ref::<Shared>()?;
    Some(Asking::of(&shared.commands, shared.runtime.with_wake(home.wake())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_session_host::{Clock as _, SystemClock, Threads};
    use ve_basics::calls::im_promise::{self, Wake};

    #[test]
    fn a_widget_takes_the_commands_the_app_put_in_its_context() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let made = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        let (runtime, _manual) = Runtime::manual(Wake::None, im_promise::Settings::default());
        let shared = context(made.clone(), runtime.clone(), (egui::Context::default(), None));
        let taken = commands(&shared).expect("the commands");
        assert!(Arc::ptr_eq(taken.actors(), made.actors()), "the same session, not a copy");
        let home = Home::of(&shared);
        assert!(api(&shared, &home).is_some(), "the panels' client");
        assert!(home.ctx().is_some(), "a widget starts in the window of its shell");
        assert!(home.render_state().is_none(), "a window without wgpu has none");
        assert!(commands(&Context::new(Box::new(()))).is_none(), "another context holds none");
        assert!(api(&Context::new(Box::new(())), &home).is_none(), "another context gives no client");
    }
}
