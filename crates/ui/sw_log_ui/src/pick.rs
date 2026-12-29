//! How the person picks the firmware file (LOG-1): the system's dialog, or what a test answers.

use egui::{Context, Id};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

/// The file the person picks; `None` when they closed the dialog without one. An error is why the dialog did not open.
pub type Picked = Pin<Box<dyn Future<Output = Result<Option<PathBuf>, String>> + Send>>;

/// What asks the person for the firmware file.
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
        Box::pin(async {
            // no filter: a firmware file of cargo has no extension
            let dialog = rfd::AsyncFileDialog::new().set_title("Open the firmware file of this device");
            let picked = |_folder| async move { dialog.pick_file().await.map(|picked| picked.path().to_path_buf()) };
            sw_panels::dialog::ask(None, picked).await
        })
    }
}

/// Where a window keeps the picker it was given.
fn key() -> Id {
    Id::unique("sw_log_ui picker")
}

/// From now on `picker` asks for the file in the windows of `ctx`, in place of the system's dialog.
pub fn use_picker(ctx: &Context, picker: Arc<dyn Picker>) {
    ctx.data_mut(|data| data.insert_temp(key(), picker));
}

/// What asks for the file in the windows of `ctx`; `None` on the web, where a page gets no path.
pub(crate) fn picker(ctx: &Context) -> Option<Arc<dyn Picker>> {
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
