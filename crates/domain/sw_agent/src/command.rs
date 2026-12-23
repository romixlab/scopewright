//! The command line of each preset, with Scopewright's MCP server where the program takes it as an argument.

use crate::{Preset, TILE_VARIABLE, Token, WINDOW_VARIABLE};
use std::path::{Path, PathBuf};

/// Which conversation of the agent the program goes on with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversation {
    /// A new one, under this id where the program takes one (Claude: a UUID).
    New(String),
    /// The one of this id; `None` takes the program's last one of the folder, or its own list to pick from.
    Resume(Option<String>),
}

/// What a tile starts.
#[derive(Debug, Clone, Copy)]
pub struct Launch<'a> {
    /// The preset.
    pub preset: Preset,
    /// The file found for it ([crate::find]), or the first word of the command line the person typed.
    pub program: &'a Path,
    /// The rest of the command line the person typed; empty for the other presets.
    pub typed: &'a [String],
    /// The app's own program, which `mcp` makes the agent's server.
    pub app: &'a Path,
    /// The number of the app's window that takes agents; `None` while none does.
    pub window: Option<u8>,
    /// The tile's token.
    pub token: &'a Token,
    /// The conversation.
    pub conversation: &'a Conversation,
}

/// A program to run, its arguments, and the variables it gets beside the shell's.
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    /// The file to run.
    pub program: PathBuf,
    /// Its arguments; never the token.
    pub args: Vec<String>,
    /// The variables beside the environment's, by name.
    pub env: Vec<(String, String)>,
}

impl core::fmt::Debug for Command {
    /// Without the values of the variables: one is the token.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("Command")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("env", &names)
            .finish()
    }
}

/// The command of `launch`.
pub fn command(launch: &Launch<'_>) -> Command {
    // TODO(AI-26): each preset's own arguments: Claude's `--mcp-config` and `--session-id` or `--resume`, Codex's
    // `-c mcp_servers.scopewright...` and `resume`, Gemini's `--resume`. No argument may change trust or permissions.
    let window = launch.window.map(|window| (WINDOW_VARIABLE.to_owned(), window.to_string()));
    let tile = launch.preset.is_connected() || launch.preset == Preset::Other;
    let token = tile.then(|| (TILE_VARIABLE.to_owned(), launch.token.to_text()));
    Command {
        program: launch.program.to_owned(),
        args: launch.typed.to_vec(),
        env: window.into_iter().chain(token).collect(),
    }
}

/// The command that adds Scopewright to Gemini's own MCP servers, which the person sees and starts by a button: `gemini`
/// takes no server as an argument. It names the variables, never their values, and never `--trust`.
pub fn connect_gemini(gemini: &Path, app: &Path) -> Command {
    let args = [
        "mcp",
        "add",
        "-s",
        "user",
        "-e",
        "SCOPEWRIGHT_WINDOW=$SCOPEWRIGHT_WINDOW",
        "-e",
        "SCOPEWRIGHT_TILE=$SCOPEWRIGHT_TILE",
    ];
    let mut args: Vec<String> = args.map(str::to_owned).to_vec();
    args.extend(["scopewright".to_owned(), app.display().to_string(), "mcp".to_owned()]);
    Command { program: gemini.to_owned(), args, env: Vec::new() }
}

/// Why a typed command line is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitError {
    /// Nothing was typed.
    Empty,
    /// A quote is not closed.
    OpenQuote,
}

impl core::fmt::Display for SplitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Empty => "type a program and its arguments",
            Self::OpenQuote => "a quote is not closed",
        })
    }
}

impl core::error::Error for SplitError {}

/// The words of a typed command line: split at spaces, with single and double quotes around a word with spaces. No
/// shell reads it: `$HOME`, `*` and `|` stay as they are.
///
/// # Errors
///
/// [SplitError] for an empty line or an open quote.
pub fn split(text: &str) -> Result<Vec<String>, SplitError> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in text.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            Some(_) | None => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(SplitError::OpenQuote);
    }
    words.extend(word);
    if words.is_empty() { Err(SplitError::Empty) } else { Ok(words) }
}

#[cfg(test)]
mod tests {
    use super::{SplitError, connect_gemini, split};
    use std::path::Path;

    #[test]
    fn quotes_hold_a_word_together_and_no_shell_reads_it() {
        assert_eq!(split(r#"aider --model "a b" '' $HOME"#).expect("words"), ["aider", "--model", "a b", "", "$HOME"]);
        assert_eq!(split("  "), Err(SplitError::Empty));
        assert_eq!(split("a 'b"), Err(SplitError::OpenQuote));
    }

    #[test]
    fn connecting_gemini_changes_no_trust() {
        let command = connect_gemini(Path::new("gemini"), Path::new("/opt/scopewright"));
        assert!(!command.args.iter().any(|arg| arg.contains("trust")), "{command:?}");
        assert!(command.args.ends_with(&["scopewright".to_owned(), "/opt/scopewright".to_owned(), "mcp".to_owned()]));
    }
}
