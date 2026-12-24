//! The audio input tile of layouts saved before the Record panel took its place (REC-21): it is only read, so a layout
//! that holds one still opens, and the app closes it and opens the Record panel at its card.

use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use ve_theme::UiExt as _;
use ve_widget::Widget;
use ve_widget::context::Context;

/// The tile's title, before its role.
const TITLE: &str = "Audio input";

/// The tile of the card of one role.
// Its name and its field are those of the saved layouts.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct AudioInWidget {
    role: String,
}

#[typetag::serde]
impl Widget for AudioInWidget {
    fn init(&mut self, _cx: &Context) {}

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        format!("{TITLE} {}", self.role).into()
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        ui.muted_label("The Record panel shows this input.");
    }
}

/// The role of the card `widget` showed, when it is an audio input tile of an earlier version.
pub fn old_tile_role(widget: &dyn Widget) -> Option<String> {
    if widget.base_title() != TITLE {
        return None;
    }
    let text = widget.widget_text();
    Some(text.text().strip_prefix(TITLE)?.trim_start().to_owned())
}

#[cfg(test)]
mod tests {
    use super::{TITLE, old_tile_role};
    use ve_widget::Widget;

    #[test]
    fn a_tile_of_an_earlier_version_still_reads_and_names_its_card() {
        let saved = r#"{"type":"AudioInWidget","role":"audio0"}"#;
        let tile: Box<dyn Widget> = serde_json::from_str(saved).expect("still read");
        assert_eq!((tile.base_title(), old_tile_role(tile.as_ref()).as_deref()), (TITLE, Some("audio0")));
    }
}
