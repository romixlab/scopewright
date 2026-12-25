//! Cuts a picture out of a window's frame, packs it as PNG and tells what is on it. It runs off the window's thread.

use eframe::egui::Rect;
use sw_api::sw_api_types::{
    Blanked, BlankedWhy, PICTURE_BLANKS_MAX, PICTURE_KIND_MAX, PICTURE_WIDGETS_MAX, PictureAboutOwned, PictureRect, WidgetSeenOwned,
    cut_list, cut_text,
};
use sw_api::sw_picture_api::{PICTURE_BYTES_MAX, PICTURE_PIXELS_MAX, PictureError, PictureOwned, PictureSize};
use sw_timeline_ui::Looked;
use ve_picture::{Outline, Part, Picture, Place, Shot, What, Why};

use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Percent};

/// What to cut out of a frame.
#[derive(Clone)]
pub(super) enum Cut {
    /// All of it.
    Window,
    /// A tile, or a lane of one.
    Place(Place),
    /// What a lasso goes around.
    Lasso(Outline),
}

/// Why `ve_picture` took none, as the command says it.
pub(super) fn why(error: ve_picture::PictureError) -> PictureError {
    match error {
        ve_picture::PictureError::Busy => PictureError::Busy,
        ve_picture::PictureError::Late => PictureError::Late,
        ve_picture::PictureError::Empty => PictureError::Hidden,
        ve_picture::PictureError::TooBig | ve_picture::PictureError::Encode => PictureError::TooBig,
    }
}

/// The picture of `cut` in `shot` at `scale`, headed `title`, with what the timelines on it told in `looked`.
pub(super) fn develop(
    shot: &Shot,
    cut: &Cut,
    looked: Vec<Looked>,
    (title, scale): (String, Percent<u8>),
) -> Result<PictureOwned, PictureError> {
    let what = match cut {
        Cut::Window => What::Window,
        Cut::Place(place) => What::Place(place),
        Cut::Lasso(outline) => What::Outline(outline),
    };
    let picture = shot.picture(what, f32::from(scale.get()) / 100.0, PICTURE_PIXELS_MAX);
    let (picture, png) = picture.ok_or(PictureError::Hidden)?.png(PICTURE_BYTES_MAX).map_err(why)?;
    let [width, height] = picture.size().map(|pixels| u32::try_from(pixels).unwrap_or(u32::MAX));
    Ok(PictureOwned {
        size: PictureSize {
            width,
            height,
            scale: Percent::new((picture.scale * 100.0).round().clamp(1.0, 100.0) as u8),
            length: Bytes::new(u32::try_from(png.len()).unwrap_or(u32::MAX)),
        },
        about: about(picture, looked, &title),
        png: MaxLen::new(png).map_err(|_over| PictureError::TooBig)?,
    })
}

/// What is on `picture`, its image left aside.
fn about(picture: Picture, looked: Vec<Looked>, title: &str) -> PictureAboutOwned {
    let at = |rect| picture.at(rect).map(on_picture);
    let timelines = cut_list(looked.into_iter().filter_map(|looked| looked.told(at)));
    let blanked = picture.blanked.iter().map(|blanked| Blanked {
        rect: on_picture(blanked.rect),
        why: match blanked.why {
            Why::Secret | Why::Holds(_) => BlankedWhy::Secret,
            Why::Over => BlankedWhy::Over,
        },
    });
    let left_out = picture.left_out + picture.parts.len().saturating_sub(PICTURE_WIDGETS_MAX);
    PictureAboutOwned {
        title: cut_text(title),
        timelines,
        blanked: cut_list::<_, PICTURE_BLANKS_MAX>(blanked),
        widgets_left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
        widgets: cut_list(picture.parts.iter().map(widget)),
    }
}

fn widget(part: &Part) -> WidgetSeenOwned {
    WidgetSeenOwned {
        kind: cut_text::<PICTURE_KIND_MAX>(&format!("{:?}", part.role)),
        name: cut_text(&part.name),
        value: cut_text(&part.value),
        rect: on_picture(part.rect),
        is_enabled: part.enabled,
    }
}

/// `rect`, in pixels of a picture, as the wire has it.
pub(super) fn on_picture(rect: Rect) -> PictureRect {
    let pixels = |at: f32| at.round() as u16;
    PictureRect {
        x: pixels(rect.min.x),
        y: pixels(rect.min.y),
        width: pixels(rect.width()),
        height: pixels(rect.height()),
    }
}
