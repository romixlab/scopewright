//! The cursor of a text field, where a panel writes into the text itself.

use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::{Context, Id, TextEdit};

/// Puts the cursor of the text field `id` before the character `at`, and the keyboard on the field.
pub fn put_cursor(ctx: &Context, id: Id, at: CharIndex) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
    state.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}
