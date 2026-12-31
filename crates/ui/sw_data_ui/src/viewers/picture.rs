//! A PNG or a JPEG, decoded off the frame and within bounds (DATA-3).

use super::head::{Sides, is_turned, sides_of};
use super::words::{failed, read_part, sized, words};
use crate::open::OpenFile;
use crate::reading::{Reader, Reading};
use egui::{ColorImage, Image, TextureHandle, TextureOptions, Ui, Vec2, vec2};
use eventfull_image::decode_picture;
use eventfull_picture::{PICTURE_SIDE_MAX, Picture, PixelFormat};
use std::sync::Arc;
use ve_theme::loading::Spinner;
use ve_theme::props::hint;
use ve_theme::{ActionButton, Tip};
use ww_si::units::Pixel;
use ww_si::{Bytes, Count};

/// The longest side of a picture that opens by itself, and of any that opens: no texture is larger.
const SIDE_MAX: Count<Pixel, u32> = Count::new(PICTURE_SIDE_MAX);
/// The most memory the pixels of a picture that opens by itself take. Its file is no longer than that either.
const BY_ITSELF_MAX: Bytes<u64> = Bytes::new(16 << 20);
/// The most memory the pixels of a picture take that a click opens: what [SIDE_MAX] by [SIDE_MAX] pixels take.
const BY_CLICK_MAX: Bytes<u64> = Bytes::new(256 << 20);
/// The longest file of a picture that a click opens.
const FILE_MAX: Bytes<u32> = Bytes::new(256 << 20);
/// How much of a file is read to find the sides of its picture. A camera puts a small picture and notes of its own
/// first.
const HEAD: Bytes<u32> = Bytes::new(256 << 10);

/// Finds the file of a picture. It may wait for a disk; the error is a sentence for the person.
type Find = Arc<dyn Fn() -> Result<OpenFile, String> + Send + Sync>;

/// A picture that waits for a click.
#[derive(Clone)]
struct Large {
    file: OpenFile,
    /// What its head says; `None` where that was not found.
    sides: Option<Sides>,
}

/// What a read of a picture gives.
enum Looked {
    Large(Large),
    Pixels(Pixels),
}

/// A picture decoded.
struct Pixels {
    image: ColorImage,
    /// Its camera noted that it is to be turned, which the decoder does not do.
    is_turned: bool,
}

enum State {
    Reading,
    Large(Large),
    Shown { texture: TextureHandle, is_turned: bool },
    Failed(String),
}

/// A picture in a tile or in a note.
pub(super) struct PictureView {
    /// What it is called for a person who does not see it, safe to show.
    name: String,
    find: Find,
    reading: Reading<Looked>,
    state: State,
}

impl PictureView {
    /// The picture in `file`, read through `reader`.
    pub(super) fn new(reader: Reader, file: OpenFile) -> Self {
        let name = file.name();
        Self::found(reader, name, Arc::new(move || Ok(file.clone())))
    }

    /// The picture in the file that `find` finds, called `name`, which is safe to show.
    pub(super) fn found(reader: Reader, name: String, find: Find) -> Self {
        let mut view = Self { name, find, reading: Reading::new(reader), state: State::Reading };
        view.look();
        view
    }

    /// Reads its head, and the rest of it where it is small.
    fn look(&mut self) {
        self.state = State::Reading;
        let find = Arc::clone(&self.find);
        self.reading.ask(move || look(find()?));
    }

    /// A frame of the picture, at most as large as `room`; never waits.
    pub(super) fn ui(&mut self, ui: &mut Ui, room: Vec2) {
        match self.reading.poll() {
            Some(Ok(Looked::Large(large))) => self.state = State::Large(large),
            Some(Ok(Looked::Pixels(pixels))) => self.state = texture(ui, &self.name, pixels),
            Some(Err(why)) => self.state = State::Failed(why),
            None => {}
        }
        match &self.state {
            State::Reading => {
                ui.horizontal(|ui| {
                    ui.add(Spinner::small().waiting_for("The picture being read"));
                    hint(ui, "Reading the picture");
                });
            }
            State::Shown { texture, is_turned } => {
                // What `ui` has left says nothing here: far down in a note it is no height at all.
                let top = ui.cursor().top();
                if *is_turned {
                    hint(ui, "The camera noted that this picture is to be turned. It is shown as its pixels lie.");
                }
                let taken = ui.cursor().top() - top;
                draw(ui, (texture, &self.name), vec2(room.x, (room.y - taken).max(0.0)));
            }
            State::Failed(why) => {
                if failed(ui, why) {
                    self.look();
                }
            }
            State::Large(large) => {
                if ask(ui, &self.name, large) {
                    let file = large.file.clone();
                    self.state = State::Reading;
                    self.reading.ask(move || decode(&file).map(Looked::Pixels));
                }
            }
        }
    }
}

/// `image` where the window's graphics can show it.
fn texture(ui: &Ui, name: &str, Pixels { image, is_turned }: Pixels) -> State {
    let side_max = ui.input(|input| input.max_texture_side);
    let [width, height] = image.resolution();
    if width.max(height) > side_max {
        return State::Failed(format!(
            "The graphics of this PC show at most {side_max} px a side, and the picture has {width} × {height} px."
        ));
    }
    let texture = ui.ctx().load_texture(format!("data.picture {name}"), image, TextureOptions::LINEAR);
    State::Shown { texture, is_turned }
}

fn draw(ui: &mut Ui, (texture, name): (&TextureHandle, &str), room: Vec2) {
    let pixels = texture.resolution_vec2();
    let natural = pixels / ui.ctx().pixels_per_point();
    let scale = (room.x / natural.x).min(room.y / natural.y).clamp(0.0, 1.0);
    let shown = ui.add(Image::new((texture.id(), natural)).fit_to_exact_size(natural * scale).alt_text(name));
    let text = if scale < 1.0 {
        "Made smaller to fit into the tile."
    } else {
        "Shown pixel by pixel."
    };
    Tip::new(name).value(format!("{} × {} px", pixels.x, pixels.y)).text(text).show(shown);
}

/// Says why `large` did not open by itself: whether the person wants to see it.
fn ask(ui: &mut Ui, name: &str, large: &Large) -> bool {
    let length = sized(large.file.size);
    let (says, takes) = match large.sides {
        Some(sides) => {
            let memory = sized(sides.memory());
            (
                format!(
                    "{name} has {sides}, which take {memory} of memory. Its file has {length}. \
                     A picture this large does not open by itself."
                ),
                format!("Reads and shows the picture. It takes {memory} of memory while it is open."),
            )
        }
        None => (
            format!("{name} does not say at its start how large it is. Its file has {length}, so it does not open by itself."),
            format!("Reads and shows the picture. It takes at most {} of memory while it is open.", sized(BY_CLICK_MAX)),
        ),
    };
    hint(ui, says);
    ui.add(ActionButton::new("Show it", takes).disabled_because(too_large(large))).clicked()
}

/// Why `large` cannot be shown at all.
fn too_large(large: &Large) -> Option<String> {
    let elsewhere = "Take the file out and open it in another program.";
    if large.sides.is_some_and(|sides| sides.longer() > SIDE_MAX) {
        return Some(format!("a side has more than {} px, the most that can be shown. {elsewhere}", SIDE_MAX.get()));
    }
    if large.sides.is_some_and(|sides| sides.memory() > BY_CLICK_MAX) {
        return Some(format!("its pixels take more than {} of memory. {elsewhere}", sized(BY_CLICK_MAX)));
    }
    let is_long = large.file.size.get() > u64::from(FILE_MAX.get());
    is_long.then(|| format!("its file has more than {}. {elsewhere}", sized(Bytes::new(u64::from(FILE_MAX.get())))))
}

/// The head of `file`, or its pixels where it is small enough to open by itself.
fn look(file: OpenFile) -> Result<Looked, String> {
    if !is_picture(&file.media_type) {
        let (name, kind) = (file.name(), words(&file.media_type));
        return Err(format!("{name} is no PNG or JPEG picture but {kind}, so it is not shown as one."));
    }
    let sides = sides_of(&read_part(&*file.source, Bytes::new(0), HEAD)?);
    let is_small = |sides: Sides| sides.longer() <= SIDE_MAX && sides.memory() <= BY_ITSELF_MAX;
    if sides.is_some_and(is_small) && file.size <= BY_ITSELF_MAX {
        return decode(&file).map(Looked::Pixels);
    }
    Ok(Looked::Large(Large { file, sides }))
}

/// Whether the pictures of the kind `media_type` can be shown.
pub(super) fn is_picture(media_type: &str) -> bool {
    super::shown_as(media_type) == Some(sw_modules::ShownAs::Picture)
}

/// The pixels of `file`. The decoder refuses a side past [SIDE_MAX] before it takes memory for the pixels.
fn decode(file: &OpenFile) -> Result<Pixels, String> {
    let bytes = read_part(&*file.source, Bytes::new(0), FILE_MAX)?;
    let picture = decode_picture(&bytes).map_err(|error| format!("{} can't be shown: {error}", file.name()))?;
    let image =
        image_of(&picture).ok_or_else(|| format!("{} can't be shown: its pixels lie in a way this viewer does not know.", file.name()))?;
    Ok(Pixels { image, is_turned: is_turned(&bytes) })
}

/// `picture` for the screen; `None` for one that no still is decoded to.
fn image_of(picture: &Picture) -> Option<ColorImage> {
    let plane = picture.planes().first()?;
    let row = picture.width().checked_mul(picture.format().texel_bytes(0))?;
    if plane.stride != row {
        return None;
    }
    let size = [picture.width() as usize, picture.height() as usize];
    let pixels = plane.data.get(..(row as usize).checked_mul(picture.height() as usize)?)?;
    match picture.format() {
        PixelFormat::Gray => Some(ColorImage::from_gray(size, pixels)),
        PixelFormat::Rgb => Some(ColorImage::from_rgb(size, pixels)),
        PixelFormat::Rgba => Some(ColorImage::from_rgba_unmultiplied(size, pixels)),
        PixelFormat::I420 | PixelFormat::Nv12 => None,
    }
}

const _: () = {
    let side = SIDE_MAX.get() as u64;
    assert!(side * side * 4 <= BY_CLICK_MAX.get(), "the largest picture the decoder gives is within the bound");
};
