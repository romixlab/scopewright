//! The name under which something is kept in the project.

use egui::{TextEdit, Ui};
use sw_api::sw_api_types::{DATA_PATH_MAX, DataPathOwned, DataRoot};
use ve_theme::{Tip, UiExt as _};
use ww_api::prelude::MaxLen;

/// The width of the field of a name, in points.
const NAME_WIDTH: f32 = 260.0;

/// The name something gets under `data/`.
#[derive(Debug, Clone, Default)]
pub struct Target {
    /// The path after `data/`, as typed.
    pub name: String,
    /// It takes the place of what lies there.
    pub is_replacing: bool,
}

/// What the row of a [Target] says.
#[derive(Debug, Clone, Copy)]
pub struct TargetWords {
    /// The label of the field.
    pub label: &'static str,
    /// What a name is for.
    pub help: &'static str,
    /// The label of the box that takes the place of what lies there.
    pub replace: &'static str,
}

impl Target {
    /// The name of the entry at `path`; `is_replacing` where it is to take that place.
    pub fn at(path: &str, is_replacing: bool) -> Self {
        let name = path.strip_prefix(DataRoot::Data.prefix()).unwrap_or(path).to_owned();
        Self { name, is_replacing }
    }

    /// The field and the box, in the row that `ui` lays out.
    pub fn ui(&mut self, ui: &mut Ui, words: &TargetWords) {
        let label = ui.label(words.label);
        ui.muted_label(DataRoot::Data.prefix());
        let edit = TextEdit::singleline(&mut self.name)
            .id_salt(("recipe-target", words.label))
            .char_limit(DATA_PATH_MAX)
            .desired_width(NAME_WIDTH);
        let field = ui.add(edit).labelled_by(label.id);
        Tip::new(words.label).text(words.help).show(field);
        let replace = ui.check(&mut self.is_replacing, words.replace);
        Tip::new(words.replace)
            .text("Takes the place of what has this name. That stays as an older version. Off, a name in use is refused")
            .show(replace);
    }

    /// The path typed. The command says what else is wrong with one.
    ///
    /// # Errors
    ///
    /// Nothing is typed, or it is too long.
    pub fn path(&self) -> Result<DataPathOwned, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("give it a name first.".to_owned());
        }
        let path = MaxLen::new(format!("{}{name}", DataRoot::Data.prefix()));
        path.map(DataPathOwned).map_err(|_too_long| "its name is too long.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::Target;

    #[test]
    fn a_name_is_a_path_under_data() {
        let target = Target::at("data/fits/one", false);
        assert_eq!(target.name, "fits/one");
        assert_eq!(target.path().expect("a path").0.as_str(), "data/fits/one");
        assert!(Target { name: " ".to_owned(), is_replacing: false }.path().is_err());
        assert!(Target { name: "a".repeat(5000), is_replacing: false }.path().is_err());
    }
}
