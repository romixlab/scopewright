//! How a save reaches the person's files, and what the menu, the bottom bar and the notices say of it (PLAT-8, PLAT-6):
//! the desktop's save dialog, the browser's, or a download.

use sw_api::sw_session_api::SESSION_NAME_MAX;

/// Why a browser page has no save dialog, so it downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoDialog {
    /// The page came over plain http.
    PlainHttp,
    /// The browser has none that lets a page write a file.
    Browser,
}

impl NoDialog {
    /// Why, in words.
    pub fn why(self) -> &'static str {
        match self {
            Self::PlainHttp => "Browsers open a save dialog only for pages from https or localhost, and this page came over plain http.",
            Self::Browser => "This browser has no save dialog that a page can write a file with: Chromium browsers have one.",
        }
    }
}

/// How a save reaches the person's files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Saves {
    /// A save dialog of the system gives a path, which the app writes.
    #[default]
    Disk,
    /// The browser's save dialog gives a file, which the page writes again at each save.
    PageFile,
    /// Each save is a download, whose name the app asks for.
    Download(NoDialog),
}

impl Saves {
    /// Whether the app runs in a browser page.
    pub(crate) fn in_page(self) -> bool {
        self != Self::Disk
    }

    /// What Save does, for its tooltip.
    pub(crate) fn save_help(self) -> &'static str {
        match self {
            Self::Disk => {
                "Save the session where it was opened or saved; an untitled one asks for a name in the save dialog, in the projects folder"
            }
            Self::PageFile => {
                "Write the session to the file it was opened from or saved to; one without a file asks in the browser's save dialog"
            }
            Self::Download(NoDialog::PlainHttp) => {
                "Download the session under its name, a new file each time: browsers let only pages from https or localhost write a file again"
            }
            Self::Download(NoDialog::Browser) => {
                "Download the session under its name, a new file each time: this browser lets no page write a file again"
            }
        }
    }

    /// What Save as does, for its tooltip.
    pub(crate) fn save_as_help(self) -> &'static str {
        match self {
            Self::Disk => "Save the session under a name and in a folder you pick in the save dialog, and go on there; a recording goes on",
            Self::PageFile => "Save the session to a file you choose in the browser's save dialog, and go on there; a recording goes on",
            Self::Download(NoDialog::PlainHttp) => {
                "Ask for a name, then download the session: browsers open a save dialog only for pages from https or localhost"
            }
            Self::Download(NoDialog::Browser) => {
                "Ask for a name, then download the session: this browser has no save dialog that a page can write a file with"
            }
        }
    }

    /// The notice of a save to the new file `file`.
    pub(crate) fn told(self, file: &str) -> String {
        match self {
            Self::Disk => format!("Saved as {file}"),
            Self::PageFile => format!("Saved to {file}"),
            Self::Download(_) => format!("Downloaded {file}"),
        }
    }
}

/// The session a save of `api` is about, asked before it starts; `None` when it does not tell.
pub(crate) async fn session_of(api: &sw_api::Caller) -> Option<sw_api::sw_api_types::SessionId> {
    api.session().current(&api.cx()).await.ok().map(|info| info.id)
}

/// The extension of a project file, with its dot.
pub(crate) const EXTENSION: &str = ".wwt";

/// `file` without the extension of a project.
pub(crate) fn stem(file: &str) -> &str {
    let at = file.len().saturating_sub(EXTENSION.len());
    match file.split_at_checked(at) {
        Some((stem, end)) if end.eq_ignore_ascii_case(EXTENSION) => stem,
        _ => file,
    }
}

/// The project file named `typed`, its extension added when it lacks it.
///
/// # Errors
///
/// Why it is no name of a file on every system.
pub(crate) fn file_name(typed: &str) -> Result<String, String> {
    let name = stem(typed.trim()).trim_end();
    if name.is_empty() {
        return Err("Give the file a name".to_owned());
    }
    if name.starts_with('.') {
        return Err("A file's name does not start with a dot".to_owned());
    }
    if let Some(bad) = name.chars().find(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(format!("A file's name cannot hold {bad}"));
    }
    if name.chars().any(char::is_control) {
        return Err("A file's name cannot hold a control character".to_owned());
    }
    if name.len() > SESSION_NAME_MAX {
        return Err(format!("A project's name is at most {SESSION_NAME_MAX} bytes"));
    }
    Ok(format!("{name}{EXTENSION}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gets_the_extension_once() {
        assert_eq!(file_name(" bench 1 ").as_deref(), Ok("bench 1.wwt"));
        assert_eq!(file_name("bench.WWT").as_deref(), Ok("bench.wwt"));
        assert_eq!(file_name("v1.2").as_deref(), Ok("v1.2.wwt"));
        assert_eq!(file_name("Ä").as_deref(), Ok("Ä.wwt"));
    }

    #[test]
    fn what_is_no_file_name_says_why() {
        for (typed, why) in [
            ("  ", "a name"),
            (".wwt", "a name"),
            (".hidden", "dot"),
            ("a/b", "hold /"),
            ("a\\b", "hold \\"),
            ("what?", "hold ?"),
            ("a\tb", "control"),
        ] {
            let told = file_name(typed).expect_err(typed);
            assert!(told.contains(why), "{typed}: {told}");
        }
        assert!(file_name(&"x".repeat(SESSION_NAME_MAX)).is_ok());
        assert!(file_name(&"x".repeat(SESSION_NAME_MAX + 1)).is_err());
    }
}
