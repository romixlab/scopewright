//! What the command line gives the window to open: a file, or a link to a place in a recording (PLAT-86).
//!
//! The system starts the app with a `scopewright:` address that a browser, a chat or a mail was given, so a link stands alone:
//! whoever made it can add no option, however the system splits it.

use scopewright::App;
use std::ffi::OsString;
use std::path::PathBuf;

/// What the window opens as it starts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Given {
    /// A file.
    File(PathBuf),
    /// A link, good or bad: the window says what is wrong with it.
    Link(String),
}

impl Given {
    /// What `file` of the command line is; `None` without one.
    ///
    /// # Errors
    ///
    /// In words, when it names no file.
    pub(crate) fn of(file: Option<PathBuf>) -> Result<Option<Self>, String> {
        let Some(file) = file else { return Ok(None) };
        if let Some(link) = file.to_str().filter(|text| sw_address::is_address(text)) {
            return Ok(Some(Self::Link(link.to_owned())));
        }
        if !file.is_file() {
            return Err(format!("there is no file {}: for the commands, see scopewright --help", file.display()));
        }
        Ok(Some(Self::File(file)))
    }

    /// Opens it in `app`.
    pub(crate) fn open(self, app: &mut App) {
        match self {
            // absolute: Recent and the note of an ended desktop name it to later starts
            Self::File(file) => app.open_file(std::path::absolute(&file).unwrap_or(file)),
            Self::Link(link) => app.open_link(&link),
        }
    }
}

/// Checks that a link among `args`, those after the program's name, stands alone.
///
/// # Errors
///
/// In words, when anything stands beside one.
pub(crate) fn alone(args: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<OsString> = args.into_iter().collect();
    let has_link = args.iter().any(|arg| sw_address::is_address(&arg.to_string_lossy()));
    if has_link && args.len() > 1 {
        return Err("a link stands alone on the command line: scopewright LINK".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Given, alone};
    use std::ffi::OsString;
    use std::path::PathBuf;

    const LINK: &str = "scopewright:place?v=1&project=00000000000000000000000000000001";

    fn checked(args: &[&str]) -> Result<(), String> {
        alone(args.iter().map(OsString::from))
    }

    #[test]
    fn a_link_stands_alone() {
        checked(&[LINK]).expect("alone");
        checked(&["--set", "mcp.socket=false", "bench.wwt"]).expect("no link");
        for args in [
            &[LINK, "--set", "mcp.socket=true"][..],
            &["--config", "x.toml", LINK],
            &["SCOPEWRIGHT:place?x", "--data", "/tmp/x"],
            &["export", LINK],
            &["--", LINK],
        ] {
            checked(args).expect_err("something stands beside it");
        }
    }

    #[test]
    fn a_link_is_no_file_and_a_missing_file_is_refused() {
        assert_eq!(Given::of(Some(PathBuf::from(LINK))), Ok(Some(Given::Link(LINK.to_owned()))));
        assert_eq!(Given::of(None), Ok(None));
        let root = tempfile::tempdir().expect("a scratch folder");
        let file = root.path().join("bench.wwt");
        Given::of(Some(file.clone())).expect_err("it is not there");
        std::fs::write(&file, "").expect("written");
        assert_eq!(Given::of(Some(file.clone())), Ok(Some(Given::File(file))));
    }
}
