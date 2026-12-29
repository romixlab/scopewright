//! The code page a person chose for LabSpec files, kept on this PC and proposed for the next file (DATA-13).

use serde_json::{Map, Value};
use sw_imports::Seen;
use sw_session_ui::ReaderChoices;

/// The settings group of the reader of LabSpec files, and its field.
const GROUP: &str = "tech.vhrd.scopewright-readers.labspec";
const CODE_PAGE: &str = "code_page";

/// Settings of readers by group and field, with what `choices` hold. Empty where the person chose nothing.
pub(super) fn settings(choices: &ReaderChoices) -> Map<String, Value> {
    let mut groups = Map::new();
    if let Some(code_page) = choices.code_page() {
        let fields = Map::from_iter([(CODE_PAGE.to_owned(), Value::String(code_page))]);
        groups.insert(GROUP.to_owned(), Value::Object(fields));
    }
    groups
}

/// Keeps what the person set, one of `own`, where the file that was `seen` is a LabSpec file. Without a choice of theirs the
/// next file is left to the reader again.
pub(super) fn remember<'a>(choices: &ReaderChoices, seen: &Seen, own: impl IntoIterator<Item = &'a Map<String, Value>>) {
    if !seen.read_as.settings.iter().any(|group| group.group == GROUP) {
        return;
    }
    let code_page = own.into_iter().find_map(|groups| groups.get(GROUP)?.get(CODE_PAGE)?.as_str());
    choices.use_code_page(code_page.map(str::to_owned));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_module_api::GroupValueOwned;
    use sw_data::import::{FileVersion, ReadAs, ReaderId};
    use ww_si::Bytes;

    fn seen(group: &str) -> Seen {
        let settings = vec![GroupValueOwned { group: group.to_owned(), value: Vec::new() }];
        let reader = ReaderId { module: "test".to_owned(), reader: "one".to_owned() };
        Seen {
            read_as: ReadAs { reader, settings },
            version: FileVersion { size: Bytes::new(1), mark: String::new() },
            parts: Vec::new(),
        }
    }

    #[test]
    fn a_choice_is_proposed_until_the_person_goes_back_to_what_the_reader_finds() {
        let choices = ReaderChoices::default();
        assert!(settings(&choices).is_empty());
        let chosen = settings(&ReaderChoices::new(Some("Windows1251".to_owned())));
        remember(&choices, &seen(GROUP), [&chosen]);
        assert_eq!(settings(&choices), chosen);
        remember(&choices, &seen("test.other"), []);
        assert_eq!(settings(&choices), chosen, "a file of another reader says nothing about it");
        remember(&choices, &seen(GROUP), []);
        assert_eq!(choices.code_page(), None);
    }
}
