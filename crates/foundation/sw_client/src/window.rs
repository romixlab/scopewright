//! Which window an agent reaches: each running window of a user listens on a socket of its own, by number.

use core::num::NonZeroU8;
use std::io;
use std::path::{Path, PathBuf};

/// Most windows of one user that listen at once.
pub const WINDOWS_MAX: u8 = 8;

/// The number of a window, from 1 to [WINDOWS_MAX]: the lowest one free when it opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Window(NonZeroU8);

impl Window {
    /// Window `number`; `None` when there can be none.
    pub fn new(number: u8) -> Option<Self> {
        NonZeroU8::new(number).filter(|number| number.get() <= WINDOWS_MAX).map(Self)
    }

    /// Every number a window can have, the lowest first.
    pub fn all() -> impl Iterator<Item = Self> {
        (1..=WINDOWS_MAX).filter_map(Self::new)
    }

    /// The number.
    pub const fn number(self) -> u8 {
        self.0.get()
    }

    /// The window's socket of MCP in `dir`; on Windows its pipe is named after this path.
    pub fn socket(self, dir: &Path) -> PathBuf {
        dir.join(format!("mcp_{self}.sock"))
    }

    /// The window's socket of the command API in `dir`, beside the one of MCP (SCR-3).
    pub fn api_socket(self, dir: &Path) -> PathBuf {
        dir.join(format!("api_{self}.sock"))
    }

    /// The file a window holds locked while its sockets are its own.
    pub fn lock(self, dir: &Path) -> PathBuf {
        dir.join(format!("mcp_{self}.lock"))
    }
}

impl core::fmt::Display for Window {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The text is no window's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowError;

impl core::fmt::Display for WindowError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "a window's number is 1 to {WINDOWS_MAX}")
    }
}

impl core::error::Error for WindowError {}

impl core::str::FromStr for Window {
    type Err = WindowError;

    fn from_str(text: &str) -> Result<Self, WindowError> {
        text.parse().ok().and_then(Self::new).ok_or(WindowError)
    }
}

/// The folder of this user's sockets: `scopewright` in wire_weaver's runtime folder, `$XDG_RUNTIME_DIR/ww` on Linux.
///
/// # Errors
///
/// When the runtime folder cannot be made, or belongs to someone else.
pub fn socket_dir() -> io::Result<PathBuf> {
    Ok(ww_local_socket::runtime_dir()?.join("scopewright"))
}

/// The windows with a socket in `dir`. One that crashed may still be among them: only a connection tells.
pub fn running(dir: &Path) -> Vec<Window> {
    Window::all().filter(|window| ww_local_socket::exists(&window.socket(dir))).collect()
}

#[cfg(test)]
mod tests {
    use super::{WINDOWS_MAX, Window, WindowError};

    #[test]
    fn a_windows_number_is_1_to_8() {
        assert_eq!(Window::all().count(), usize::from(WINDOWS_MAX));
        assert_eq!("2".parse(), Ok(Window::new(2).expect("in range")));
        for wrong in ["0", "9", "-1", "", "one", "1/../../x"] {
            assert_eq!(wrong.parse::<Window>(), Err(WindowError), "{wrong}");
        }
    }
}
