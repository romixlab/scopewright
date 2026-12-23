//! The tile's title: the program's name and what it does now (AI-25).

use sw_agent::Phase;
use ve_terminal::{Report, Status};

/// What the title shows of a program.
#[derive(Debug, Default)]
pub(crate) struct Title {
    phase: Option<Phase>,
}

/// What the tile does with a report beside its title.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Told {
    /// Nothing.
    Nothing,
    /// The program put this text on the clipboard: the tile does, and says who did.
    Clipboard(String),
}

impl Title {
    /// Takes in what the program said of itself.
    pub(crate) fn take(&mut self, report: Report) -> Told {
        match report {
            Report::Status(status) => self.phase = phase(&status).or(self.phase),
            Report::Clipboard(text) => return Told::Clipboard(text),
            // TODO(AI-25): without a status of its own, the bell and a notice mean Waiting or Done, and calls Working.
            Report::Answer(_) | Report::Title(_) | Report::Bell | Report::Notice(_) => {}
        }
        Told::Nothing
    }

    /// What the program does, when it said so.
    pub(crate) const fn phase(&self) -> Option<Phase> {
        self.phase
    }

    /// The title of the tile called `name`: "Claude 2, working".
    pub(crate) fn text(&self, name: &str) -> String {
        match self.phase {
            None | Some(Phase::Idle) => name.to_owned(),
            Some(Phase::Working) => format!("{name}, working"),
            Some(Phase::Waiting) => format!("{name}, waiting for you"),
            Some(Phase::Done) => format!("{name}, done"),
        }
    }
}

/// The phase in `status`; `None` when it tells only a text.
fn phase(status: &Status) -> Option<Phase> {
    use ve_terminal::Phase as Said;
    status.phase.map(|phase| match phase {
        Said::Idle => Phase::Idle,
        Said::Working => Phase::Working,
        Said::Blocked | Said::Error => Phase::Waiting,
        Said::Done => Phase::Done,
    })
}

#[cfg(test)]
mod tests {
    use super::{Title, Told};
    use ve_terminal::{Phase, Report, Status};

    #[test]
    fn the_title_says_what_the_program_does() {
        let mut title = Title::default();
        assert_eq!(title.text("Claude 2"), "Claude 2");
        let working = Status { phase: Some(Phase::Working), text: String::new() };
        assert_eq!(title.take(Report::Status(working)), Told::Nothing);
        assert_eq!(title.text("Claude 2"), "Claude 2, working");
    }
}
