//! The picture of a preview: the newest frame, decoded off the window's thread, one at a time.

use egui::{Align2, ColorImage, Image, Sense, TextureHandle, TextureOptions, Ui, vec2};
use eventfull_image::decode_picture;
use eventfull_picture::{Picture, PixelFormat};
use sw_api::sw_api_types::SourceRefOwned;
use sw_commands::{CameraPicture, Commands};
use sw_panels::{Api, Failed};
use sw_session_host::Threads;
use sw_session_host::host::blocking;
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, UiExt as _};
use ww_si::Millis;

/// How long until a newer frame is looked for.
const AGAIN: Millis<u32> = Millis::new(30);
/// How high the place of a picture is beside its width: most cameras send 16 to 9.
const HIGH: f32 = 9.0 / 16.0;
/// What the thread that decodes is called.
const TASK: &str = "sw-camera-picture";

/// The preview of one camera.
#[derive(Default)]
pub(crate) struct Preview {
    shown: Option<TextureHandle>,
    /// The number of the frame asked for last.
    // spirit-level: allow(exact-units-plain-number) compared alone
    asked: Option<u64>,
    decoding: Option<Promise<ColorImage, Failed>>,
    failed: Option<String>,
}

impl Preview {
    /// Draws the newest frame of the camera of `source`, called `name`, as wide as `ui` is.
    pub(crate) fn ui(&mut self, ui: &mut Ui, (api, commands): (&Api, &Commands), (source, name): (&SourceRefOwned, &str)) {
        self.take(ui);
        if self.decoding.is_none()
            && let Some(CameraPicture { number, jpeg }) = commands.camera_picture(source)
            && self.asked != Some(number.get())
        {
            self.asked = Some(number.get());
            let decode = async move {
                let decoded = blocking(&Threads, TASK, move || decoded(&jpeg)).await;
                decoded.map_err(|error| Failed::new(error.to_string()))?.map_err(Failed::new)
            };
            self.decoding = Some(Promise::spawn(api.runtime(), "camera.picture", decode));
        }
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, (width * HIGH).floor()), Sense::hover());
        // all of its room: a picture that comes later in this pass or the next is in it
        sw_panels::preview::tell(ui, rect);
        let tokens = ui.tokens();
        ui.painter().rect_filled(rect, tokens.radius.s, tokens.colors.surface);
        if let Some(texture) = &self.shown {
            let pixels = texture.resolution_vec2();
            let scale = (rect.width() / pixels.x).min(rect.height() / pixels.y);
            let at = Align2::CENTER_CENTER.align_size_within_rect(pixels * scale, rect);
            let image = Image::new((texture.id(), at.size())).fit_to_exact_size(at.size());
            let shown = ui.put(at, image.alt_text(format!("Preview of {name}")));
            Tip::new(format!("Preview of {name}"))
                .value(format!("{} × {} px", pixels.x, pixels.y))
                .text("What the camera sees now. Nothing is saved, and it is blank on every picture and film an agent gets.")
                .show(shown);
        } else {
            let says = self.failed.as_deref().unwrap_or("Waiting for the first picture");
            ui.put(rect.shrink(tokens.space.s), egui::Label::new(says).wrap());
        }
        ui.ctx().request_repaint_after(AGAIN.into());
    }

    /// Takes a picture that was decoded meanwhile.
    fn take(&mut self, ui: &Ui) {
        if self.decoding.as_mut().is_none_or(Promise::is_waiting) {
            return;
        }
        match self.decoding.take().and_then(|mut promise| promise.take()) {
            Some(Ok(image)) => {
                let side_max = ui.input(|input| input.max_texture_side);
                if image.resolution().iter().any(|side| *side > side_max) {
                    self.failed = Some("The picture has more pixels a side than the graphics of this PC show.".to_owned());
                    return;
                }
                self.failed = None;
                match &mut self.shown {
                    Some(texture) => texture.set(image, TextureOptions::LINEAR),
                    None => self.shown = Some(ui.ctx().load_texture("camera.preview", image, TextureOptions::LINEAR)),
                }
            }
            // a cut frame leaves the one before it
            Some(Err(why)) => self.failed = Some(format!("This frame cannot be shown: {why}")),
            None => {}
        }
    }
}

/// The pixels of the picture `jpeg`. The decoder refuses one too large before it takes memory for it.
fn decoded(jpeg: &[u8]) -> Result<ColorImage, String> {
    let picture = decode_picture(jpeg).map_err(|error| error.to_string())?;
    image(&picture).ok_or_else(|| "its pixels lie in a way this preview does not know".to_owned())
}

/// `picture` as egui takes it; `None` for a layout that no JPEG is decoded to.
fn image(picture: &Picture) -> Option<ColorImage> {
    let plane = picture.planes().first()?;
    let row = picture.width().checked_mul(picture.format().texel_bytes(0))?;
    if plane.stride != row {
        return None;
    }
    let size = [picture.width() as usize, picture.height() as usize];
    let pixels = plane.data.get(..(row as usize).checked_mul(size[1])?)?;
    match picture.format() {
        PixelFormat::Gray => Some(ColorImage::from_gray(size, pixels)),
        PixelFormat::Rgb => Some(ColorImage::from_rgb(size, pixels)),
        PixelFormat::Rgba => Some(ColorImage::from_rgba_unmultiplied(size, pixels)),
        PixelFormat::I420 | PixelFormat::Nv12 => None,
    }
}
