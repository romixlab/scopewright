//! What each window's shell is made from: the app's options, anew for each, with the logo loaded in the window's own
//! context.

use eframe::egui;
use egui::load::SizedTexture;
use egui::{ImageSource, TextureHandle};
use std::sync::Arc;
use std::time::Duration;
use ve_app::ShellOptions;
use ve_theme::topbar::Logo;

/// The app's icon, also its mark in the top bar and in a browser's tab.
pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon_256.png");

/// Makes the options of each window's shell, on the window's thread.
#[derive(Clone)]
pub(crate) struct Shells {
    options: Arc<dyn Fn() -> ShellOptions + Send + Sync>,
    /// A frame that takes longer is logged.
    slow_frame: Option<Duration>,
}

impl Shells {
    /// Shells made from `options`, a frame slower than `slow_frame` logged.
    pub(crate) fn new(options: impl Fn() -> ShellOptions + Send + Sync + 'static, slow_frame: Option<Duration>) -> Self {
        Self { options: Arc::new(options), slow_frame }
    }

    /// The options of the shell of the window of `ctx`, its calls in flight from `calls`, and the logo, which shows as long
    /// as the window keeps the texture.
    pub(crate) fn options(&self, ctx: &egui::Context, calls: im_promise::Runtime) -> (ShellOptions, Option<TextureHandle>) {
        let mut options = (self.options)();
        options.shell = options.shell.calls(calls);
        options.shell.process.slow_frame = self.slow_frame;
        let logo = ve_basics::load_icon(ctx, "scopewright-logo", ICON_PNG);
        let options = match &logo {
            Some(texture) => options.logo(Logo::Image(ImageSource::Texture(SizedTexture::from_handle(texture)))),
            None => options,
        };
        (options, logo)
    }
}
