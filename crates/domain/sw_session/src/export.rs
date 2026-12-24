//! How a project's data is exported (FILE-15): a user item of the project, whose settings go before the program's.

use crate::item::{delete, item_of, put_payload};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::TypedItemOwned;
use sw_items::ITEMS_CRATE;
use sw_items::export::{EXPORT_SETTINGS_PATH, ExportSettings};
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

impl Tapes {
    /// The export settings this project has of its own; every one `None` for a project without, or whose item does not
    /// read.
    pub fn export_settings(&self) -> ExportSettings {
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, EXPORT_SETTINGS_PATH);
        had.and_then(|(_, value)| ExportSettings::from_ww_bytes_owned(&value).ok()).unwrap_or_default()
    }

    /// Keeps `settings` as this project's own; with every one `None` the project keeps no such item.
    ///
    /// # Errors
    ///
    /// Whatever the store refuses the entry for.
    pub fn set_export_settings(&mut self, settings: ExportSettings) -> Result<(), TapeError> {
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, EXPORT_SETTINGS_PATH).map(|(id, _)| id);
        if settings == ExportSettings::default() {
            return had.map_or(Ok(()), |id| delete(self.captures(), id).map_err(TapeError::Capture));
        }
        let value = settings.to_ww_bytes_owned().map_err(TapeError::Encode)?;
        let payload = TypedItemOwned { ty: sw_items::type_ref_owned(EXPORT_SETTINGS_PATH), value };
        put_payload(self.captures(), had, payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::Tapes;
    use sw_capture::Captures;
    use sw_items::export::{ExportDecimal, ExportDigits, ExportSettings};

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
        assert_eq!(tapes.export_settings(), ExportSettings::default(), "a project without the item has none of its own");
        let own = ExportSettings {
            decimal: Some(ExportDecimal::Comma),
            digits: Some(ExportDigits::Fixed(3)),
            provenance: Some(false),
            ..ExportSettings::default()
        };
        tapes.set_export_settings(own).expect("kept");
        drop(tapes);
        let mut tapes = on(&path, 2);
        assert_eq!(tapes.export_settings(), own, "they open again with the project");
        tapes.set_export_settings(ExportSettings::default()).expect("put back");
        drop(tapes);
        let tapes = on(&path, 3);
        assert_eq!(tapes.export_settings(), ExportSettings::default());
        assert!(tapes.captures().store().project().state().items.is_empty(), "no empty item stays");
    }
}
