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
    /// The name is one that a person chose: it follows nothing.
    is_chosen: bool,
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
        Self { name, is_replacing, is_chosen: false }
    }

    /// The same name, as one that a person chose.
    #[must_use]
    pub(crate) fn chosen(self) -> Self {
        Self { is_chosen: true, ..self }
    }

    /// Notes that a person changed the name. One left empty is no choice.
    pub(crate) fn typed(&mut self) {
        self.is_chosen = !self.name.trim().is_empty();
    }

    /// Takes the name of the entry at `path`, as what the thing is made of is another now; a name that a person chose stays.
    /// To take the place of what lies there is asked anew for another name.
    pub fn follow(&mut self, path: &str) {
        let next = Self::at(path, false);
        if !self.is_chosen && next.name != self.name {
            *self = next;
        }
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
        if field.changed() {
            self.typed();
        }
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
        assert!(Target::at(" ", false).path().is_err());
        assert!(Target::at(&"a".repeat(5000), false).path().is_err());
    }

    #[test]
    fn a_name_follows_until_a_person_chose_one() {
        let mut target = Target::at("data/one result", true);
        target.follow("data/one result");
        assert!(target.is_replacing, "the same name keeps its tick");
        target.follow("data/two result");
        assert_eq!((target.name.as_str(), target.is_replacing), ("two result", false));

        target.name = "mine".to_owned();
        target.typed();
        target.follow("data/one result");
        assert_eq!(target.name, "mine");

        target.name.clear();
        target.typed();
        target.follow("data/one result");
        assert_eq!(target.name, "one result", "an empty name is no choice");
    }
}
