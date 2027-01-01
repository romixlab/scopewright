//! The way of a chosen entry that calls its module from the menu to the window, which may be another one (DATA-26).

use egui::{Context, Id};
use sw_across::Across;
use sw_api::sw_api_types::SessionId;
use sw_data_api::NewModuleCallOwned;

/// Most choices that wait for a window: past it the newest is dropped.
const ASKED_MAX: usize = 16;

/// The calls chosen, each with the session it was chosen in, for the window of that session.
#[derive(Default)]
struct Asked(Vec<(SessionId, NewModuleCallOwned)>);

fn id() -> Id {
    Id::unique("sw_module_menus::asked")
}

/// Notes that the person chose to call a module as `new` says; [tell_call] of the same frame hands it on. Nothing is called yet.
pub fn ask_call(ctx: &Context, new: NewModuleCallOwned) {
    ctx.data_mut(|data| data.insert_temp(id(), Some(new)));
}

/// Hands on what [ask_call] noted in this frame, in the session that `session` names.
pub fn tell_call(ctx: &Context, session: impl FnOnce() -> Option<SessionId>) {
    let new = ctx.data_mut(|data| data.remove_temp::<Option<NewModuleCallOwned>>(id()).flatten());
    if let Some(asked) = new.and_then(|new| Some((session()?, new))) {
        Across::of(ctx).change(|Asked(all)| {
            if all.len() < ASKED_MAX {
                all.push(asked);
            }
        });
    }
}

/// The calls chosen since the last time, in any window, in a session that `is_own`.
pub fn take_calls(ctx: &Context, is_own: impl Fn(SessionId) -> bool) -> Vec<NewModuleCallOwned> {
    Across::of(ctx).show(ctx, |Asked(all)| all.extract_if(.., |(session, _)| is_own(*session)).map(|(_, new)| new).collect())
}

#[cfg(test)]
mod tests {
    use super::{ask_call, take_calls, tell_call};
    use egui::Context;
    use sw_api::sw_api_types::SessionId;
    use sw_data_api::{ModuleClickedOwned, NewModuleCallOwned, StepRefOwned};
    use ww_api::prelude::MaxLen;

    #[test]
    fn a_choice_goes_to_the_window_of_its_session_and_once() {
        let ctx = Context::default();
        let short = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        let entry = StepRefOwned { module: short("org.example.bench"), id: short("erase") };
        let new = NewModuleCallOwned { entry, on: ModuleClickedOwned::Nothing };
        ask_call(&ctx, new.clone());
        tell_call(&ctx, || Some(SessionId(2)));
        tell_call(&ctx, || Some(SessionId(2)));
        assert!(take_calls(&ctx, |session| session == SessionId(1)).is_empty(), "another window");
        assert_eq!(take_calls(&ctx, |session| session == SessionId(2)), [new]);
        assert!(take_calls(&ctx, |_| true).is_empty(), "taken once");
    }
}
