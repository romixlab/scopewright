//! The export window (FILE-15): one dialog for every export. It asks what goes into the file, a picture of the view or
//! data of a track, then the span, the format and where the file goes. It shows each setting with the layer it comes
//! from (program, project or this export), and the file as it will be, with what the format does not hold exactly.
//!
//! The view that offers an export opens its [ExportRequest] in its [ExportWindows] and calls [ExportWindows::show] each
//! frame. Data goes through `session.exports`, as an agent or a
//! script would export it; a picture is drawn by the view, off screen. The tests of the views that open it test it too.

mod asks;
mod button;
mod data;
mod film;
mod kinds;
mod layers;
mod model;
mod photo;
mod picture;
mod preview;
mod request;
mod running;
mod saving;
mod settings;
mod span;
mod svg;
mod window;
mod windows;

pub use egui_wgpu::RenderState;
pub use eventfull_export_picture::{Drawing, PictureFact, Pixels, Readiness, write_png};
pub use model::{copy, table_facts};
pub use photo::{Photo, PhotoSize, Shapes};
pub use picture::DrawsPicture;
pub use request::{ExportRequest, ExportSource, FilmView, First, PictureOf, PictureRequest, PictureView, RunChoice, ViewSpans};
pub use saving::{SavePicker, file_name, picker, set_picker};
#[cfg(not(target_arch = "wasm32"))]
pub use svg::Raster;
pub use svg::{Named, NamedKind, OverSvg, SvgError, cut, svg_text};
pub use windows::ExportWindows;
