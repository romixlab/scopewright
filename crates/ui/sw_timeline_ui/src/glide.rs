//! Where the timeline goes by itself. It opens on the span of its session's recordings ([open], PLAT-8). It glides to
//! the files File, Import read (FILE-5): the app gives their runs ([glide_to_runs]), and the active timeline fits
//! the span they cover together, over the theme's glide. An opened demo's scenes it glides to all together
//! ([glide_to_session], PLAT-60).

use core::time::Duration;
use eventfull_timeline::active;
use eventfull_timeline::theme::Theme;
use eventfull_view::{ViewContext, ViewState};
use sw_api_types::RunId;
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;

/// Most runs waiting for a timeline to glide to them; the app gives at most a few per frame.
const RUNS_MAX: usize = 64;

/// The runs given and not taken yet, one list for the app's windows.
fn runs_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::glide_runs")
}

/// Gives the timelines `runs` to glide to: the active one fits the span they cover with the runs given before it.
/// Past 64 waiting, the rest are not glided to.
pub fn glide_to_runs(ctx: &egui::Context, runs: &[RunId]) {
    if runs.is_empty() {
        return;
    }
    ctx.data_mut(|data| {
        let waiting = data.get_temp_mut_or_default::<Vec<RunId>>(runs_id());
        let room = RUNS_MAX.saturating_sub(waiting.len());
        waiting.extend(runs.iter().copied().take(room));
    });
}

/// Where the ask to glide to every run of the session drawn next is kept.
fn session_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::glide_session")
}

/// Asks the active timeline to glide to every closed run of its session, as to an opened demo's scenes.
pub fn glide_to_session(ctx: &egui::Context) {
    ctx.data_mut(|data| data.insert_temp(session_id(), true));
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

/// The runs given and not taken yet; they are taken.
fn take(ctx: &egui::Context) -> Vec<RunId> {
    ctx.data_mut(|data| data.remove_temp::<Vec<RunId>>(runs_id())).unwrap_or_default()
}

impl crate::drawn::Drawn {
    /// Starts a glide to the span the runs given cover, of those `commands`' session lists, as long as `theme` says:
    /// the active timeline of the window alone.
    pub(crate) fn glide_to_given(&mut self, ctx: &egui::Context, commands: &Commands, theme: &Theme) -> Result<(), String> {
        if active::active(ctx).is_some_and(|id| id != self.timeline.id()) {
            return Ok(());
        }
        let session = ctx.data_mut(|data| data.remove_temp::<bool>(session_id())).unwrap_or_default();
        let session = session.then(|| commands.runs_span()).flatten();
        let spans = take(ctx).into_iter().filter_map(|run| commands.run_span(run)).chain(session);
        let Some((start, end)) = spans.reduce(|(s0, e0), (s1, e1)| (s0.min(s1), e0.max(e1))) else {
            return Ok(());
        };
        let Some(span) = TickSpan::new(Tick(start.raw()), Tick(end.raw())) else {
            return Ok(());
        };
        self.view.set_glide_length(theme.motion.glide);
        self.view.fit(span).map_err(|e| e.to_string())
    }
}
