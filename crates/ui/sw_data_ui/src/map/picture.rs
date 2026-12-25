//! The cells of a map as one texture, a colour for each pixel.
//!
//! The texture is made when the cells, their colours or the pixels change, and no other frame touches it. Each cell
//! has its true width in it, whatever the axes are. While a finer read is on its way, the texture is drawn stretched.

use egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureId, TextureOptions, pos2};
use eventfull_dataset_view::{BlockShown, Map, ValueRange};
use eventfull_view::heatmap::ColourMap;
use std::ops::Range;

/// The name of the texture.
pub(super) const TEXTURE: &str = "sw_data_ui.map";
/// The steps the colours are taken in: more than a screen tells apart.
const STEPS: usize = 256;

/// What a texture shows; with the same look it is not made again.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    /// The numbers at the ends of the colours; none without a finite cell.
    pub(super) range: Option<ValueRange>,
    /// The colours.
    pub(super) colours: ColourMap,
    /// Which number colours a pixel of several cells.
    pub(super) block: BlockShown,
    /// Its width and its height.
    pub(super) pixels: [usize; 2],
}

/// The texture of a map, kept between frames.
#[derive(Default)]
pub(super) struct Picture {
    held: Option<Held>,
}

struct Held {
    look: Look,
    /// The window it was made for: a texture is of one alone
    ctx: Context,
    texture: TextureHandle,
}

impl Picture {
    /// Drops the texture: its cells were read anew.
    pub(super) fn forget(&mut self) {
        self.held = None;
    }

    /// The texture of `laid` with `look`, made if the one held shows anything else.
    pub(super) fn show(&mut self, ctx: &Context, laid: &Map, look: Look) -> TextureId {
        if let Some(held) = self.held.as_ref().filter(|held| held.look == look && held.ctx == *ctx) {
            return held.texture.id();
        }
        let texture = ctx.load_texture(TEXTURE, image(laid, &look), TextureOptions::NEAREST);
        let id = texture.id();
        self.held = Some(Held { look, ctx: ctx.clone(), texture });
        id
    }
}

/// Where the picture of `laid` lies in `area`, which shows `now`: the same place, unless the axes moved since the read.
pub(super) fn place(area: Rect, now: &Map, laid: &Map) -> Option<Rect> {
    let (across, up) = (&laid.across.values.range, &laid.up.values.range);
    let x = |v| Some(area.left() + now.across.values.px(v)? as f32);
    let y = |v| Some(area.bottom() - now.up.values.px(v)? as f32);
    let placed = Rect::from_min_max(pos2(x(across.lo)?, y(up.hi)?), pos2(x(across.hi)?, y(up.lo)?));
    placed.is_finite().then_some(placed)
}

/// The cells of `laid` in colours, the highest row first; a missing one is clear.
fn image(laid: &Map, look: &Look) -> ColorImage {
    let [width, height] = look.pixels;
    let columns = cells_of_pixels(&laid.across.edges, laid.size.width, width);
    let rows = cells_of_pixels(&laid.up.edges, laid.size.height, height);
    let (numbers, better): (&[f64], fn(f64, f64) -> f64) = match look.block {
        BlockShown::Greatest => (&laid.greatest, f64::max),
        BlockShown::Least => (&laid.least, f64::min),
    };
    let colours = Colours::new(look.colours, look.range);
    let side = laid.across.cells.len();
    let mut pixels = Vec::with_capacity(width * height);
    for rows in rows.iter().rev() {
        pixels.extend(columns.iter().map(|columns| {
            let line = |row: usize| numbers.get(row * side + columns.start..row * side + columns.end);
            let lines = rows.clone().filter_map(line);
            // f64's max and min leave a NaN out
            colours.of(lines.flatten().copied().fold(f64::NAN, better))
        }));
    }
    ColorImage::new(look.pixels, pixels)
}

/// The cells of each of `pixels` along an axis `length` points long, by the `edges` of the cells: the one at the
/// pixel's middle, and with it each cell narrower than a pixel that lies there, so none is lost between two.
fn cells_of_pixels(edges: &[f64], length: f64, pixels: usize) -> Vec<Range<usize>> {
    let each = length / pixels.max(1) as f64;
    let mut cells: Vec<_> = (0..pixels)
        .map(|pixel| {
            let after = edges.partition_point(|edge| *edge <= (pixel as f64 + 0.5) * each);
            if after == 0 || after >= edges.len() {
                0..0
            } else {
                after - 1..after
            }
        })
        .collect();
    for (cell, ends) in edges.windows(2).enumerate() {
        let [low, high] = ends else { continue };
        if high - low >= each {
            continue;
        }
        let pixel = (low.midpoint(*high) / each) as usize;
        if let Some(seen) = cells.get_mut(pixel) {
            *seen = if seen.start == seen.end {
                cell..cell + 1
            } else {
                seen.start.min(cell)..seen.end.max(cell + 1)
            };
        }
    }
    cells
}

/// The colours between two numbers.
struct Colours {
    steps: Vec<Color32>,
    range: Option<ValueRange>,
}

impl Colours {
    fn new(map: ColourMap, range: Option<ValueRange>) -> Self {
        let last = (STEPS - 1) as f64;
        Self {
            steps: (0..STEPS).map(|step| colour(map, step as f64 / last)).collect(),
            range,
        }
    }

    /// The colour of `v`, clear for a missing one. Beyond an end it is that end's; where both ends are one number, the
    /// middle one.
    fn of(&self, v: f64) -> Color32 {
        if v.is_nan() {
            return Color32::TRANSPARENT;
        }
        let share = self.range.map_or(f64::NAN, |range| (v - range.lo) / (range.hi - range.lo));
        let share = if share.is_nan() { 0.5 } else { share.clamp(0.0, 1.0) };
        let step = (share * (STEPS - 1) as f64).round() as usize;
        self.steps.get(step).copied().unwrap_or(Color32::TRANSPARENT)
    }
}

/// The colour at `share` along `map`.
pub(super) fn colour(map: ColourMap, share: f64) -> Color32 {
    map.colour(share).map_or(Color32::TRANSPARENT, |[r, g, b]| Color32::from_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::{Axis, Conditions, MemoryGrid, Quantity, Unit};
    use eventfull_dataset_view::{MapSpec, Size};

    const SIZE: Size = Size { width: 100.0, height: 20.0 };

    /// `cells` in rows of the places `across`, upwards at 0, 1, 2.
    fn laid(across: &[f64], cells: Vec<f64>) -> Map {
        let rows = u32::try_from(cells.len() / across.len()).expect("a few rows");
        let axes = [
            Axis::regular("up", "", 0.0, 1.0, rows).expect("an even axis"),
            Axis::listed("across", "", across).expect("a rising axis"),
        ];
        let quantity = Quantity { name: "level".into(), unit: Unit::none() };
        let grid = MemoryGrid::new(axes.into(), quantity, Conditions::default(), cells).expect("a cell each");
        Map::layout(&grid, &MapSpec::first(&grid).expect("two axes"), SIZE).expect("laid out")
    }

    fn look(laid: &Map, pixels: [usize; 2]) -> Look {
        Look {
            range: laid.range,
            colours: ColourMap::Cividis,
            block: BlockShown::Greatest,
            pixels,
        }
    }

    #[test]
    fn a_cell_has_its_true_width_and_a_missing_one_is_clear() {
        // edges at −0.5, 0.5, 2.5 and 5.5: widths of 1, 2 and 3
        let laid = laid(&[0.0, 1.0, 4.0], vec![1.0, 2.0, 3.0, 4.0, f64::NAN, 6.0]);
        let image = image(&laid, &look(&laid, [600, 2]));
        let counted = |row: usize, colour: Color32| {
            let pixels = &image.pixels[row * 600..(row + 1) * 600];
            pixels.iter().filter(|pixel| **pixel == colour).count()
        };
        assert_eq!(counted(1, colour(ColourMap::Cividis, 0.0)), 100, "the lowest row is the last");
        assert_eq!(counted(0, Color32::TRANSPARENT), 200);
        assert_eq!(counted(0, colour(ColourMap::Cividis, 1.0)), 300);
    }

    #[test]
    fn no_peak_is_lost_between_two_pixels() {
        let places: Vec<f64> = (0..100).map(f64::from).collect();
        for peak in 0..100 {
            let cells = (0..100).map(|at| if at == peak { 9.0 } else { 1.0 }).collect();
            let laid = laid(&places, cells);
            let image = image(&laid, &look(&laid, [40, 1]));
            assert!(image.pixels.contains(&colour(ColourMap::Cividis, 1.0)), "the peak at {peak}");
        }
    }

    #[test]
    fn cells_of_one_number_and_infinite_ones_have_a_colour() {
        let one = Colours::new(ColourMap::Grey, ValueRange::new(5.0, 5.0));
        assert_eq!(one.of(5.0), colour(ColourMap::Grey, 128.0 / 255.0));
        let two = Colours::new(ColourMap::Grey, ValueRange::new(0.0, 1.0));
        assert_eq!((two.of(f64::INFINITY), two.of(f64::NEG_INFINITY)), (Color32::WHITE, Color32::BLACK));
    }

    #[test]
    fn the_texture_is_made_when_the_cells_or_the_colours_change_and_not_else() {
        let ctx = Context::default();
        let laid = laid(&[0.0, 1.0], vec![1.0, 2.0]);
        let mut picture = Picture::default();
        let made = |picture: &mut Picture, look: Look| {
            picture.show(&ctx, &laid, look);
            let mut delta = ctx.tex_manager().write().take_delta();
            let set = delta.set.len();
            // the test's screen has taken them all
            delta.clear();
            set
        };
        let first = look(&laid, [40, 20]);
        made(&mut picture, first.clone());
        assert_eq!(made(&mut picture, first.clone()), 0, "nothing changed");
        assert_eq!(made(&mut picture, Look { colours: ColourMap::Magma, ..first.clone() }), 1);
        made(&mut picture, first.clone());
        picture.forget();
        assert_eq!(made(&mut picture, first), 1, "the cells were read anew");
        picture.forget();
        ctx.tex_manager().write().take_delta().clear();
    }
}
