//! What is said beside the data: the progress on a terminal, and lines on the standard error.

use core::cell::RefCell;
use core::fmt::Display;
use std::io::{IsTerminal as _, Write};
use std::path::Path;
use std::time::{Duration, Instant};
use sw_export::Progress;
use vc_ui::{Paint, Untrusted, Warning, error_line};

/// How often the progress is drawn at most.
const EVERY: Duration = Duration::from_millis(100);
/// Back to the start of the line, and the line cleared.
const CLEAR: &str = "\r\x1b[K";

/// The command that writes a track, as the Agents panel lists it.
const EXPORT: &str = "scopewright export";

/// The standard error of a command: an export, or another that reads a project.
pub(super) struct Told<'a> {
    /// What the Agents panel of a window lists the command as.
    command: &'static str,
    err: RefCell<&'a mut dyn Write>,
    /// Whether the progress is drawn: only where a person looks at a terminal.
    is_live: bool,
    /// When the progress was last drawn; `None` while it is not on the screen.
    drawn: RefCell<Option<Instant>>,
}

impl<'a> Told<'a> {
    /// That of an export.
    pub(super) fn new(err: &'a mut dyn Write) -> Self {
        Self::of(EXPORT, err)
    }

    /// That of `command`.
    pub(super) fn of(command: &'static str, err: &'a mut dyn Write) -> Self {
        Self {
            command,
            err: RefCell::new(err),
            is_live: std::io::stderr().is_terminal(),
            drawn: RefCell::new(None),
        }
    }

    /// What the Agents panel of a window lists the command as.
    pub(super) const fn command(&self) -> &'static str {
        self.command
    }

    /// Draws how far the export is, over what was drawn before.
    pub(super) fn progress(&self, now: impl Display) {
        let is_due = self.drawn.borrow().is_none_or(|last| last.elapsed() >= EVERY);
        if !self.is_live || !is_due {
            return;
        }
        *self.drawn.borrow_mut() = Some(Instant::now());
        let mut err = self.err.borrow_mut();
        // the export goes on without its progress
        let _unseen = write!(err, "{CLEAR}{now}").and_then(|()| err.flush());
    }

    /// Takes the progress off the screen.
    pub(super) fn clear(&self) {
        if self.drawn.borrow_mut().take().is_some() {
            let _unseen = write!(self.err.borrow_mut(), "{CLEAR}");
        }
    }

    /// Says `line`, a text of this program or an escaped one.
    pub(super) fn say(&self, line: impl Display) {
        self.clear();
        let _unseen = writeln!(self.err.borrow_mut(), "{line}");
    }

    /// Says that `file` is written.
    pub(super) fn wrote(&self, file: &Path) {
        self.say(format_args!("written to {}", Untrusted(&file.to_string_lossy())));
    }

    /// Warns of `what`, which a file or the app may have written.
    pub(super) fn warn(&self, what: &str) {
        self.say(error_line("scopewright", &Warning(what.to_owned()), Paint::stderr()));
    }
}

/// `progress` of an export in words.
pub(super) fn far(progress: Progress) -> String {
    if let Some(done) = progress.end_permille {
        return format!("finishing {}.{} %", done / 10, done % 10);
    }
    match progress.total.filter(|total| *total > 0) {
        Some(total) => {
            let done = u128::from(progress.rows.min(total)) * 1000 / u128::from(total);
            format!("{}.{} %, {} of {total} rows", done / 10, done % 10, progress.rows)
        }
        None => format!("{} rows", progress.rows),
    }
}

#[cfg(test)]
mod tests {
    use super::far;
    use sw_export::Progress;

    #[test]
    fn the_progress_is_told_in_parts_where_the_whole_is_known() {
        let of = |rows, total, end_permille| far(Progress { rows, total, end_permille });
        assert_eq!(of(250, Some(1000), None), "25.0 %, 250 of 1000 rows");
        assert_eq!(of(250, None, None), "250 rows");
        assert_eq!(of(0, Some(0), None), "0 rows");
        assert_eq!(of(1000, Some(1000), Some(505)), "finishing 50.5 %");
    }
}
