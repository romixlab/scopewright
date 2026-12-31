//! A frame of a window as a frame of the film: the subject cut out, what the viewer may not see blanked, and scaled to the
//! size of the film. It runs on the film's thread.

use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};
use eventfull_export_video::{SIDE_MAX, SIDE_MIN};
use sw_api::sw_api_types::BlankedWhy;
use sw_api::sw_picture_api::video::FILMED_PIXELS_MAX;
use ve_picture::{Blank, Picture, Shot, Why};
use ww_si::Percent;

use crate::pictures::develop::Cut;
use crate::pictures::floats::Floats;

/// What a spot the viewer may not see is filled with.
// spirit-level: allow(ui-colour-literal) a blanked spot of a film is the same grey in every theme, as in `ve_picture`
const GREY: Color32 = Color32::from_rgb(110, 110, 118);

/// The mouse pointer, a character a pixel at 100 %: `#` its edge, `.` its inside.
const POINTER: [&str; 17] = [
    "#           ",
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.....##### ",
    "#..#..#     ",
    "#.# #..#    ",
    "##  #..#    ",
    "#    #..#   ",
    "     #..#   ",
    "      ##    ",
];

/// The width and the height of a film in pixels.
pub(super) type FilmSize = [u32; 2];

/// What of a window's frame is filmed.
#[derive(Clone)]
pub(super) struct Framing {
    /// The subject.
    pub(super) cut: Cut,
    /// What is not to be seen of it, in the window's points.
    pub(super) grey: Vec<Rect>,
    /// Where cameras are whose frames are not to be seen (CAM-3).
    pub(super) cameras: Vec<Rect>,
    /// The tiles there, for what floats over them.
    pub(super) floats: Floats,
    /// Where the mouse pointer is, when it is to be on the film.
    pub(super) pointer: Option<Pos2>,
}

/// How each frame of a film is made.
#[derive(Clone, Copy)]
pub(super) struct Look {
    /// Its size against the screen.
    pub(super) scale: Percent<u8>,
    /// What is around a subject that does not fill the film.
    pub(super) ground: Color32,
}

/// A frame of the film.
pub(super) struct Developed {
    pub(super) size: FilmSize,
    /// Its rows from the top, without gaps.
    pub(super) rgba: Vec<u8>,
    /// The kinds of things blanked on it.
    pub(super) blanked: Vec<BlankedWhy>,
}

/// The frame of the film that `shot` gives: `framing` in `look`, fitted into `size`; without one its own size is taken.
/// `None` when nothing of the subject is in the window.
pub(super) fn develop_frame(shot: &Shot, framing: &Framing, look: Look, size: Option<FilmSize>) -> Option<Developed> {
    let mut picture = fitted(shot, &framing.cut, look.scale, size.unwrap_or([SIDE_MAX; 2]))?;
    let mut blanked: Vec<BlankedWhy> = Vec::new();
    for why in picture.blanked.iter().map(|blanked| told(blanked.why)) {
        if !blanked.contains(&why) {
            blanked.push(why);
        }
    }
    let grey: Vec<Rect> = {
        let floats = framing.floats.private(shot).into_iter().map(|(rect, _)| rect);
        framing.grey.iter().copied().chain(floats).filter_map(|rect| picture.at(rect)).collect()
    };
    let cameras: Vec<Rect> = framing.cameras.iter().filter_map(|rect| picture.at(*rect)).collect();
    for rect in grey.iter().chain(&cameras) {
        fill(&mut picture, rect.expand(1.0), GREY);
    }
    if !cameras.is_empty() {
        blanked.push(BlankedWhy::Camera);
    }
    if !grey.is_empty() && !blanked.contains(&BlankedWhy::Secret) {
        blanked.push(BlankedWhy::Secret);
    }
    if let Some(at) = framing.pointer {
        let per_point = shot.pixels_per_point() * picture.scale;
        point(&mut picture, at, per_point);
    }
    let size = size.unwrap_or_else(|| size_of(picture.size()));
    Some(Developed { size, rgba: on_ground(&picture, size, look.ground), blanked })
}

/// As the clip tells why something is blanked.
fn told(why: Why) -> BlankedWhy {
    match why {
        Why::Secret | Why::Holds(_) => BlankedWhy::Secret,
        Why::Over => BlankedWhy::Over,
    }
}

/// The picture of `cut` at `scale`, smaller where it does not fit into `room`. A pixel too many is cut off later.
fn fitted(shot: &Shot, cut: &Cut, scale: Percent<u8>, room: FilmSize) -> Option<Picture> {
    let take = |scale: f32| shot.picture_without(Blank::NOTHING, cut.what(), scale, FILMED_PIXELS_MAX as usize);
    let picture = take((f32::from(scale.get()) / 100.0).clamp(0.01, 1.0))?;
    let [width, height] = picture.size().map(|side| side.max(1) as f32);
    let [wide, high] = room.map(|side| side as f32);
    if width <= wide + 1.0 && height <= high + 1.0 {
        return Some(picture);
    }
    take(picture.scale * (wide / width).min(high / height))
}

/// The size of a film whose first picture has `size`: what the encoder takes.
fn size_of(size: [usize; 2]) -> FilmSize {
    size.map(|side| u32::try_from(side).unwrap_or(SIDE_MAX).clamp(SIDE_MIN, SIDE_MAX) & !1)
}

/// Fills `rect`, in pixels of `picture`, with `colour`.
fn fill(picture: &mut Picture, rect: Rect, colour: Color32) {
    let [width, height] = picture.size();
    let (from, to) = (rect.min.floor(), rect.max.ceil());
    let columns = (from.x.max(0.0) as usize)..(to.x.max(0.0) as usize).min(width);
    let rows = (from.y.max(0.0) as usize)..(to.y.max(0.0) as usize).min(height);
    for line in picture.image.pixels_mut().chunks_exact_mut(width.max(1)).skip(rows.start).take(rows.len()) {
        if let Some(pixels) = line.get_mut(columns.clone()) {
            pixels.fill(colour);
        }
    }
}

/// Draws the mouse pointer at `at` of the window on `picture`, which has `per_point` pixels a point.
fn point(picture: &mut Picture, at: Pos2, per_point: f32) {
    let Some(tip) = picture.at(Rect::from_min_size(at, Vec2::splat(1.0))).map(|rect| rect.min) else {
        return;
    };
    for (row, line) in POINTER.iter().enumerate() {
        for (column, dot) in line.chars().enumerate() {
            let colour = match dot {
                // spirit-level: allow(ui-colour-literal) the pointer looks the same in every theme
                '#' => Color32::BLACK,
                // spirit-level: allow(ui-colour-literal) as its edge
                '.' => Color32::WHITE,
                _ => continue,
            };
            let from = tip + vec2(column as f32, row as f32) * per_point;
            // whole pixels, so that no dot covers half of the next
            let from = pos2(from.x.round(), from.y.round());
            let to = tip + vec2(column as f32 + 1.0, row as f32 + 1.0) * per_point;
            fill(picture, Rect::from_min_max(from, pos2(to.x.round(), to.y.round())), colour);
        }
    }
}

/// The rows of a frame of `size` with `picture` in its middle on `ground`; what stands out is cut off.
fn on_ground(picture: &Picture, size: FilmSize, ground: Color32) -> Vec<u8> {
    let [wide, high] = size.map(|side| side as usize);
    let [width, height] = picture.size();
    let mut rgba = ground.to_array().repeat(wide * high);
    let (left, top) = (wide.saturating_sub(width) / 2, high.saturating_sub(height) / 2);
    let lines = rgba.chunks_exact_mut(wide.max(1) * 4).skip(top);
    for (line, pixels) in lines.zip(picture.image.pixels().chunks_exact(width.max(1))) {
        let dots = line.chunks_exact_mut(4).skip(left);
        for (dot, pixel) in dots.zip(pixels) {
            dot.copy_from_slice(&pixel.to_array());
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_has_even_sides_the_encoder_takes() {
        assert_eq!(size_of([641, 361]), [640, 360]);
        assert_eq!(size_of([5_000, 3]), [SIDE_MAX, SIDE_MIN], "a lane is wide and low");
    }

    #[test]
    fn the_pointer_is_a_picture_of_even_lines() {
        assert!(POINTER.iter().all(|line| line.len() == POINTER[0].len()), "each line is as long as the first");
    }
}
