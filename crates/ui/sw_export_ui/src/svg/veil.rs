//! What a picture of a part of a window shows of the shapes of that window.
//!
//! Pixels hide what lies under them; the text of an SVG does not, as its reader takes it out. So each character that is
//! outside the picture, cut off, under a blank place or under something opaque goes, and so does each shape of which
//! nothing is seen.

use egui::emath::{Rot2, TSTransform};
use egui::epaint::text::{ByteIndex, ByteRangeExt as _, Galley, LayoutJob};
use egui::epaint::{ClippedShape, RectShape, TextShape};
use egui::{Color32, Pos2, Rect, Shape};
use eventfull_export_picture::{PictureError, SVG_SHAPES_MAX};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Most opaque rectangles that hide what lies under them; a view with more has no SVG, so none shows what it hides.
const OPAQUE_MAX: usize = 4_096;

/// The shortest side of a rectangle that hides a character, in points: a character is no smaller.
const OPAQUE_SIDE_MIN: f32 = 4.0;

/// How far the text of a galley is searched for the character of the next glyph, as the writer of the SVG does.
const TEXT_SKIP_MAX: usize = 8;

/// The vertices of a glyph.
const VERTICES: usize = 4;

/// What takes the place of a hidden character: the writer of the SVG leaves a gap for it.
const GAP: char = '\t';

/// What of `shapes`, from the lowest to the highest in points of a window, a picture of `page` shows where the places
/// `blank` of the window are covered. They are moved so that the picture begins at zero.
///
/// # Errors
///
/// When there are more shapes than an SVG takes.
pub fn cut(shapes: Vec<ClippedShape>, page: Rect, blank: &[Rect]) -> Result<Vec<ClippedShape>, PictureError> {
    let mut flat = Vec::new();
    for ClippedShape { clip_rect, mut shape, transform_after_tessellation } in shapes {
        shape.transform(transform_after_tessellation);
        flatten(clip_rect.intersect(page), shape, &mut flat)?;
    }
    let mut above = blank.to_vec();
    let mut seen = Vec::with_capacity(flat.len());
    // from the top down: what lies over a shape is known once it is its turn
    for (clip, mut shape) in flat.into_iter().rev() {
        let bounds = shape.visual_bounding_rect().intersect(clip);
        // what has no bounds, such as a mark between layers, draws nothing
        if !bounds.is_positive() || above.iter().any(|over| over.contains_rect(bounds)) {
            continue;
        }
        if let Shape::Text(text) = &mut shape {
            hide(text, |at| clip.contains(at) && !above.iter().any(|over| over.contains(at)));
        }
        if let Some(over) = opaque(&shape, clip) {
            above.push(over);
            if above.len() > OPAQUE_MAX + blank.len() {
                return Err(PictureError::TooManyShapes);
            }
        }
        shape.transform(TSTransform::from_translation(-page.min.to_vec2()));
        seen.push(ClippedShape::new(clip.translate(-page.min.to_vec2()), shape));
    }
    seen.reverse();
    Ok(seen)
}

/// Takes the lists of shapes apart.
fn flatten(clip: Rect, shape: Shape, flat: &mut Vec<(Rect, Shape)>) -> Result<(), PictureError> {
    if let Shape::Vec(shapes) = shape {
        return shapes.into_iter().try_for_each(|shape| flatten(clip, shape, flat));
    }
    // what is beside the picture is the most of a window, and no part of the limit
    if matches!(shape, Shape::Noop) || !clip.is_positive() {
        return Ok(());
    }
    if flat.len() >= SVG_SHAPES_MAX {
        return Err(PictureError::TooManyShapes);
    }
    flat.push((clip, shape));
    Ok(())
}

/// The place where `shape` hides all that lies under it, where it is large enough to hide a character.
fn opaque(shape: &Shape, clip: Rect) -> Option<Rect> {
    let Shape::Rect(RectShape { rect, corner_radius, fill, blur_width, brush, angle, .. }) = shape else {
        return None;
    };
    let is_plain = fill.is_opaque() && brush.is_none() && *blur_width <= 0.0 && *angle == 0.0;
    // what shows beside a round corner is left where it is
    let round = f32::from(corner_radius.nw.max(corner_radius.ne).max(corner_radius.sw).max(corner_radius.se));
    let inner = rect.shrink(round * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).intersect(clip);
    (is_plain && inner.width() >= OPAQUE_SIDE_MIN && inner.height() >= OPAQUE_SIDE_MIN).then_some(inner)
}

/// Takes the characters out of `text` whose middle is not `seen`.
fn hide(text: &mut TextShape, seen: impl Fn(Pos2) -> bool) {
    let turn = Rot2::from_angle(text.angle);
    let mut hidden: Vec<Vec<usize>> = Vec::with_capacity(text.galley.rows.len());
    for row in &text.galley.rows {
        let middle = row.pos.y + row.size.y / 2.0;
        let is_hidden = |(at, glyph): (usize, &egui::epaint::text::Glyph)| {
            let across = row.pos.x + (glyph.pos.x + glyph.max_x()) / 2.0;
            (!seen(text.pos + turn * egui::vec2(across, middle))).then_some(at)
        };
        hidden.push(row.glyphs.iter().enumerate().filter_map(is_hidden).collect());
    }
    if hidden.iter().any(|row| !row.is_empty()) {
        blot(Arc::make_mut(&mut text.galley), &hidden);
    }
}

/// Puts a [GAP] in the place of the `hidden` glyphs of each row, in the rows and in the text they were laid out from.
fn blot(galley: &mut Galley, hidden: &[Vec<usize>]) {
    let mut places = BTreeSet::new();
    let mut next = 0;
    for (row, hidden) in galley.rows.iter_mut().zip(hidden) {
        let row = Arc::make_mut(&mut row.row);
        for (at, glyph) in row.glyphs.iter_mut().enumerate() {
            let rest = galley.job.text.get(next..).unwrap_or_default();
            // what ends a shortened line is not in the text
            let found = rest
                .char_indices()
                .take(TEXT_SKIP_MAX)
                .find(|(_, c)| *c == glyph.chr)
                .map(|(offset, _)| next + offset);
            if let Some(place) = found {
                next = place + glyph.chr.len_utf8();
            }
            if hidden.binary_search(&at).is_ok() {
                places.extend(found);
                glyph.chr = GAP;
                // an icon is drawn from these, with the text around it
                let first = glyph.first_vertex as usize;
                let drawn = row.visuals.mesh.vertices.get_mut(first..first + VERTICES).filter(|_| !glyph.uv_rect.is_nothing());
                drawn.into_iter().flatten().for_each(|vertex| vertex.color = Color32::TRANSPARENT);
            }
        }
    }
    let job = blotted(&galley.job, &places);
    galley.job = Arc::new(job);
}

/// `job` with a [GAP] for each character that begins at one of `places`, its sections over the same text as before.
fn blotted(job: &LayoutJob, places: &BTreeSet<usize>) -> LayoutJob {
    let mut job = job.clone();
    let was = std::mem::take(&mut job.text);
    // where each character of the text was and is
    let mut moved: Vec<(usize, usize)> = Vec::with_capacity(was.len() + 1);
    for (at, c) in was.char_indices() {
        moved.push((at, job.text.len()));
        job.text.push(if places.contains(&at) { GAP } else { c });
    }
    moved.push((was.len(), job.text.len()));
    let now = |place: usize| {
        let at = moved.partition_point(|(was, _)| *was < place).min(moved.len().saturating_sub(1));
        ByteIndex(moved.get(at).map_or(0, |(_, now)| *now))
    };
    for section in &mut job.sections {
        let range = section.byte_range.as_usize();
        section.byte_range = now(range.start)..now(range.end);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{FontId, pos2, vec2};
    use eventfull_export_picture::{Drawing, PictureSize};

    const PAGE: Rect = Rect { min: pos2(100.0, 50.0), max: pos2(300.0, 150.0) };

    /// The text elements of a picture of [PAGE] of what `paint` paints, its places `blank` covered.
    fn told(paint: impl Fn(&egui::Painter), blank: &[Rect]) -> String {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| paint(&ui.painter().with_clip_rect(Rect::EVERYTHING)));
        output.textures_delta.clear();
        let shapes = cut(output.shapes, PAGE, blank).expect("few shapes");
        let size = PictureSize::new(PAGE.size(), 1.0).expect("a size");
        let fonts = ctx.fonts(|fonts| fonts.definitions().clone());
        let drawing = Drawing::new(shapes, size, Color32::WHITE, &fonts).expect("few shapes");
        let over = crate::svg::OverSvg::default();
        let svg = crate::svg::svg_text(&drawing, None, ("page", &over), 1_000_000).expect("plain text");
        String::from_utf8(svg).expect("text")
    }

    fn write(painter: &egui::Painter, at: Pos2, text: &str) {
        painter.text(at, egui::Align2::LEFT_TOP, text, FontId::monospace(10.0), Color32::BLACK);
    }

    #[test]
    fn a_text_beside_the_picture_is_not_in_its_file() {
        let svg = told(
            |painter| {
                write(painter, pos2(120.0, 60.0), "shown");
                write(painter, pos2(10.0, 60.0), "neighbour");
                write(painter, pos2(120.0, 200.0), "below");
            },
            &[],
        );
        assert!(svg.contains(">shown<"), "{svg}");
        assert!(!svg.contains("neighbour") && !svg.contains("below"), "{svg}");
    }

    #[test]
    fn the_part_of_a_text_that_is_cut_off_is_not_in_the_file() {
        // the last characters reach past the right edge
        let svg = told(|painter| write(painter, pos2(270.0, 60.0), "abcdefghijklmnop"), &[]);
        assert!(svg.contains(">abc"), "{svg}");
        assert!(!svg.contains("mnop"), "{svg}");
    }

    #[test]
    fn a_text_under_a_blank_place_or_under_an_opaque_one_is_not_in_the_file() {
        let over = Rect::from_min_size(pos2(110.0, 100.0), vec2(150.0, 30.0));
        let paint = |fill: Color32| {
            move |painter: &egui::Painter| {
                write(painter, pos2(120.0, 60.0), "password");
                write(painter, pos2(120.0, 105.0), "under");
                painter.rect_filled(over, 0.0, fill);
                write(painter, pos2(120.0, 118.0), "upon");
            }
        };
        let blank = [Rect::from_min_size(pos2(115.0, 55.0), vec2(120.0, 20.0))];
        let svg = told(paint(Color32::WHITE), &blank);
        assert!(svg.contains(">upon<"), "{svg}");
        assert!(!svg.contains("password") && !svg.contains("under"), "{svg}");
        let clear = told(paint(Color32::from_black_alpha(40)), &[]);
        assert!(clear.contains(">under<") && clear.contains(">password<"), "what shows through stays: {clear}");
    }

    #[test]
    fn what_is_left_of_a_text_keeps_the_format_of_its_section() {
        let text = "\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}\u{e4}red";
        let paint = |painter: &egui::Painter| {
            let mut job = LayoutJob::default();
            let format = |color| egui::TextFormat::simple(FontId::monospace(10.0), color);
            let (plain, red) = text.split_at(text.len() - 3);
            job.append(plain, 0.0, format(Color32::BLACK));
            job.append(red, 0.0, format(Color32::RED));
            let galley = painter.layout_job(job);
            // the picture begins right where the red text does
            let plain = galley.size().x * 12.0 / 15.0;
            painter.galley(pos2(PAGE.min.x - plain, 60.0), galley, Color32::BLACK);
        };
        let svg = told(paint, &[]);
        let red = svg.lines().find(|line| line.contains(">red<")).expect("the red text");
        assert!(red.contains("fill=\"#ff0000\""), "{red}");
        assert!(!svg.contains('\u{e4}'), "{svg}");
    }
}
