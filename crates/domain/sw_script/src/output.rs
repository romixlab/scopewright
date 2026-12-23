//! What a run printed.

use crate::limits::Limits;
use std::collections::VecDeque;
use sw_api_types::SessionTime;
use sw_script_api::{LINE_MAX, LINES_PAGE_MAX, OutputLineOwned, OutputPageOwned};
use ww_api::prelude::MaxLen;
use ww_si::units::Line;
use ww_si::{Count, Index};

/// The lines of a run: the newest are kept, all are counted.
#[derive(Debug)]
pub struct Output {
    lines: VecDeque<(SessionTime, String)>,
    printed: Count<Line, u32>,
    limits: Limits,
}

/// How many lines, as an index into them.
fn length(lines: impl ExactSizeIterator) -> u32 {
    u32::try_from(lines.len()).unwrap_or(u32::MAX)
}

/// `text` cut to `max` bytes, at a character.
pub(crate) fn clipped(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

impl Output {
    /// No lines yet, kept within `limits`.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self { lines: VecDeque::new(), printed: Count::new(0), limits }
    }

    /// Adds `text`, printed at `at`, each of its lines on its own and cut to the longest.
    pub fn print(&mut self, at: SessionTime, text: &str) {
        let line_max = usize::try_from(self.limits.line_max.get()).unwrap_or(LINE_MAX).min(LINE_MAX);
        let lines_max = usize::try_from(self.limits.lines_max.get()).unwrap_or(usize::MAX);
        for line in text.split('\n') {
            while self.lines.len() >= lines_max.max(1) {
                self.lines.pop_front();
            }
            self.lines.push_back((at, clipped(line.trim_end_matches('\r'), line_max).to_owned()));
            self.printed = Count::new(self.printed.get().saturating_add(1));
        }
    }

    /// The lines printed, also those no longer kept.
    #[must_use]
    pub fn printed(&self) -> Count<Line, u32> {
        self.printed
    }

    /// At most `limit` lines from `from` on, of those still kept.
    #[must_use]
    pub fn page(&self, from: Index<Line, u32>, limit: u16) -> OutputPageOwned {
        let first = self.printed.get().saturating_sub(length(self.lines.iter()));
        let start = from.get().max(first);
        let limit = usize::from(limit).clamp(1, LINES_PAGE_MAX);
        let skipped = usize::try_from(start - first).unwrap_or(usize::MAX);
        let lines: Vec<_> = (start..)
            .zip(self.lines.iter().skip(skipped))
            .take(limit)
            .map(|(line, kept)| owned(line, kept))
            .collect();
        let next = start.saturating_add(length(lines.iter()));
        OutputPageOwned {
            next: (next < self.printed.get()).then(|| Index::new(next)),
            lines: MaxLen::new(lines).expect("at most LINES_PAGE_MAX lines were taken"),
        }
    }
}

// spirit-level: allow(exact-units-plain-number) the number of a line, which becomes an Index at once
fn owned(line: u32, (at, text): &(SessionTime, String)) -> OutputLineOwned {
    OutputLineOwned {
        line: Index::new(line),
        at: *at,
        text: MaxLen::new(text.clone()).expect("a line is cut to LINE_MAX as it is printed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Nanos;

    fn at() -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    #[test]
    fn the_newest_lines_are_kept_and_all_are_counted() {
        let mut output = Output::new(Limits { lines_max: Count::new(3), ..Limits::default() });
        output.print(at(), "a\nb\r\nc\nd\ne");
        let page = output.page(Index::new(0), 2);
        let lines: Vec<_> = page.lines.iter().map(|line| (line.line.get(), line.text.as_str())).collect();
        assert_eq!(lines, [(2, "c"), (3, "d")], "the first two are no longer kept");
        assert_eq!((output.printed().get(), page.next.map(Index::get)), (5, Some(4)));
        assert_eq!(output.page(Index::new(5), 9).next, None, "nothing after the last");
    }

    #[test]
    fn a_long_line_is_cut_at_a_character() {
        let mut output = Output::new(Limits { line_max: Count::new(3), ..Limits::default() });
        output.print(at(), "aäää");
        assert_eq!(output.page(Index::new(0), 1).lines[0].text.as_str(), "aä");
    }
}
