//! A project's own layout (PLAT-8): the layout of the window that showed it at its last save, kept as a user item of
//! the project the way its colour is, so the project opens again with its tiles, tabs and widgets as they were.

use crate::item::{item_of, put_payload};
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use sw_api_types::eventfull_core::{TypeRefOwned, TypedItemOwned};
use sw_items::layout::{LAYOUT_FILE_MAX, PROJECT_LAYOUT_PATH, ProjectLayoutOwned};
use sw_items::{ITEMS_CRATE, ITEMS_VERSION, WIRE};
use sw_layouts::{FormatError, Layout};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

const _: () = assert!(
    LAYOUT_FILE_MAX as u64 == sw_layouts::FILE_MAX.get() as u64,
    "the project's item holds any layout file"
);

/// Why a project's layout could not be kept or read.
#[derive(Debug)]
pub enum ProjectLayoutError {
    /// The layout is no layout file this version writes or reads.
    Format(FormatError),
    /// The item does not decode as a layout.
    Decode(ww_api::shrink_wrap::Error),
    /// The project refused the item.
    Tape(TapeError),
}

impl core::fmt::Display for ProjectLayoutError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Format(e) => write!(f, "the project's layout: {e}"),
            Self::Decode(_) => f.write_str("the project's layout item does not decode"),
            Self::Tape(e) => write!(f, "the project's layout is not kept: {e}"),
        }
    }
}

impl core::error::Error for ProjectLayoutError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Format(e) => Some(e),
            Self::Decode(e) => Some(e),
            Self::Tape(e) => Some(e),
        }
    }
}

impl Tapes {
    /// This project's own layout, as its last save kept it; `None` for a project saved without one.
    ///
    /// # Errors
    ///
    /// [ProjectLayoutError] for an item that is no layout this version reads, such as one a newer version wrote.
    pub fn project_layout(&self) -> Result<Option<Layout>, ProjectLayoutError> {
        let Some((_, value)) = item_of(&self.captures().store().project().state(), ITEMS_CRATE, PROJECT_LAYOUT_PATH) else {
            return Ok(None);
        };
        let item = ProjectLayoutOwned::from_ww_bytes_owned(&value).map_err(ProjectLayoutError::Decode)?;
        Layout::parse(&item.file).map(Some).map_err(ProjectLayoutError::Format)
    }

    /// Gives this project `layout`: an entry of the app's, its own item when it has one.
    ///
    /// # Errors
    ///
    /// [ProjectLayoutError::Format] for a layout of more than [LAYOUT_FILE_MAX] bytes or one that does not
    /// serialize, [ProjectLayoutError::Tape] for what the store refuses the entry for.
    pub fn set_project_layout(&mut self, layout: &Layout) -> Result<(), ProjectLayoutError> {
        let file = layout.to_bytes().map_err(ProjectLayoutError::Format)?;
        let file = MaxLen::new(file).map_err(|_too_big| ProjectLayoutError::Format(FormatError::TooBig))?;
        let value = ProjectLayoutOwned { file }
            .to_ww_bytes_owned()
            .map_err(|e| ProjectLayoutError::Tape(TapeError::Encode(e)))?;
        let payload = TypedItemOwned { ty: layout_type(), value };
        let had = item_of(&self.captures().store().project().state(), ITEMS_CRATE, PROJECT_LAYOUT_PATH).map(|(id, _)| id);
        put_payload(self.captures(), had, payload).map_err(ProjectLayoutError::Tape)?;
        Ok(())
    }
}

/// The type of the layout item: `sw_items::ProjectLayout` on the crate's stable line.
fn layout_type() -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: ITEMS_VERSION.make_owned(),
        path: PROJECT_LAYOUT_PATH.into(),
        wire: Some(WIRE),
    }
}

#[cfg(test)]
mod tests {
    use crate::Tapes;
    use sw_capture::Captures;
    use sw_layouts::Layout;

    /// A layout whose shell arrangement is `shell`, JSON.
    fn with_shell(shell: &str) -> Layout {
        let file = format!(r#"{{"format": "scopewright-layout", "version": 1, "shell": {shell}}}"#);
        Layout::parse(file.as_bytes()).expect("a layout file")
    }

    /// A session on the project file at `path`.
    fn on(path: &std::path::Path, session: u8) -> Tapes {
        let captures = Captures::open(path, u64::from(session), crate::fixtures::clock([session; 16])).expect("a project file");
        Tapes::stored(captures, [session; 16]).expect("the stored tapes")
    }

    #[test]
    fn a_set_layout_opens_again_with_the_project() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("laid_out.wwt");
        let mut tapes = on(&path, 1);
        assert_eq!(tapes.project_layout().expect("readable"), None, "no layout until one is set");
        let first = with_shell(r#"{"desks": {"timeline": 1}}"#);
        tapes.set_project_layout(&first).expect("kept");
        drop(tapes);
        let mut tapes = on(&path, 2);
        assert_eq!(tapes.project_layout().expect("readable"), Some(first), "the layout opens again with the project");
        let second = with_shell(r#"{"desks": {"devices": 2}}"#);
        tapes.set_project_layout(&second).expect("kept again");
        assert_eq!(tapes.project_layout().expect("readable"), Some(second), "the item is replaced, not added to");
    }
}
