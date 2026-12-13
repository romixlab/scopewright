//! A text of a device edited in its row: Enter or a click elsewhere sets it, Escape takes it back.

use egui::{Id, Key, TextEdit, Ui};

/// The one text being edited, until it is set or taken back; a read of the devices leaves it alone.
#[derive(Debug, Default)]
pub(crate) struct Draft(Option<(Id, String)>);

/// What a text field is for.
pub(crate) struct Field<'a> {
    /// Its name for a screen reader, with the device: "Label of 0A1B".
    pub(crate) name: String,
    /// What it says while empty.
    pub(crate) hint: &'a str,
    /// What it is and what setting it does.
    pub(crate) help: &'a str,
    /// Its width, in points.
    pub(crate) width: f32,
}

impl Draft {
    /// The field of `current`; the text typed in its place once it is set and differs, trimmed.
    pub(crate) fn field(&mut self, ui: &mut Ui, current: &str, field: &Field<'_>) -> Option<String> {
        let id = ui.make_persistent_id(&field.name);
        let mut text = match &self.0 {
            Some((edited, text)) if *edited == id => text.clone(),
            _ => current.to_owned(),
        };
        let edit = TextEdit::singleline(&mut text).id(id).hint_text(field.hint).desired_width(field.width);
        let response = ui.add(edit).on_hover_text(format!("{}\n\nEnter sets it, Escape takes it back", field.help));
        let name = field.name.clone();
        ui.ctx().accesskit_node_builder(id, |node| node.set_label(name));
        if response.changed() {
            self.0 = Some((id, text.clone()));
        }
        if !response.lost_focus() {
            return None;
        }
        let typed = self.0.take_if(|(edited, _)| *edited == id)?.1;
        let typed = typed.trim();
        let taken_back = ui.input(|i| i.key_pressed(Key::Escape));
        (!taken_back && typed != current).then(|| typed.to_owned())
    }
}
