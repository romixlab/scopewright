//! When a panel reads its area again: on a timer, one read at a time, and at once after a command.

use std::time::Duration;
use ww_si::Millis;

/// The timer of a panel's reads.
#[derive(Debug, Clone)]
pub(crate) struct Refresh {
    every: Millis<u32>,
    due: Option<Millis<u64>>,
    reading: bool,
}

impl Refresh {
    /// Reads now, then `every` so long.
    pub(crate) fn new(every: Millis<u32>) -> Self {
        Self { every, due: None, reading: false }
    }

    /// Whether the panel reads now, for a call each frame; asks `ctx` for the frame of the next read. After `true` no
    /// other read is due until [Self::done].
    pub(crate) fn start(&mut self, ctx: &egui::Context) -> bool {
        let now = window_time(ctx);
        let start = !self.reading && self.due.is_none_or(|due| now >= due);
        if start {
            self.reading = true;
            self.due = Some(later(now, self.every));
        }
        if let Some(due) = self.due {
            ctx.request_repaint_after(due.saturating_sub(now).into());
        }
        start
    }

    /// The read ended, with its answer or without.
    pub(crate) fn done(&mut self) {
        self.reading = false;
    }

    /// Something changed: the next read is due at once.
    pub(crate) fn now(&mut self, ctx: &egui::Context) {
        self.due = None;
        ctx.request_repaint();
    }

    /// The next read is due `after` from now, unless one is sooner.
    pub(crate) fn within(&mut self, ctx: &egui::Context, after: Millis<u32>) {
        self.due = self.due.map(|due| due.min(later(window_time(ctx), after)));
        ctx.request_repaint_after(after.into());
    }
}

/// The time on the window's clock.
pub(crate) fn window_time(ctx: &egui::Context) -> Millis<u64> {
    let time = Duration::from_secs_f64(ctx.input(|i| i.time).max(0.0));
    Millis::new(u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
}

/// The time `after` past `at`.
pub(crate) fn later(at: Millis<u64>, after: Millis<u32>) -> Millis<u64> {
    at.saturating_add(Millis::new(after.get().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a frame at `at` seconds starts a read.
    fn frame(ctx: &egui::Context, refresh: &mut Refresh, at: f64) -> bool {
        let mut start = false;
        let input = egui::RawInput { time: Some(at), ..egui::RawInput::default() };
        let mut shown = ctx.run_ui(input, |ui| start = refresh.start(ui.ctx()));
        shown.textures_delta.clear();
        start
    }

    #[test]
    fn one_read_runs_at_a_time_and_a_change_brings_the_next_forward() {
        let ctx = egui::Context::default();
        let mut refresh = Refresh::new(Millis::new(1_000));
        assert!(frame(&ctx, &mut refresh, 0.0), "the first frame reads");
        assert!(!frame(&ctx, &mut refresh, 2.0), "the first read still runs");
        refresh.done();
        assert!(frame(&ctx, &mut refresh, 2.1), "overdue");
        refresh.done();
        assert!(!frame(&ctx, &mut refresh, 2.5), "not due yet");
        refresh.now(&ctx);
        assert!(frame(&ctx, &mut refresh, 2.6), "a command changed something");
        refresh.done();
        refresh.within(&ctx, Millis::new(200));
        assert!(!frame(&ctx, &mut refresh, 2.7), "not due yet");
        assert!(frame(&ctx, &mut refresh, 2.9), "sooner than its period");
    }
}
