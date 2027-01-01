//! The ids and labels that the window gives what it adds.

use ww_panel::limits::ID_MAX;
use ww_panel::{PanelOwned, check_id};

/// The room that the number of an id keeps, as in `voltage-12`.
const NUMBER_LEN_MAX: usize = 6;

/// An id from the last name of `from`, a path or a word, which `is_taken` does not hold of yet: `voltage`, then
/// `voltage-2`.
pub(crate) fn free_id(from: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let id = id_of(from.rsplit('.').next().unwrap_or(from));
    let numbered = (2_u32..).map(|number| format!("{id}-{number}"));
    let mut ids = core::iter::once(id.clone()).chain(numbered);
    // a panel holds some hundred ids, so one of the numbers is free
    ids.find(|id| !is_taken(id)).unwrap_or(id)
}

/// `name` with the letters that an id may have.
pub(crate) fn id_of(name: &str) -> String {
    let letters = name.chars().map(|c| match c.to_ascii_lowercase() {
        c @ ('a'..='z' | '0'..='9' | '_') => c,
        _ => '-',
    });
    let room = usize::from(ID_MAX.get()).saturating_sub(NUMBER_LEN_MAX);
    let id: String = letters.collect();
    let id = id.split('-').filter(|piece| !piece.is_empty()).collect::<Vec<_>>().join("-");
    let id: String = id.chars().take(room).collect();
    if check_id(&id).is_ok() {
        return id;
    }
    // it starts with a number, or is a word that no id may be
    let id: String = format!("part-{id}").chars().take(room).collect();
    id.trim_end_matches('-').to_owned()
}

/// What a device with the API `api` is called in a panel: `portwright` for `portwright_api`.
pub fn device_id(api: &str) -> String {
    id_of(api.strip_suffix("_api").unwrap_or(api))
}

/// What a device with the API `api` that `panel` does not name yet is called in it.
pub fn new_device(panel: &PanelOwned, api: &str) -> String {
    free_id(&device_id(api), |id| panel.uses.iter().any(|entry| entry.id == id))
}

/// The last name of `path` as a label: `Measured voltage` for `output.measured_voltage`, `Level 2` for `level[2]`.
pub fn labelled(path: &str) -> String {
    let name = path.rsplit('.').next().unwrap_or(path);
    let words = name.replace(['_', '['], " ").replace(']', "");
    let words = words.trim();
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{device_id, free_id, labelled};

    #[test]
    fn an_id_is_one_that_a_panel_may_have_and_does_not_have_yet() {
        assert_eq!(free_id("output.voltage", |_| false), "voltage");
        assert_eq!(free_id("output.voltage", |id| matches!(id, "voltage" | "voltage-2")), "voltage-3");
        assert_eq!(free_id("can[1].level[2]", |_| false), "level-2");
        assert_eq!(free_id("setHTTP", |_| false), "sethttp");
        assert_eq!(free_id("_3v3", |_| false), "part-_3v3");
        assert_eq!(free_id("self", |_| false), "part-self");
        assert!(ww_panel::check_id(&free_id(&"a".repeat(90), |id| id.len() < 44)).is_ok());
        assert_eq!(device_id("portwright_api"), "portwright");
        assert_eq!(device_id("bench_supply"), "bench_supply");
    }

    #[test]
    fn a_label_is_the_last_name_in_words() {
        assert_eq!(labelled("output.measured_voltage"), "Measured voltage");
        assert_eq!(labelled("level[2]"), "Level 2");
        assert_eq!(labelled("restart"), "Restart");
    }
}
