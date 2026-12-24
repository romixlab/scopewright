//! The export window (FILE-15): one dialog for every export. It asks for the kind, the span, the channels, the format and where
//! the file goes, shows each setting with the layer it comes from (program, project or this export), and the first
//! rows as the file will hold them, with what the format does not hold exactly.
//!
//! The view that offers an export holds an [ExportWindow] made from its [ExportRequest] and calls
//! [ExportWindow::show] each frame until that answers `false`. The window changes nothing itself: it calls
//! `session.exports`, as an agent or a script would. The tests of the views that open it test it too.

mod kinds;
mod layers;
mod model;
mod picture;
mod preview;
mod running;
mod saving;
mod settings;
mod window;

pub use eventfull_export_picture::{PictureFact, Readiness};
pub use model::copy;
pub use picture::{PictureRequest, PictureWindow};
pub use saving::{SavePicker, file_name, set_picker};
pub use window::{ExportRequest, ExportWindow, SpanChoice};
