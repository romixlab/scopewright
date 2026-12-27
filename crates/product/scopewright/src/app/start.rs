//! What the start of the app gives the session: the settings read from their files.

use sw_commands::Commands;
use ve_app::Shell;
use ve_basics::StartupGuard;
use ve_dash::{Message, MessageHandle};
use ve_native::WindowCx;
use ve_theme::Tone;

use crate::arrange::Arrangements;
use crate::pictures::Pictures;
use crate::report::Reports;
use crate::settings::Layered;

/// Gives `commands` what lays tiles out, takes pictures and makes reports in the windows of `cc`.
pub(super) fn give_desks(cc: &WindowCx<'_>, commands: &Commands) -> (Arrangements, Pictures, Reports) {
    let (arrangements, arranger) = Arrangements::new(&cc.egui_ctx);
    commands.use_arranger(arranger);
    let (pictures, photographer) = Pictures::new(&cc.egui_ctx, cc.render_state.clone());
    commands.use_photographer(photographer);
    let (reports, desk) = Reports::new(&cc.egui_ctx, cc.render_state.clone());
    commands.use_report_desk(desk);
    (arrangements, pictures, reports)
}

/// Gives `commands` the settings of `layered`. Each problem of a setting is a warning in the bottom bar of `shell`.
/// Answers those of the bursts presets, as [give_bursts] does.
pub(super) fn give_settings(commands: &Commands, layered: &Layered, shell: &Shell) -> Vec<MessageHandle> {
    for problem in layered.problems() {
        warn(shell, &problem);
    }
    let settings = layered.settings();
    let told = give_bursts(commands, settings, shell);
    commands.use_settings(base(layered));
    commands.use_session_settings(settings.session);
    commands.use_analysis_settings(settings.analysis);
    commands.use_export_settings(&settings.exports);
    commands.use_agents_settings(settings.agents());
    give_scripts(commands, settings);
    told
}

/// The settings of `layered`, for those of a project to lie on.
pub(super) fn base(layered: &Layered) -> sw_settings::project_keys::Base {
    sw_settings::project_keys::Base::new(layered.settings().clone(), layered.entries())
}

/// Gives `commands` the bursts presets of `settings`. Each one left out is a warning in the bottom bar of `shell`; they
/// are answered, to withdraw once the presets change.
pub(super) fn give_bursts(commands: &Commands, settings: &sw_settings::Settings, shell: &Shell) -> Vec<MessageHandle> {
    let left_out = commands.use_bursts_presets(&settings.bursts);
    left_out.iter().map(|problem| warn(shell, problem)).collect()
}

/// Warns of a setting's `problem` in the bottom bar of `shell`.
fn warn(shell: &Shell, problem: &impl core::fmt::Display) -> MessageHandle {
    shell.messages().push(Message::new(Tone::Warn, format!("Settings: {problem}")))
}

/// Lets `commands` run scripts as `settings` say. A browser page has no process for a run, so there the
/// commands refuse, saying so (PLAT-6).
pub(super) fn give_scripts(commands: &Commands, settings: &sw_settings::Settings) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let language = sw_script_process::Processes::beside_the_app(std::sync::Arc::new(sw_script_rhai::Rhai));
        commands.use_scripts(std::sync::Arc::new(language), settings.scripts());
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (commands, settings);
}

/// Warns that the last start failed before its window appeared, so the saved state was moved away.
pub(super) fn tell_recovered(shell: &Shell, guard: Option<&StartupGuard>) {
    if let Some(moved) = guard.and_then(|g| g.recovered.as_ref()) {
        shell.messages().push(Message::new(
            Tone::Warn,
            format!(
                "The last start failed before the window appeared: the saved state moved to {} and the app \
                 started with defaults",
                moved.display()
            ),
        ));
    }
}
