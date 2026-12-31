//! The helper as it is installed on this PC, and which way it gets its rights.

use crate::Request;
use std::path::{Path, PathBuf};

/// The name of the program that opens a capture.
pub const HELPER: &str = "scopewright-capture";
/// The folder it is installed in.
pub const HELPER_FOLDER: &str = "usr/lib/scopewright";
/// The group whose members may start it where it has the rights itself.
pub const HELPER_GROUP: &str = "scopewright-capture";
/// Where polkit looks for the question it asks before it starts the helper.
pub const POLICY: &str = "usr/share/polkit-1/actions/tech.vhrd.scopewright.capture.policy";
/// The program of polkit that asks.
const ASKS: &str = "usr/bin/pkexec";

/// How the helper gets its rights on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The system asks for an administrator's password at each start.
    Asks,
    /// The helper has the rights itself, and the members of a group may start it.
    Group,
    /// The same, but this user is not in the group.
    NotInGroup,
    /// It is not installed, or not in a way that can be trusted.
    None,
}

impl Way {
    /// What a person has to know of it, in words: what is set up, what that lets other programs do, and what to do where a
    /// capture can't start.
    pub const fn about(self) -> &'static str {
        match self {
            Self::Asks => {
                "The system asks for an administrator's password at each start of a capture. No other program captures without it."
            }
            Self::Group => {
                "This PC lets you capture without a question. Every program you run can do so too, and read what all programs of \
                 this PC send and receive."
            }
            Self::NotInGroup => {
                "This PC lets the members of the group scopewright-capture capture, and you are not one. An administrator adds \
                 you to the group. Then sign in again."
            }
            Self::None => {
                "Captures need the program scopewright-capture with rights of its own, and this PC has none. An administrator \
                 installs it, as its README describes."
            }
        }
    }

    /// The program that starts a capture of `request`, and its arguments; `None` where nothing can.
    pub fn command(self, request: &Request) -> Option<(PathBuf, Vec<String>)> {
        let root = Path::new("/");
        let helper = root.join(HELPER_FOLDER).join(HELPER);
        let args = request.to_args();
        match self {
            Self::Group => Some((helper, args)),
            Self::Asks => {
                let helper = helper.to_string_lossy().into_owned();
                // without a desktop that shows the question it is no: a terminal is nobody's here
                let before = ["--disable-internal-agent".to_owned(), helper];
                Some((root.join(ASKS), before.into_iter().chain(args).collect()))
            }
            Self::NotInGroup | Self::None => None,
        }
    }
}

/// How the helper gets its rights here.
pub fn way() -> Way {
    #[cfg(target_os = "linux")]
    return linux::way_in(Path::new("/"), 0);
    #[cfg(not(target_os = "linux"))]
    Way::None
}

#[cfg(target_os = "linux")]
pub use linux::way_in;

#[cfg(target_os = "linux")]
mod linux {
    use super::{ASKS, HELPER, HELPER_FOLDER, POLICY, Way};
    use rustix::fs::{Access, access};
    use std::os::unix::fs::MetadataExt as _;
    use std::path::Path;

    /// The same of a system whose files lie in `root` and belong to the user `owner`.
    pub fn way_in(root: &Path, owner: u32) -> Way {
        let helper = root.join(HELPER_FOLDER).join(HELPER);
        // one that anybody else could have written gets no rights from here
        let trusted = std::fs::symlink_metadata(&helper).ok();
        let trusted = trusted.filter(|file| file.is_file() && file.uid() == owner && file.mode() & 0o022 == 0);
        let Some(file) = trusted else {
            return Way::None;
        };
        let is_for_group = file.mode() & 0o001 == 0;
        if is_for_group {
            return if access(&helper, Access::EXEC_OK).is_ok() {
                Way::Group
            } else {
                Way::NotInGroup
            };
        }
        let can_ask = [ASKS, POLICY].iter().all(|path| root.join(path).is_file());
        if can_ask { Way::Asks } else { Way::None }
    }
}
