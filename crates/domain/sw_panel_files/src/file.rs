//! Which files of a project are panels, and the last text of one that was good.

use std::sync::Arc;
use ww_panel::Bytes;
use ww_panel::limits::PROGRAM_DESCRIPTION_MAX;
use ww_panel_kdl::{Origin, PanelOwned, read};

/// The folder of the panels among the files of a project.
pub const FOLDER: &str = "files/panels/";

/// The end of the name of a panel's file.
pub const ENDING: &str = ".kdl";

/// The kind of the widget that shows a panel, for `layouts.open_widget`.
pub const WIDGET: &str = "panel-file";

/// The most bytes that are read of a panel's file: one more than its text may have, so that a longer one is refused by
/// the check and never cut.
pub const READ_MAX: Bytes<u32> = Bytes::new(4 * PROGRAM_DESCRIPTION_MAX.get() + 1);

/// The name of the panel whose file is at `path`, as the entries of a project are named; `None` for any other file.
///
/// ```
/// use sw_panel_files::file::name_of;
///
/// assert_eq!(name_of("files/panels/supply.kdl"), Some("supply"));
/// assert_eq!(name_of("files/poses/arm.kdl"), None);
/// ```
pub fn name_of(path: &str) -> Option<&str> {
    let name = path.strip_prefix(FOLDER)?.strip_suffix(ENDING)?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// The file of a panel: what it says now, or what it said last while it was good.
#[derive(Debug, Default)]
pub struct PanelFile {
    panel: Option<Arc<PanelOwned>>,
    /// What writes it.
    text: Option<String>,
    trouble: Option<String>,
}

impl PanelFile {
    /// Takes the bytes of the file. Those of no panel keep the last good one and set [Self::trouble]. Whether the panel
    /// is another one now.
    pub fn take(&mut self, bytes: &[u8]) -> bool {
        match parsed(bytes) {
            Ok((text, panel)) => {
                self.trouble = None;
                self.text = Some(text.to_owned());
                let is_other = self.panel.as_deref() != Some(&panel);
                if is_other {
                    self.panel = Some(Arc::new(panel));
                }
                is_other
            }
            Err(why) => {
                self.trouble = Some(why);
                false
            }
        }
    }

    /// The panel of the last good text.
    pub fn panel(&self) -> Option<&Arc<PanelOwned>> {
        self.panel.as_ref()
    }

    /// The last good text.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// What is wrong with the text the file has now, its line first: `line 2, column 33: ...`.
    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}

/// The text of `bytes` and the panel that it writes.
fn parsed(bytes: &[u8]) -> Result<(&str, PanelOwned), String> {
    let text = text_of(bytes).map_err(|line| format!("line {line}: {NO_TEXT}"))?;
    let panel = read(text, Origin::Program).map_err(|error| error.to_string())?;
    Ok((text, panel))
}

/// What is wrong with the bytes that are no text.
pub(crate) const NO_TEXT: &str = "the file is no UTF-8 text";

/// The text that `bytes` are, or the number of the line where they stop to be one.
pub(crate) fn text_of(bytes: &[u8]) -> Result<&str, usize> {
    std::str::from_utf8(bytes).map_err(|error| {
        let good = bytes.get(..error.valid_up_to()).unwrap_or_default();
        good.iter().filter(|byte| **byte == b'\n').count() + 1
    })
}

#[cfg(test)]
mod tests {
    use super::{PanelFile, name_of};

    const GOOD: &str = "panel p title=\"One\" words=1 {\n    text t says=\"Hello\"\n}\n";

    #[test]
    fn only_the_files_of_the_folder_are_panels() {
        assert_eq!(name_of("files/panels/supply.kdl"), Some("supply"));
        for other in [
            "files/panels/.kdl",
            "files/panels/a/b.kdl",
            "files/panels/supply.txt",
            "files/supply.kdl",
            "data/panels/supply.kdl",
        ] {
            assert_eq!(name_of(other), None, "{other}");
        }
    }

    #[test]
    fn a_bad_text_names_its_line_and_keeps_the_last_good_panel() {
        let mut file = PanelFile::default();
        assert!(file.take(GOOD.as_bytes()));
        assert!(!file.take(GOOD.as_bytes()), "the same text is the same panel");
        assert!(!file.take(GOOD.replace("text t", "words t").as_bytes()));
        let trouble = file.trouble().expect("the word is unknown");
        assert!(trouble.starts_with("line 2, "), "{trouble}");
        assert_eq!(file.panel().map(|panel| panel.title.as_str()), Some("One"));
        assert!(file.take(GOOD.replace("One", "Two").as_bytes()));
        assert_eq!(file.trouble(), None);
        assert_eq!(file.panel().map(|panel| panel.title.as_str()), Some("Two"));
    }

    #[test]
    fn a_file_that_is_no_text_names_its_line() {
        let mut file = PanelFile::default();
        assert!(!file.take(b"panel p {\n\xff\n}"));
        assert_eq!(file.trouble(), Some("line 2: the file is no UTF-8 text"));
    }
}
