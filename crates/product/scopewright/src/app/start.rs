//! What the start of the app gives the session: the settings read from their files.

use sw_commands::Commands;
use ve_app::Shell;
use ve_basics::StartupGuard;
use ve_dash::Message;
use ve_theme::Tone;

use crate::settings::Layered;

/// Gives `commands` the settings of `layered`. Each problem of a setting is a warning in the bottom bar of `shell`.
pub(super) fn give_settings(commands: &Commands, layered: &Layered, shell: &Shell) {
    let warn = |problem: String| shell.messages().push(Message::new(Tone::Warn, format!("Settings: {problem}")));
    for problem in layered.problems() {
        warn(problem.to_string());
    }
    let settings = layered.settings();
    for problem in commands.use_bursts_presets(&settings.bursts) {
        warn(problem.to_string());
    }
    commands.use_session_settings(settings.session);
    commands.use_analysis_settings(settings.analysis);
    commands.use_export_settings(settings.exports);
    commands.use_agents_settings(settings.agents());
    give_scripts(commands, layered);
}

/// Lets `commands` run scripts as the settings of `layered` say. A browser page has no process for a run, so there the
/// commands refuse, saying so (PLAT-6).
pub(super) fn give_scripts(commands: &Commands, layered: &Layered) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let language = sw_script_process::Processes::beside_the_app(std::sync::Arc::new(sw_script_rhai::Rhai));
        commands.use_scripts(std::sync::Arc::new(language), layered.settings().scripts());
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (commands, layered);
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
