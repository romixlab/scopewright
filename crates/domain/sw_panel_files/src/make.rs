//! The text of a new panel with items of one device, in the groups of the device.

use crate::add::{Addition, Item, with_part};
use crate::edit::EditError;
use crate::file::{ENDING, FOLDER};
use crate::name::{device_id, id_of, labelled};
use crate::word::Word;
use ww_kdl::{Shown, Writer};
use ww_si::Count;
use ww_si::units::Item as Entry;

/// Most items that a new panel is made with. More are added to it afterwards.
pub const ITEMS_MAX: Count<Entry, usize> = Count::new(100);

/// Some items of one group of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// Where the group is in the device; empty for the device itself.
    pub path: String,
    /// The path of each item, and the part it gets.
    pub items: Vec<(String, Word)>,
}

/// Where the file of a panel called `name` lies in the project: `files/panels/bench-supply.kdl` for `Bench supply`. `None` for a
/// name without a letter or a digit.
pub fn path_for(name: &str) -> Option<String> {
    let is_named = name.chars().any(|c| c.is_ascii_alphanumeric());
    is_named.then(|| format!("{FOLDER}{}{ENDING}", id_of(name)))
}

/// The text of the panel `name` with the items of `groups` of a device with the API `api`. Each group is a section with a
/// grid, so that its parts are arranged by hand.
///
/// ```
/// use sw_panel_files::make::{Wanted, made};
/// use sw_panel_files::word::Word;
///
/// let output = Wanted { path: "output".into(), items: vec![("output.voltage".into(), Word::Reading)] };
/// let text = made("Bench supply", "bench_supply", &[output])?;
/// assert!(text.starts_with("panel bench-supply title=\"Bench supply\" words=1 {"));
/// assert!(text.contains("section section title=\"Output\""));
/// # Ok::<(), sw_panel_files::edit::EditError>(())
/// ```
///
/// # Errors
///
/// [EditError] when a panel cannot hold all of it.
pub fn made(name: &str, api: &str, groups: &[Wanted]) -> Result<String, EditError> {
    let mut out = Writer::new();
    out.node("panel")
        .argument(Shown::Word(&id_of(name)))
        .property("title", Shown::Text(name.trim()))
        .property("words", Shown::Whole(1));
    out.open();
    out.close();
    let mut text = out.finish();
    let device = device_id(api);
    for group in groups.iter().filter(|group| !group.items.is_empty()) {
        let title = if group.path.is_empty() {
            labelled(&device)
        } else {
            titled(&group.path)
        };
        let section = with_named(&text, (Word::Section, &title), None)?;
        let grid = with_named(&section.0, (Word::Grid, ""), Some(section.1))?;
        text = grid.0;
        for (path, word) in &group.items {
            let item = Item { device: device.clone(), api: api.to_owned(), path: path.clone() };
            let new = Addition {
                word: *word,
                item: Some(item),
                label: String::new(),
                into: Some(grid.1.clone()),
                near: None,
            };
            text = with_part(&text, &new)?.text;
        }
    }
    Ok(text)
}

/// The name of a group with the groups around it: `Output, Limits` for `output.limits`.
fn titled(path: &str) -> String {
    path.split('.').map(labelled).collect::<Vec<_>>().join(", ")
}

/// `text` with a container, and the id of that.
fn with_named(text: &str, (word, label): (Word, &str), into: Option<String>) -> Result<(String, String), EditError> {
    let new = Addition { word, item: None, label: label.to_owned(), into, near: None };
    with_part(text, &new).map(|added| (added.text, added.id))
}

#[cfg(test)]
mod tests {
    use super::{Wanted, made, path_for};
    use crate::file::{PanelFile, name_of};
    use crate::word::Word;

    #[test]
    fn the_groups_of_the_device_are_the_sections() {
        let wanted = |path: &str, items: &[(&str, Word)]| Wanted {
            path: path.to_owned(),
            items: items.iter().map(|(path, word)| ((*path).to_owned(), *word)).collect(),
        };
        let groups = [
            wanted("", &[("restart", Word::Button)]),
            wanted("output", &[("output.voltage", Word::Field), ("output.enabled", Word::Switch)]),
            wanted("empty", &[]),
        ];
        let text = made("  The \"bench\"", "bench_supply", &groups).expect("a small panel");
        let mut file = PanelFile::default();
        assert!(file.take(text.as_bytes()), "{text}: {:?}", file.trouble());
        let panel = file.panel().expect("it is good");
        assert_eq!(panel.title, "The \"bench\"");
        let ids: Vec<_> = panel.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["section", "grid", "restart", "section-2", "grid-2", "voltage", "enabled"]);
        assert_eq!(text.matches("device bench_supply").count(), 1, "{text}");
    }

    #[test]
    fn a_name_gives_a_file_that_is_a_panel() {
        let path = path_for("Bench supply / 3").expect("it has letters");
        assert_eq!(path, "files/panels/bench-supply-3.kdl");
        assert_eq!(name_of(&path), Some("bench-supply-3"));
        assert_eq!(path_for(" - "), None);
    }
}
