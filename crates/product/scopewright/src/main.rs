//! Entry point: `--version`, the log, the crash guard, the eframe window.

// Hide the console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use logweaver_marks::Text;
use scopewright::logging::{self, Log};
use scopewright::{APP_ID, App, DISPLAY_NAME};

/// The window at first start, in points.
const WINDOW: egui::Vec2 = egui::vec2(1100.0, 700.0);
/// The smallest window the layout still works in, in points.
const WINDOW_MIN: egui::Vec2 = egui::vec2(480.0, 320.0);

fn main() -> eframe::Result {
    let info = ve_basics::build_info!();
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        #[expect(clippy::print_stdout, reason = "--version is the binary's one line on stdout")]
        {
            println!("{} {} ({}, commit {})", info.name, info.version, info.git_sha, info.build_time);
        }
        return Ok(());
    }
    // The log starts before the rest, so a start that fails is in it; without it the app still runs, and says so.
    let log = logging::install_bridges().and_then(|()| Log::start(eframe::storage_dir(APP_ID)));
    let no_log = log.as_ref().err().map(|error| format!("This run keeps no log: {error}"));
    if let Some(text) = &no_log {
        tracing::warn!("{text}");
    }
    logweaver_marks::info!("started {version}, commit {commit}", version = info.version, commit = info.git_sha);

    // A start that died before its first frame moves the saved state aside (ve_basics StartupGuard).
    let guard = ve_basics::StartupGuard::begin(eframe::storage_dir(APP_ID));
    if let Some(moved) = &guard.recovered {
        let moved = Text::format(format_args!("{}", moved.display()));
        logweaver_marks::warn!("last start failed before the first frame; saved state moved to {moved}", moved = moved.as_str());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW)
            .with_min_inner_size(WINDOW_MIN)
            .with_title(DISPLAY_NAME)
            .with_app_id(APP_ID)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon_256.png")).unwrap_or_default()),
        renderer: eframe::Renderer::Wgpu,
        // vsync off on Wayland, where a hidden window would block the event loop (vhrd_egui PLT-11)
        ..ve_native::native_options()
    };
    // spirit-level: allow(egui-shared-theme) ve_app::Shell::new installs the shared theme (ve_theme::Look)
    let ran = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            let app = App::new(cc, Some(guard), info);
            if let Some(text) = no_log {
                app.warn(text);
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
    ran
}
