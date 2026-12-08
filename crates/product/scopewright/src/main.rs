//! Entry point: `--version`, logging, the eframe window.

// Hide the console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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
    // RUST_LOG=debug for more; defaults to info
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // A start that died before its first frame moves the saved state aside (ve_basics StartupGuard).
    let guard = ve_basics::StartupGuard::begin(eframe::storage_dir(APP_ID));
    if let Some(moved) = &guard.recovered {
        tracing::warn!("last start failed before the first frame; saved state moved to {}", moved.display());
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
    eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            ve_theme::setup(&cc.egui_ctx); // brand fonts, dark and light styles (vhrd_egui THEM-1)
            ve_basics::setup_labels(&cc.egui_ctx); // labels are not selectable; copyable_label opts in
            Ok(Box::new(App::new(cc, Some(guard), info)))
        }),
    )
}
