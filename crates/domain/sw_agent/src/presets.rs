//! The programs a tile offers to start.

use serde::{Deserialize, Serialize};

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

#[cfg(test)]
mod tests {
    use super::Preset;

    #[test]
    fn an_agent_has_a_program_and_an_install_page() {
        for preset in Preset::ALL {
            assert_eq!(preset.program().is_some(), preset.install_page().is_some(), "{}", preset.name());
            assert_eq!(preset.program().is_some(), preset.is_connected(), "{}", preset.name());
        }
    }
}
