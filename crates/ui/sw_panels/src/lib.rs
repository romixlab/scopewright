//! What every panel shares: the session's commands, handed to each widget through its context.
//!
//! The app builds the widgets' shared context with [context]; a widget of any `_ui` crate takes the commands in
//! `Widget::init` with [commands]. A panel calls the command API through [Commands::served], so every call passes
//! the gate; it may read track data from [Commands::captures].

use sw_commands::Commands;
use ve_widget::context::Context;

/// The widgets' shared context, holding the session's `commands`.
pub fn context(commands: Commands) -> Context {
    Context::new(Box::new(commands))
}

/// The session's commands in the widgets' context `cx`.
///
/// `None` when `cx` was not made by [context], or while something writes it.
pub fn commands(cx: &Context) -> Option<Commands> {
    let user = cx.user.try_read().ok()?;
    user.downcast_ref::<Commands>().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_commands::{Clock as _, SystemClock};

    #[test]
    fn a_widget_takes_the_commands_the_app_put_in_its_context() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let made = Commands::new(Arc::new(actors), clock, [1; 16]);
        let taken = commands(&context(made.clone())).expect("the commands");
        assert!(Arc::ptr_eq(taken.actors(), made.actors()), "the same session, not a copy");
        assert!(commands(&Context::new(Box::new(()))).is_none(), "another context holds none");
    }
}
