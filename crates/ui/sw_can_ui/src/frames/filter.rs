//! The fields of the filter: a text and a range of identifiers, in hex.

use egui::{Role, TextEdit, Ui, WidgetInfo};
use sw_can::table::Filter;
use ve_theme::{Tip, Tokens};

/// Most characters of a field.
const TEXT_MAX: usize = 64;
/// Width of the text's field, in points.
const TEXT_WIDTH: f32 = 140.0;
/// Width of the field of an end of the range, in points.
const END_WIDTH: f32 = 72.0;
/// The greatest identifier: 29 bits.
const ID_MAX: u32 = 0x1FFF_FFFF;

/// The filter as the person types it.
#[derive(Clone, Default)]
pub(super) struct Fields {
    text: String,
    from: String,
    to: String,
}

/// What a field is.
struct Field {
    name: &'static str,
    hint: &'static str,
    about: &'static str,
    width: f32,
}

const TEXT: Field = Field {
    name: "Filter by text",
    hint: "identifier or message",
    about: "Show only identifiers that hold this text in hex or in the name of their message",
    width: TEXT_WIDTH,
};
const FROM: Field = Field {
    name: "First identifier",
    hint: "from, hex",
    about: "Show only identifiers from this one on, in hex: 100",
    width: END_WIDTH,
};
const TO: Field = Field {
    name: "Last identifier",
    hint: "to, hex",
    about: "Show only identifiers up to this one, in hex: 1FF",
    width: END_WIDTH,
};

impl Fields {
    /// Draws the fields; `off` says why they do nothing now.
    pub(super) fn ui(&mut self, ui: &mut Ui, off: Option<&str>) {
        field(ui, &TEXT, &mut self.text, off);
        for (is, text) in [(&FROM, &mut self.from), (&TO, &mut self.to)] {
            field(ui, is, text, off);
            if let Err(why) = end(text) {
                let warn = Tokens::of_ui(ui).colors.warn;
                let wrong = ui.colored_label(warn, format!("{}: {why}", is.name));
                Tip::new("Not used")
                    .text("The filter leaves this end of the range out until it is right")
                    .show(wrong);
            }
        }
    }

    /// The filter they give; an end that is wrong is no limit.
    pub(super) fn filter(&self) -> Filter {
        Filter {
            text: self.text.clone(),
            from: end(&self.from).ok().flatten(),
            to: end(&self.to).ok().flatten(),
        }
    }
}

fn field(ui: &mut Ui, is: &Field, text: &mut String, off: Option<&str>) {
    let edit = TextEdit::singleline(text).desired_width(is.width).hint_text(is.hint).char_limit(TEXT_MAX);
    let edit = ui.add_enabled(off.is_none(), edit);
    edit.widget_info(|| WidgetInfo::labeled(Role::TextInput, off.is_none(), is.name));
    Tip::new(is.name).text(is.about).off_because(off).show(edit);
}

/// The end of the range that `text` writes in hex; `None` for an empty one.
fn end(text: &str) -> Result<Option<u32>, &'static str> {
    let text = text.trim();
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    if text.is_empty() {
        return Ok(None);
    }
    if digits.is_empty() || !digits.chars().all(|each| each.is_ascii_hexdigit()) {
        return Err("no hex number");
    }
    let id = u32::from_str_radix(digits, 16).ok().filter(|id| *id <= ID_MAX);
    id.map(Some).ok_or("at most 1FFFFFFF")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_of_the_range_is_hex_or_says_what_is_wrong() {
        assert_eq!(end("  "), Ok(None));
        assert_eq!([end("1ff"), end("0x1FF ")], [Ok(Some(0x1FF)); 2]);
        assert_eq!([end("0x"), end("+1"), end("xyz")], [Err("no hex number"); 3]);
        assert_eq!([end("20000000"), end("123456789ABC")], [Err("at most 1FFFFFFF"); 2]);
    }
}
