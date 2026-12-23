//! Entry point: the command line and the settings, then the log, the crash guard and the eframe window, the MCP
//! bridge, or the settings commands.

// Hide the console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod config;
mod install;
mod script_cli;

use cli::Command;
use core::error::Error;
use logweaver_marks::Text;
use scopewright::logging::{self, Log};
use scopewright::{APP_ID, App, DISPLAY_NAME, Layered};
use std::process::ExitCode;
use ve_basics::BuildInfo;

/// The window at first start, in points.
const WINDOW: egui::Vec2 = egui::vec2(1100.0, 700.0);
/// The smallest window the layout still works in, in points.
const WINDOW_MIN: egui::Vec2 = egui::vec2(480.0, 320.0);

/// The key lines of `deploy/release-keys/{release,backup}.pub`, when the build had both (`build.rs`): the binary
/// reads them once and hands them to the updater.
const RELEASE_KEYS: Option<(&str, &str)> = match (option_env!("SW_RELEASE_KEY"), option_env!("SW_BACKUP_KEY")) {
    (Some(release), Some(backup)) => Some((release, backup)),
    _ => None,
};

fn main() -> ExitCode {
    let build = ve_basics::build_info!();
    let cli = cli::parse(&build);
    let tool = sw_settings::tool(build.version);
    let sources = config::sources(&tool, &cli);
    let (out, err) = (&mut std::io::stdout(), &mut std::io::stderr());
    let ran: Result<(), Box<dyn Error>> = match &cli.command {
        None if cli.self_check => install::self_check(&build, out).map_err(Into::into),
        Some(_) if cli.self_check => Err("--self-check stands alone: give it without a command".into()),
        // an app has to start: a bad value falls back and is a warning in the window
        None => return window(build, Layered::load(tool, sources)).unwrap_or_else(|error| exit(Err(error.into()))),
        Some(Command::Mcp { window }) => sw_serve::stdio(*window).map_err(Into::into),
        Some(Command::Config { command }) => config::config(&tool, &sources, command, out, err).map_err(Into::into),
        Some(Command::Check) => config::check(sources.layers(&tool), out, err).map_err(Into::into),
        Some(Command::SelfManage { command }) => install::run(command, &build, out).map_err(Into::into),
    };
    exit(ran)
}

/// The exit code of a run that ended with `ran`, and its error said on the console.
fn exit(ran: Result<(), Box<dyn Error>>) -> ExitCode {
    vc_ui::finish("scopewright", ran, |_| None).into()
}

/// Runs the app with the settings `layered` until its window closes; the exit code asks a watching launcher for a
/// restart when the badge's Restart closed it.
fn window(info: BuildInfo, layered: Layered) -> eframe::Result<ExitCode> {
    // The log starts before the rest, so a start that fails is in it; without it the app still runs, and says so.
    let log = logging::install_bridges().and_then(|()| Log::start(eframe::storage_dir(APP_ID)));
    let no_log = log.as_ref().err().map(|error| format!("This run keeps no log: {error}"));
    if let Some(text) = &no_log {
        tracing::warn!("{text}");
    }
    logweaver_marks::info!("started {version}, commit {commit}", version = info.version, commit = info.git_sha);

    // The taskbar groups the window under the Start menu entry, which carries the same id (deploy/scopewright.iss).
    if let Err(error) = ve_launch::launch::set_app_id(scopewright::APP_USER_MODEL_ID) {
        let error = Text::format(format_args!("{error}"));
        logweaver_marks::warn!("the AppUserModelID was refused: {error}", error = error.as_str());
    }

    // A start that died before its first frame moves the saved state aside (ve_basics StartupGuard).
    let guard = ve_basics::StartupGuard::begin(eframe::storage_dir(APP_ID));
    if let Some(moved) = &guard.recovered {
        let moved = Text::format(format_args!("{}", moved.display()));
        logweaver_marks::warn!("last start failed before the first frame; saved state moved to {moved}", moved = moved.as_str());
    }

    // where the window was before a restart into another release (PLAT-48)
    let (launched, bad_launch) = scopewright::updates::launched();
    let placement = ve_update::PlacementStore::runtime().take_restarted(launched.as_ref().and_then(|l| l.watcher));
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(WINDOW)
        .with_min_inner_size(WINDOW_MIN)
        .with_title(DISPLAY_NAME)
        .with_app_id(APP_ID)
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon_256.png")).unwrap_or_default());
    let options = eframe::NativeOptions {
        viewport: match placement {
            Some(p) => p.apply(viewport),
            None => viewport,
        },
        renderer: eframe::Renderer::Wgpu,
        // vsync off on Wayland, where a hidden window would block the event loop (vhrd_egui PLT-11)
        ..ve_native::native_options()
    };
    let relaunch = scopewright::updates::relaunch(launched.as_ref());
    let planned = relaunch.clone();
    let updates = layered.settings().updates;
    // on Wayland each window goes on while another one is on a hidden workspace (vhrd_egui PLT-24)
    let ran = ve_native::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc, Some(guard), info, layered)?;
            no_log.into_iter().chain(bad_launch).for_each(|text| app.warn(text));
            #[cfg(unix)]
            if let Err(error) = app.follow_stops(&cc.egui_ctx) {
                app.warn(format!("A logout will not close the open projects properly: {error}"));
            }
            match scopewright::updates::start(&cc.egui_ctx, &updates, launched.as_ref(), RELEASE_KEYS) {
                Ok((source, warnings)) => {
                    app.use_updates(&cc.egui_ctx, source, relaunch);
                    warnings.into_iter().for_each(|text| app.warn(text));
                }
                Err(error) => app.warn(format!("Updates are off: the program's own path is unknown: {error}")),
            }
            Ok(Box::new(app))
        }),
    );
    if let Ok(log) = log
        && let Err(error) = log.finish()
    {
        // The log cannot hold its own failure: the console gets it.
        tracing::error!("the log ended with an error: {error}");
    }
    // the bar's Restart closed the window: the installed release starts in its place
    let code = planned.finish(&ve_update::PlacementStore::runtime()).unwrap_or_else(|error| {
        tracing::error!("the restart did not start the installed release: {error}");
        ExitCode::FAILURE
    });
    ran.map(|()| code)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn the_build_carries_the_release_keys_exactly_when_both_files_are_there() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/release-keys");
        let there = dir.join("release.pub").is_file() && dir.join("backup.pub").is_file();
        let keys = scopewright::updates::keys(super::RELEASE_KEYS).expect("the build's key files read");
        assert_eq!(keys.is_some(), there, "deploy/release-keys");
    }
}
