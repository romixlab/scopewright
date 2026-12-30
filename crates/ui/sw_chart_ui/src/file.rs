//! How the person picks the Touchstone file of a network: the system's dialog, or what a test answers.

use crate::tip;
use egui::{Context, Id};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, Tone};

/// The name of the wait for the dialog.
const TASK: &str = "sw-chart-file";
/// What the choice of a file says of itself.
const ABOUT: &str = "The S-parameters of a filter, an amplifier or an antenna, from a file .s1p, .s2p or .ts of a network analyzer, a \
                     simulator or a maker: over frequency, and on a Smith chart.";
/// Why a page of the browser reads none.
const NO_FILES: &str = "The browser gives a page no path of a file. The app on this computer reads one.";

/// The file the person picks; `None` when they closed the dialog without one. An error is why the dialog did not open.
pub type Picked = Pin<Box<dyn Future<Output = Result<Option<PathBuf>, String>> + Send>>;

/// What asks the person for the file of a network.
pub trait Picker: Send + Sync {
    /// Asks for the file.
    fn pick(&self) -> Picked;
}

/// The system's file dialog.
#[cfg(not(target_arch = "wasm32"))]
struct Dialog;

#[cfg(not(target_arch = "wasm32"))]
impl Picker for Dialog {
    fn pick(&self) -> Picked {
        // a file of N ports ends in .sNp
        let ports = (1..=16).map(|ports| format!("s{ports}p"));
        let extensions: Vec<String> = ports.chain(["ts".to_owned()]).collect();
        Box::pin(async move {
            let dialog = rfd::AsyncFileDialog::new().set_title("Open a Touchstone file");
            let dialog = dialog.add_filter("Touchstone files", extensions.as_slice()).add_filter("All files", &["*"]);
            let picked = |_folder| async move { dialog.pick_file().await.map(|picked| picked.path().to_path_buf()) };
            sw_panels::dialog::ask(None, picked).await
        })
    }
}

/// Where a window keeps the picker it was given.
fn key() -> Id {
    Id::unique("sw_chart_ui picker")
}

/// From now on `picker` asks for the file in the windows of `ctx`, in place of the system's dialog.
pub fn use_picker(ctx: &Context, picker: Arc<dyn Picker>) {
    ctx.data_mut(|data| data.insert_temp(key(), picker));
}

/// What asks for the file in the windows of `ctx`; `None` on the web, where a page gets no path.
fn picker(ctx: &Context) -> Option<Arc<dyn Picker>> {
    ctx.data(|data| data.get_temp(key())).or_else(system)
}

#[cfg(not(target_arch = "wasm32"))]
fn system() -> Option<Arc<dyn Picker>> {
    Some(Arc::new(Dialog))
}

#[cfg(target_arch = "wasm32")]
fn system() -> Option<Arc<dyn Picker>> {
    None
}

/// The choice of a file, while it is made.
#[derive(Default)]
pub(crate) struct Choice {
    asked: Option<Promise<Option<PathBuf>, Failed>>,
    /// Why the last choice came to nothing.
    problem: Option<String>,
}

impl Choice {
    /// Why no file can be asked for at the moment.
    pub(crate) fn off(&self, ctx: &Context) -> Option<&'static str> {
        if picker(ctx).is_none() {
            return Some(NO_FILES);
        }
        self.asked.is_some().then_some("The dialog for the file is open.")
    }

    /// Asks the person for a file.
    pub(crate) fn ask(&mut self, ctx: &Context, api: &Api) {
        let Some(picker) = picker(ctx).filter(|_| self.asked.is_none()) else {
            return;
        };
        self.problem = None;
        self.asked = Some(sw_panels::spawn(api, TASK, move |_caller| async move { picker.pick().await.map_err(Failed::new) }));
    }

    /// The path of the file that was picked since the last call.
    pub(crate) fn poll(&mut self) -> Option<String> {
        let mut asked = self.asked.take()?;
        if asked.is_waiting() {
            self.asked = Some(asked);
            return None;
        }
        match asked.take()? {
            Ok(path) => {
                let path = path?.into_os_string().into_string();
                path.map_err(|_path| self.problem = Some("The name of this file is no text: rename it.".to_owned()))
                    .ok()
            }
            Err(failure) => {
                self.problem = Some(format!("No file could be asked for: {failure}"));
                None
            }
        }
    }

    /// Says why the last choice came to nothing.
    pub(crate) fn problem(&self, ui: &mut egui::Ui) {
        if let Some(problem) = &self.problem {
            ve_theme::props::notice(ui, Tone::Crit, problem.as_str());
        }
    }

    /// Offers to open a file, in a tile without a chart.
    pub(crate) fn offer(&mut self, ui: &mut egui::Ui, api: Option<&Api>) {
        ui.add_space(ve_theme::Tokens::of_ui(ui).space.m);
        let _head = tip("Networks", ABOUT, ve_theme::props::hint(ui, "Or chart the S-parameters of a network:"));
        let off = api.map_or(Some("The app gave this tile no way to ask."), |_| self.off(ui.ctx()));
        let button = ui.add_enabled(off.is_none(), egui::Button::new("Open a Touchstone file\u{2026}"));
        let is_clicked = button.clicked();
        let _shown = Tip::new("Touchstone file").text(ABOUT).off_because(off).show(button);
        if let Some(api) = api.filter(|_| is_clicked) {
            self.ask(ui.ctx(), api);
        }
        self.problem(ui);
    }
}
