//! How a project's data is exported (FILE-15): a user item of the project, whose settings go before the program's.

use crate::item::{delete, item_of, put_payload};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_items::ITEMS_CRATE;
use sw_items::export::{EXPORT_GROUPS_PATH, EXPORT_SETTINGS_MAX, ExportGroupsOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

impl Tapes {
    /// The export settings this project has of its own, a JSON object by group; empty for a project without, or whose
    /// item does not read.
    pub fn export_settings(&self) -> MaxLen<String, EXPORT_SETTINGS_MAX> {
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, EXPORT_GROUPS_PATH);
        let read = had.and_then(|(_, value)| ExportGroupsOwned::from_ww_bytes_owned(&value).ok());
        read.unwrap_or_default().groups
    }

    /// Keeps `groups` as this project's own; with an empty text the project keeps no such item.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn set_export_settings(&mut self, groups: MaxLen<String, EXPORT_SETTINGS_MAX>) -> Result<(), TapeError> {
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, EXPORT_GROUPS_PATH).map(|(id, _)| id);
        if groups.is_empty() {
            return had.map_or(Ok(()), |id| delete(self.captures(), id).map_err(TapeError::Capture));
        }
        let value = ExportGroupsOwned { groups }.to_ww_bytes_owned().map_err(TapeError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(EXPORT_GROUPS_PATH), value };
        put_payload(self.captures(), had, payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::Tapes;
    use crate::item::{item_of, put_payload};
    use sw_api_types::eventfull_core::TypedItemOwned;
    use sw_capture::Captures;
    use sw_items::ITEMS_CRATE;
    use sw_items::export::{ExportDecimal, ExportSettings};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    /// A session on the project file at `path`.
    fn on(path: &std::path::Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    #[test]
    fn a_project_keeps_its_export_settings_until_they_are_put_back() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("exported.wwt");
        let mut tapes = on(&path, 1);
        assert!(tapes.export_settings().is_empty(), "a project without the item has none of its own");
        let own = MaxLen::new(r#"{"tech.vhrd.other": {"a": 1}}"#.to_owned()).expect("short");
        tapes.set_export_settings(own.clone()).expect("kept");
        drop(tapes);
        let mut tapes = on(&path, 2);
        assert_eq!(tapes.export_settings(), own, "they open again with the project");
        tapes.set_export_settings(MaxLen::default()).expect("put back");
        drop(tapes);
        let tapes = on(&path, 3);
        assert!(tapes.export_settings().is_empty());
        assert!(tapes.captures().store().project().state().items.is_empty(), "no empty item stays");
    }

    #[test]
    fn the_settings_of_an_older_version_stay_and_do_not_count() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("older.wwt");
        let mut tapes = on(&path, 1);
        let older = ExportSettings { decimal: Some(ExportDecimal::Comma), ..ExportSettings::default() };
        let value = older.to_ww_bytes_owned().expect("it writes");
        let payload = TypedItemOwned {
            ty: sw_items::type_ref_owned("ExportSettings"),
            value: value.clone(),
        };
        put_payload(tapes.captures(), None, payload).expect("put");
        assert!(tapes.export_settings().is_empty(), "read as no settings of now");
        let own = MaxLen::new(r#"{"tech.vhrd.other": {"a": 1}}"#.to_owned()).expect("short");
        tapes.set_export_settings(own.clone()).expect("kept");
        drop(tapes);
        let tapes = on(&path, 2);
        assert_eq!(tapes.export_settings(), own);
        let kept = item_of(&tapes.captures().store().project().state(), ITEMS_CRATE, "ExportSettings");
        assert_eq!(kept.map(|(_, kept)| kept), Some(value));
    }
}
