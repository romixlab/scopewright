//! What each of the system's file dialogs needs (FILE-8): a folder that is there, and a word when it did not open.
//!
//! On Linux without a desktop portal the dialog is a program started in that folder: where the folder is gone it does not start,
//! and rfd answers as for a dialog the person closed.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Within this time nobody sees a dialog and closes it: an answer without a file that comes sooner is of one that did not open.
const SEEN: Duration = Duration::from_millis(250);

/// Why nothing was picked where no dialog opened.
const NOT_OPENED: &str = if cfg!(target_os = "linux") {
    "The file dialog did not open. It comes from the desktop portal, or from the program zenity where there is no portal"
} else {
    "The file dialog did not open"
};

/// What the person picks in the dialog that `open` opens in `folder`, or in the nearest folder above it that is there, or where the
/// system says; `None` when they closed it. It looks at the disk, so run it off the frame.
///
/// # Errors
///
/// That the dialog did not open, in words.
pub async fn ask<T, D>(folder: Option<PathBuf>, open: impl FnOnce(Option<PathBuf>) -> D) -> Result<Option<T>, String>
where
    D: Future<Output = Option<T>>,
{
    let dialog = open(folder.as_deref().and_then(nearest));
    let since = Instant::now();
    let picked = dialog.await;
    told(picked, since.elapsed())
}

/// `folder`, or the nearest one above it that is there.
fn nearest(folder: &Path) -> Option<PathBuf> {
    let mut whole = folder.ancestors().filter(|above| above.is_absolute());
    whole.find(|above| above.is_dir()).map(Path::to_path_buf)
}

/// What a dialog that answered `picked` after `took` says.
fn told<T>(picked: Option<T>, took: Duration) -> Result<Option<T>, String> {
    if picked.is_none() && took < SEEN {
        return Err(NOT_OPENED.to_owned());
    }
    Ok(picked)
}

#[cfg(test)]
mod tests {
    use super::{NOT_OPENED, SEEN, ask, told};
    use futures_lite::future::{block_on, ready};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// The folder that a dialog asked for in `folder` opens in.
    fn opens_in(folder: &Path) -> Option<PathBuf> {
        let picked = block_on(ask(Some(folder.to_path_buf()), |folder| ready(Some(folder))));
        picked.expect("it opens").expect("it answers")
    }

    #[test]
    fn a_dialog_opens_in_the_nearest_folder_that_is_there() {
        let root = tempfile::tempdir().expect("a folder");
        let (kept, gone) = (root.path().join("runs"), root.path().join("runs/may/cold"));
        std::fs::create_dir_all(&gone).expect("made");
        assert_eq!(opens_in(&gone), Some(gone.clone()));
        std::fs::remove_dir_all(root.path().join("runs/may")).expect("removed");
        assert_eq!(opens_in(&gone), Some(kept.clone()), "two folders are gone");
        std::fs::remove_dir(&kept).expect("removed");
        std::fs::write(&kept, b"a file now").expect("written");
        assert_eq!(opens_in(&gone), Some(root.path().to_path_buf()), "a file is no folder");
        assert_eq!(opens_in(Path::new("runs/may")), None, "of the program's own folder nobody spoke");
    }

    #[test]
    fn a_dialog_that_did_not_open_is_told_apart_from_one_that_was_closed() {
        assert_eq!(told(None::<u8>, Duration::from_millis(5)), Err(NOT_OPENED.to_owned()));
        assert_eq!(told(None::<u8>, SEEN), Ok(None), "closed");
        assert_eq!(told(Some(1), Duration::ZERO), Ok(Some(1)));
    }
}
