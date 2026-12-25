//! The thread that writes a picture's file.

use eventfull_export_picture::{Drawing, ExportError, PictureFact, Pixels};
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU16};
use std::sync::mpsc::Receiver;

/// All a file is written from.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web writes no files"))]
pub(super) struct Content {
    pub(super) path: PathBuf,
    pub(super) pixels: Option<Pixels>,
    /// The shapes of an SVG; a PNG has none.
    pub(super) drawing: Option<Box<Drawing>>,
    pub(super) title: String,
    pub(super) facts: Vec<PictureFact>,
    pub(super) scale: f32,
}

/// A thread that writes a file.
pub(super) struct Writing {
    pub(super) permille: Arc<AtomicU16>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) ended: Receiver<Result<(), ExportError>>,
}

#[cfg(target_arch = "wasm32")]
impl Writing {
    pub(super) fn start(_content: Content) -> Result<Self, String> {
        Err("A web page writes no files".to_owned())
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Writing {
    /// Starts to write `content`.
    pub(super) fn start(content: Content) -> Result<Self, String> {
        let (permille, stop) = (Arc::new(AtomicU16::new(0)), Arc::new(AtomicBool::new(false)));
        let (sender, ended) = std::sync::mpsc::sync_channel(1);
        let (done, stopped) = (Arc::clone(&permille), Arc::clone(&stop));
        let thread = std::thread::Builder::new().name("sw-picture".to_owned());
        let started = thread.spawn(move || {
            let written = content.write(&done, &stopped);
            // A window that is gone has nobody to tell.
            drop(sender.send(written));
        });
        started.map_err(|error| error.to_string())?;
        Ok(Self { permille, stop, ended })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Content {
    fn write(&self, done: &AtomicU16, stop: &AtomicBool) -> Result<(), ExportError> {
        use eventfull_export_picture::{Progress, save_png, save_svg};
        use std::ops::ControlFlow;
        let pace = |progress: Progress| {
            if let Some(total) = progress.total.filter(|total| *total > 0) {
                let permille = progress.rows.min(total).saturating_mul(1000) / total;
                done.store(u16::try_from(permille).unwrap_or(1000), Ordering::Relaxed);
            }
            if stop.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        match (&self.drawing, &self.pixels) {
            (Some(drawing), pixels) => save_svg(&self.path, drawing, pixels.as_ref(), (&self.title, &self.facts), &pace),
            (None, Some(pixels)) => {
                let title = PictureFact { name: "Title".to_owned(), value: self.title.clone() };
                let facts: Vec<_> = std::iter::once(title).chain(self.facts.iter().cloned()).collect();
                save_png(&self.path, pixels, self.scale, &facts, &pace)
            }
            (None, None) => Err(ExportError::Write(std::io::Error::other("the picture is empty"))),
        }
    }
}
