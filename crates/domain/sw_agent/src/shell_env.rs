//! The environment of the person's login shell: an app started from the desktop has not the `PATH` a terminal has.
//!
//! The shell is asked once, off the UI's thread, for its variables between two markers. Its own output around them, such
//! as a greeting, is thrown away. Windows gives every program the same environment, so it asks nothing there.

use core::time::Duration;
use std::collections::HashMap;

/// How long the shell may take: then the app's own environment is used, and a notice says so.
pub const ENV_WAIT_MAX: Duration = Duration::from_secs(5);

/// The variables a program in a tile gets.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ShellEnv {
    /// By name.
    pub variables: HashMap<String, String>,
    /// Why it is the app's own environment instead of the login shell's.
    pub fallback: Option<ShellEnvError>,
}

impl core::fmt::Debug for ShellEnv {
    /// Without the values: an environment holds keys and passwords.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ShellEnv")
            .field("variables", &self.variables.len())
            .field("fallback", &self.fallback)
            .finish()
    }
}

/// Why the login shell did not say its environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEnvError {
    /// It took longer than [ENV_WAIT_MAX].
    TimedOut,
    /// It did not start.
    NotStarted,
    /// It printed no environment between the markers.
    Unread,
}

impl core::fmt::Display for ShellEnvError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TimedOut => write!(f, "the login shell took longer than {} s", ENV_WAIT_MAX.as_secs()),
            Self::NotStarted => f.write_str("the login shell did not start"),
            Self::Unread => f.write_str("the login shell printed no environment"),
        }
    }
}

impl core::error::Error for ShellEnvError {}

impl ShellEnv {
    /// The app's own environment, and why it is used; a variable that is not UTF-8 stays out.
    pub fn of_app(fallback: Option<ShellEnvError>) -> Self {
        let variables = std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
        Self { variables: variables.collect(), fallback }
    }

    /// Asks the person's login shell; blocks up to [ENV_WAIT_MAX], so never on the UI's thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ask() -> Self {
        // TODO(AI-26): `$SHELL -l -i -c` with the markers and `env -0`, killed after the wait; Windows asks nothing.
        Self::of_app(None)
    }
}

/// The variables in `output` between two lines `marker`, each ended by a zero byte.
///
/// # Errors
///
/// [ShellEnvError::Unread] when a marker is missing or nothing lies between.
pub fn parse(output: &[u8], marker: &str) -> Result<HashMap<String, String>, ShellEnvError> {
    let text = String::from_utf8_lossy(output);
    let (_greeting, rest) = text.split_once(marker).ok_or(ShellEnvError::Unread)?;
    let (between, _farewell) = rest.split_once(marker).ok_or(ShellEnvError::Unread)?;
    let pairs = between.split('\0').filter_map(|pair| pair.trim_start_matches('\n').split_once('='));
    let variables: HashMap<String, String> = pairs.map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
    if variables.is_empty() {
        Err(ShellEnvError::Unread)
    } else {
        Ok(variables)
    }
}

#[cfg(test)]
mod tests {
    use super::{ShellEnvError, parse};

    #[test]
    fn a_greeting_around_the_markers_is_left_out() {
        let output = b"welcome A=1\n--m--\nPATH=/bin:/usr/bin\0TEXT=two\nlines=yes\0--m--\nbye";
        let read = parse(output, "--m--").expect("two markers");
        assert_eq!(read.get("PATH").map(String::as_str), Some("/bin:/usr/bin"));
        assert_eq!(read.get("TEXT").map(String::as_str), Some("two\nlines=yes"));
        assert_eq!(read.len(), 2);
        assert_eq!(parse(b"A=1", "--m--"), Err(ShellEnvError::Unread));
    }
}
