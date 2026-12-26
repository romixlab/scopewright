//! The frame of either import window: its choices scroll over its buttons, and the keyboard closes it as a person expects.

use egui::{Context, Event, Key, ScrollArea, Ui};
use ve_theme::{Answers, Dialog, DialogOutcome};

/// Width of the window, in points.
const WIDTH: f32 = 780.0;
/// The share of the app's window the choices take at most; past it they scroll.
const HEIGHT_SHARE: f32 = 0.7;

/// What a button of the window answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Close,
    TakeIn,
}

/// A frame of a window, as it was before it.
pub(super) struct Frame {
    /// What tells the window apart from the others.
    pub id: &'static str,
    /// Its title.
    pub title: String,
    /// A field held the keyboard and something was typed into it.
    pub was_typing: bool,
    /// Whether the person changed anything a click beside the window would lose.
    pub is_corrected: bool,
}

/// What came of a frame.
pub(super) struct Framed {
    /// The button that answered; closing it another way counts as `Close`.
    pub button: Option<Button>,
    /// A field holds the keyboard and something was typed into it.
    pub is_typing: bool,
}

impl Frame {
    /// Draws the choices and the buttons of `window` over `ctx`.
    pub fn show<W>(
        self,
        ctx: &Context,
        window: &mut W,
        choices: impl FnOnce(&mut W, &mut Ui),
        answers: impl FnOnce(&W, &mut Ui, &mut Answers<Button>),
    ) -> Framed {
        let (is_escape, is_typed) = ctx.input(|input| (input.key_pressed(Key::Escape), input.events.iter().any(is_typing)));
        // Escape has already taken the keyboard from the field
        let was_typing = self.was_typing;
        let height = ctx.content_rect().height() * HEIGHT_SHARE;
        let outcome = Dialog::new(self.id, self.title).width(WIDTH).show(ctx, |ui, buttons| {
            // Without a least height it would keep that of the first frame, before the first rows are there.
            ScrollArea::vertical()
                .id_salt("sw_import_ui.choices")
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| choices(window, ui));
            answers(window, ui, buttons);
        });
        let button = match outcome {
            Some(DialogOutcome::Answer(button)) => Some(button),
            // the first Escape ends the typing, and a click beside the window throws no corrections away
            Some(DialogOutcome::Dismissed) if is_escape && was_typing || !is_escape && self.is_corrected => None,
            Some(DialogOutcome::Dismissed) => Some(Button::Close),
            None => None,
        };
        Framed {
            button,
            is_typing: ctx.text_edit_focused() && (was_typing || is_typed),
        }
    }
}

/// Whether `event` changes the text of the field that holds the keyboard.
const fn is_typing(event: &Event) -> bool {
    matches!(
        event,
        Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. }
    )
}
