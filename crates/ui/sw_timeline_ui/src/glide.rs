//! Where the timeline goes by itself. It opens on the span of its session's recordings ([open], PLAT-8), an opened
//! demo's scenes as any project's (PLAT-60). It glides to the files File, Import read (FILE-5): the app gives their
//! runs ([glide_to_runs]), and the active timeline fits the span they cover together, over the theme's glide.

use core::time::Duration;
use eventfull_timeline::active;
use eventfull_timeline::theme::Theme;
use eventfull_view::{ViewContext, ViewState};
use sw_api_types::{RunId, SessionTime};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::across::Across;

/// Most runs waiting for a timeline to glide to them; the app gives at most a few per frame.
const RUNS_MAX: usize = 64;

/// The runs given and not taken yet, one list for the app's windows.
#[derive(Default)]
struct Waiting(Vec<RunId>);

/// Gives the timelines `runs` to glide to: the active one fits the span they cover with the runs given before it.
/// Past 64 waiting, the oldest are not glided to.
pub fn glide_to_runs(ctx: &egui::Context, runs: &[RunId]) {
    if runs.is_empty() {
        return;
    }
    Across::of(ctx).change(|Waiting(waiting)| {
        waiting.extend(runs);
        let over = waiting.len().saturating_sub(RUNS_MAX);
        waiting.drain(..over);
    });
}

/// Puts `view`, new, on the recordings of `commands`' session, as an opened project shows them, and links it to
/// `context` with a window and a playhead of its own: where the context has a window, as of the timeline active
/// beside it, `view` starts there instead. A session that records keeps the live window.
pub(crate) fn open(view: &mut ViewState, commands: &Commands, context: &ViewContext) -> Result<(), String> {
    let recorded = if commands.records() { None } else { commands.runs_span() };
    if let Some(span) = recorded.and_then(|(start, end)| TickSpan::new(Tick(start.raw()), Tick(end.raw()))) {
        view.set_glide_length(Duration::ZERO);
        view.fit(span).map_err(|e| e.to_string())?;
    }
    view.set_own_place(true);
    view.link(context).map_err(|e| e.to_string())
}

/// The spans of the runs given and not taken yet that the session of `commands` lists; they are taken. A run of another
/// session waits for the timeline of its own, in whichever window.
fn take(ctx: &egui::Context, commands: &Commands) -> Vec<(SessionTime, SessionTime)> {
    let across = Across::of(ctx);
    let waiting = across.show(ctx, |Waiting(waiting)| waiting.clone());
    let own = waiting.into_iter().filter_map(|run| Some((run, commands.run_span(run)?)));
    let (runs, spans): (Vec<_>, Vec<_>) = own.unzip();
    if !runs.is_empty() {
        across.with(|Waiting(waiting)| waiting.retain(|run| !runs.contains(run)));
    }
    spans
}

impl crate::drawn::Drawn {
    /// Starts a glide to the span the runs given cover, of those `commands`' session lists, as long as `theme` says:
    /// the active timeline of the window alone.
    pub(crate) fn glide_to_given(&mut self, ctx: &egui::Context, commands: &Commands, theme: &Theme) -> Result<(), String> {
        if active::active(ctx).is_some_and(|id| id != self.timeline.id()) {
            return Ok(());
        }
        let Some((start, end)) = take(ctx, commands).into_iter().reduce(|(s0, e0), (s1, e1)| (s0.min(s1), e0.max(e1))) else {
            return Ok(());
        };
        let Some(span) = TickSpan::new(Tick(start.raw()), Tick(end.raw())) else {
            return Ok(());
        };
        self.view.set_glide_length(theme.motion.glide);
        self.view.fit(span).map_err(|e| e.to_string())
    }
}
