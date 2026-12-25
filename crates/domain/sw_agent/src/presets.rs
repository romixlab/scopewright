//! The programs a tile offers to start.

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::Path;

/// What a tile runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// Claude Code.
    Claude,
    /// Codex CLI.
    Codex,
    /// Gemini CLI.
    Gemini,
    /// The person's login shell; it is not connected to the app.
    Shell,
    /// A command line the person types.
    Other,
}

impl Preset {
    /// Every preset, in the order the tile offers them.
    pub const ALL: [Self; 5] = [Self::Claude, Self::Codex, Self::Gemini, Self::Shell, Self::Other];

    /// Its name on a button and in a tile's title: "Claude".
    pub const fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Gemini => "Gemini",
            Self::Shell => "Shell",
            Self::Other => "Command",
        }
    }

    /// The program looked for in the folders of `PATH`; `None` where the person or the system names it.
    pub const fn program(self) -> Option<&'static str> {
        match self.published() {
            Some((program, _)) => Some(program),
            None => None,
        }
    }

    /// The page that tells how to install it.
    pub const fn install_page(self) -> Option<&'static str> {
        match self.published() {
            Some((_, page)) => Some(page),
            None => None,
        }
    }

    /// The program of an agent somebody publishes, and the page that tells how to install it.
    const fn published(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Claude => Some(("claude", "https://code.claude.com/docs/en/setup")),
            Self::Codex => Some(("codex", "https://developers.openai.com/codex/cli")),
            Self::Gemini => Some(("gemini", "https://github.com/google-gemini/gemini-cli")),
            Self::Shell | Self::Other => None,
        }
    }

    /// Whether it gets Scopewright's commands as it starts; Gemini does once it is connected by its button.
    pub const fn is_connected(self) -> bool {
        matches!(self, Self::Claude | Self::Codex | Self::Gemini)
    }
}

impl Preset {
    /// The names of the files its program reads by itself, in the folder it starts in and those above, and follows as
    /// instructions. Names in hidden folders and those a person sets up in the program are not among them.
    pub const fn instruction_files(self) -> &'static [&'static str] {
        match self {
            // https://code.claude.com/docs/en/memory
            Self::Claude => &["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md"],
            // https://developers.openai.com/codex/guides/agents-md
            Self::Codex => &["AGENTS.override.md", "AGENTS.md"],
            // https://geminicli.com/docs/cli/gemini-md/
            Self::Gemini => &["GEMINI.md"],
            Self::Shell | Self::Other => &[],
        }
    }
}

/// Whether the program of an agent reads the file of `path` by its name and follows it as instructions, on a disk that
/// knows no letter case too.
pub fn is_instructions(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    // upper case, as such a disk also takes the long s of old print for an s
    let upper = |text: &str| text.chars().flat_map(char::to_uppercase).collect::<String>();
    let name = upper(name);
    let mut files = Preset::ALL.iter().flat_map(|preset| preset.instruction_files());
    files.any(|file| upper(file) == name)
}

#[cfg(test)]
mod tests {
    use super::{Preset, is_instructions};
    use std::path::Path;

    #[test]
    fn the_files_agents_follow_are_known_in_any_letter_case() {
        for name in [
            "CLAUDE.md",
            "claude.MD",
            "Claude.Local.md",
            "agents.md",
            "AGENT\u{17f}.md",
            "AGENTS.override.md",
            "gemini.md",
        ] {
            assert!(is_instructions(&Path::new("notes").join(name)), "{name}");
        }
        for name in ["notes.md", "CLAUDE.txt", "CLAUDE", "my CLAUDE.md", "CLAUDE.md/notes.md", ""] {
            assert!(!is_instructions(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn an_agent_has_a_program_and_an_install_page() {
        for preset in Preset::ALL {
            assert_eq!(preset.program().is_some(), preset.install_page().is_some(), "{}", preset.name());
            assert_eq!(preset.program().is_some(), preset.is_connected(), "{}", preset.name());
        }
    }
}
