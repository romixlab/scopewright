//! The texts of analyses and decoders this person, or an agent of theirs, wrote or ran on this PC. A script that came
//! with someone else's project is not among them and waits for a first run.

use std::collections::VecDeque;

/// Most texts remembered; the oldest goes first, and then waits for a run again.
pub const KNOWN_MAX: usize = 256;

/// The texts known on this PC. The app keeps them apart from every project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known(VecDeque<String>);

impl Known {
    /// Remembers `text`, which the person or an agent of theirs wrote or ran.
    pub fn add(&mut self, text: &str) {
        self.0.retain(|known| known != text);
        while self.0.len() >= KNOWN_MAX {
            self.0.pop_front();
        }
        self.0.push_back(text.to_owned());
    }

    /// Whether `text` may run by itself when its input grows.
    #[must_use]
    pub fn holds(&self, text: &str) -> bool {
        self.0.iter().any(|known| known == text)
    }
}
