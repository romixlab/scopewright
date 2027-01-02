//! How the person picks the firmware file (LOG-1): the system's dialog, or what a test answers.

use egui::{Context, Id};
use std::pin::Pin;
use std::sync::Arc;

/// The file the person chose.
#[derive(Debug, Clone)]
pub enum Chosen {
    /// It lies here on this PC.
    #[cfg(not(target_arch = "wasm32"))]
    Path(std::path::PathBuf),
    /// Its name and what it holds: a page gets no path.
    Bytes {
        /// The name.
        name: String,
        /// The whole file.
        bytes: Arc<[u8]>,
    },
}

/// The file the person picks; `None` when they closed the dialog without one. An error is why the dialog did not open.
pub type Picked = Pin<Box<dyn Future<Output = Result<Option<Chosen>, String>> + Send>>;

/// What the question for the file is called.
pub const TITLE: &str = "Open the firmware file of this device";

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
            let dialog = rfd::AsyncFileDialog::new().set_title(TITLE);
            let picked = |_folder| async move { dialog.pick_file().await.map(|picked| picked.path().to_path_buf()) };
            let path = sw_panels::dialog::ask(None, picked).await?;
            Ok(path.map(Chosen::Path))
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

/// What asks for the file in the windows of `ctx`; `None` on a page that was given nothing ([use_picker]).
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
