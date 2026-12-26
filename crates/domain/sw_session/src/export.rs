//! How an older version kept what a project's exports are like (FILE-15): a user item of the project.

use crate::item::item_of;
use crate::tapes::Tapes;
use sw_items::ITEMS_CRATE;
use sw_items::export::{EXPORT_GROUPS_PATH, EXPORT_SETTINGS_MAX, ExportGroupsOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned;

impl Tapes {
    /// The export settings that an older version kept in this project, a JSON object by group; empty for a project
    /// without, or whose item does not read. Now they lie at a path of the project (DATA-11): nothing writes these any more, and
    /// they hold only once they are brought in.
    pub fn old_export_settings(&self) -> MaxLen<String, EXPORT_SETTINGS_MAX> {
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, EXPORT_GROUPS_PATH);
        let read = had.and_then(|(_, value)| ExportGroupsOwned::from_ww_bytes_owned(&value).ok());
        read.unwrap_or_default().groups
    }
}

#[cfg(test)]
mod tests {
    use crate::Tapes;
    use crate::item::{item_of, put_payload};
    use sw_api_types::eventfull_core::TypedItemOwned;
    use sw_capture::Captures;
    use sw_items::ITEMS_CRATE;
    use sw_items::export::{EXPORT_GROUPS_PATH, ExportDecimal, ExportGroupsOwned, ExportSettings};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    /// A session on the project file at `path`.
    fn on(path: &std::path::Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    /// Puts `value` as the item of type `path`, as the older version did.
    fn keep(tapes: &Tapes, path: &str, value: Vec<u8>) {
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(path), value };
        put_payload(tapes.captures(), None, payload).expect("put");
    }

    #[test]
    fn the_settings_of_an_older_version_are_read_and_stay() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("exported.wwt");
        let tapes = on(&path, 1);
        assert!(tapes.old_export_settings().is_empty(), "a project without the item");
        let own = MaxLen::new(r#"{"tech.vhrd.other": {"a": 1}}"#.to_owned()).expect("short");
        let value = ExportGroupsOwned { groups: own.clone() }.to_ww_bytes_owned().expect("it writes");
        keep(&tapes, EXPORT_GROUPS_PATH, value);
        drop(tapes);
        assert_eq!(on(&path, 2).old_export_settings(), own);
    }

    #[test]
    fn those_of_0_36_do_not_count() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let tapes = on(&dir.path().join("older.wwt"), 1);
        let older = ExportSettings { decimal: Some(ExportDecimal::Comma), ..ExportSettings::default() };
        keep(&tapes, "ExportSettings", older.to_ww_bytes_owned().expect("it writes"));
        assert!(tapes.old_export_settings().is_empty());
        let kept = item_of(&tapes.captures().store().project().state(), ITEMS_CRATE, "ExportSettings");
        assert!(kept.is_some(), "it stays in the project");
    }
}
