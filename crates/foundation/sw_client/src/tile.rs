//! What the app tells a program that runs in one of its tiles, through the environment (AI-27): the window and the token
//! that makes its calls the tile's agent's.

use crate::Window;
use std::ffi::OsString;

/// The environment variable with the number of the window whose tile a program runs in.
pub const WINDOW_VARIABLE: &str = "SCOPEWRIGHT_WINDOW";

/// The environment variable with the token of that tile.
pub const TILE_VARIABLE: &str = "SCOPEWRIGHT_TILE";

/// The environment variable of this name does not hold what the app puts there. The text never quotes the value: it may be most of a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VariableError(pub &'static str);

impl core::fmt::Display for VariableError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} is not as Scopewright set it: start the program again from its tile", self.0)
    }
}

impl core::error::Error for VariableError {}

/// What `read` makes of the environment variable `name`; `None` when it is not set.
///
/// # Errors
///
/// When it is set and `read` makes nothing of it.
pub fn variable<T>(name: &'static str, read: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, VariableError> {
    value(name, std::env::var_os(name), read)
}

/// What `read` makes of `text`, the value of the variable `name`. An empty one is not set, nor is the text `$NAME`: an
/// agent whose settings name the variable, as Gemini's do, hands that on where it runs in no tile.
///
/// # Errors
///
/// When it is set and `read` makes nothing of it.
pub fn value<T>(name: &'static str, text: Option<OsString>, read: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>, VariableError> {
    let is_set = |text: &OsString| !text.is_empty() && text.to_str().and_then(|text| text.strip_prefix('$')) != Some(name);
    let Some(text) = text.filter(is_set) else { return Ok(None) };
    text.to_str().and_then(read).map(Some).ok_or(VariableError(name))
}

/// Which window a program goes to and as whose agent: `given` is the window asked for, `own` that of the program's tile. The
/// `token` means nothing to another window than the tile's, so it is not told there.
pub fn addressed<T>(given: Option<Window>, (own, token): (Option<Window>, Option<T>)) -> (Option<Window>, Option<T>) {
    match given {
        Some(other) if own != Some(other) => (given, None),
        _ => (own, token),
    }
}

#[cfg(test)]
mod tests {
    use super::{TILE_VARIABLE, VariableError, WINDOW_VARIABLE, addressed, value};
    use crate::{TileToken, Window};

    const TOKEN: &str = "05050505050505050505050505050505";

    /// Where a program started with these values of its two variables goes, and as whose agent.
    fn started(window: &str, tile: &str) -> Result<(Option<Window>, Option<TileToken>), VariableError> {
        let own = value(WINDOW_VARIABLE, Some(window.into()), |text| text.parse().ok())?;
        Ok(addressed(None, (own, value(TILE_VARIABLE, Some(tile.into()), TileToken::parse)?)))
    }

    #[test]
    fn variables_left_as_their_names_or_empty_are_a_program_of_no_tile() {
        let plain = (None, None);
        let named = started("$SCOPEWRIGHT_WINDOW", "$SCOPEWRIGHT_TILE").expect("as Gemini hands them on");
        assert_eq!(named, plain);
        assert_eq!(started("", "").expect("not set"), plain);
        assert_eq!(started("$SCOPEWRIGHT_TILE", ""), Err(VariableError(WINDOW_VARIABLE)), "another variable's name");
        assert_eq!(started("", "0303"), Err(VariableError(TILE_VARIABLE)), "a token cut short");
    }

    #[test]
    fn the_token_goes_to_the_tiles_own_window_alone() {
        let (one, two) = (Window::new(1), Window::new(2));
        let token = TileToken::parse(TOKEN);
        assert_eq!(addressed(None, (two, token.clone())), (two, token.clone()));
        assert_eq!(addressed(two, (two, token.clone())), (two, token.clone()), "asked for by its number");
        assert_eq!(addressed(one, (two, token)), (one, None), "another window");
        assert_eq!(addressed(one, (None, None::<TileToken>)), (one, None), "a program of no tile");
    }
}
