//! A paste on its way from the window to the app.
//!
//! The window tells of a text alone: Ctrl+V with a picture on the clipboard is no event, only a V let go. So a paste without a
//! text is told too, and the app looks for a picture or for files itself.

use egui::{Context, Event, Key, ViewportCommand};
use ww_si::Count;
use ww_si::units::Frame;

/// The frames in which the window may answer the button with a text.
const FRAMES_WAITED: Count<Frame, u8> = Count::new(3);

/// The pastes of a page.
#[derive(Debug, Default)]
pub(crate) struct Pasting {
    /// The button asked the window for its text: the frames left for it.
    waits: Option<Count<Frame, u8>>,
    /// The Ctrl+V whose V is still held came with a text.
    is_told: bool,
}

/// What a paste brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Came {
    /// This text.
    Text(String),
    /// Nothing the window can tell.
    NoText,
}

impl Pasting {
    /// Asks the window for what the clipboard holds.
    pub(crate) fn ask(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        self.waits = Some(FRAMES_WAITED);
        ctx.request_repaint();
    }

    /// The paste of this frame, by the button or, where `has_keys`, by the keyboard. Never waits; call it once a frame.
    pub(crate) fn poll(&mut self, ctx: &Context, has_keys: bool) -> Option<Came> {
        if self.waits.is_none() && !has_keys {
            self.is_told = false;
            return None;
        }
        if let Some(text) = ctx.input_mut(|input| take_text(&mut input.events)) {
            self.is_told = self.waits.take().is_none();
            return Some(Came::Text(text));
        }
        if self.is_let_go(ctx) {
            return Some(Came::NoText);
        }
        let left = self.waits?;
        self.waits = left.checked_sub(Count::new(1));
        ctx.request_repaint();
        self.waits.is_none().then_some(Came::NoText)
    }

    /// Whether the V of a Ctrl+V that brought no text was let go.
    fn is_let_go(&mut self, ctx: &Context) -> bool {
        let let_go = |event: &Event| match event {
            Event::Key { key: Key::V, pressed: false, modifiers, .. } => Some(modifiers.command),
            _ => None,
        };
        let Some(is_command) = ctx.input(|input| input.events.iter().find_map(let_go)) else {
            return false;
        };
        let is_told = std::mem::take(&mut self.is_told);
        // a page of a browser gets a text or nothing
        is_command && !is_told && !cfg!(target_arch = "wasm32")
    }
}

/// Takes the pasted text out of `events`.
fn take_text(events: &mut Vec<Event>) -> Option<String> {
    let at = events.iter().position(|event| matches!(event, Event::Paste(_)))?;
    match events.remove(at) {
        Event::Paste(text) => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Came, FRAMES_WAITED, Pasting};
    use egui::{Context, Event, Key, Modifiers, RawInput};

    /// What a frame with `events` brings.
    fn frame(pasting: &mut Pasting, events: Vec<Event>, has_keys: bool) -> Option<Came> {
        let ctx = Context::default();
        ctx.begin_pass(RawInput { events, ..RawInput::default() });
        let came = pasting.poll(&ctx, has_keys);
        ctx.end_pass().drop_without_applying_deltas();
        came
    }

    fn let_go() -> Event {
        Event::Key {
            key: Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }
    }

    #[test]
    fn a_text_is_told_once_and_a_paste_without_one_as_the_key_is_let_go() {
        let mut pasting = Pasting::default();
        let text = Event::Paste("a;b".to_owned());
        assert_eq!(frame(&mut pasting, vec![text.clone()], true), Some(Came::Text("a;b".to_owned())));
        assert_eq!(frame(&mut pasting, vec![let_go()], true), None, "its text was told");
        assert_eq!(frame(&mut pasting, vec![let_go()], true), Some(Came::NoText));
        assert_eq!(frame(&mut pasting, vec![text], false), None, "a field has the keyboard");
        assert_eq!(frame(&mut pasting, vec![let_go()], false), None);
    }

    #[test]
    fn the_button_waits_for_the_window_and_then_tells_that_there_is_no_text() {
        let mut pasting = Pasting::default();
        pasting.ask(&Context::default());
        for _ in 0..FRAMES_WAITED.get() {
            assert_eq!(frame(&mut pasting, Vec::new(), false), None);
        }
        assert_eq!(frame(&mut pasting, Vec::new(), false), Some(Came::NoText));
        assert_eq!(frame(&mut pasting, Vec::new(), false), None, "told once");
        pasting.ask(&Context::default());
        let text = vec![Event::Paste("a".to_owned())];
        assert_eq!(frame(&mut pasting, text, false), Some(Came::Text("a".to_owned())));
        assert_eq!(frame(&mut pasting, Vec::new(), false), None);
    }
}
