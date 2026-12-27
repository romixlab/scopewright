//! Many frames of a film on one picture, each with its times below it.
//!
//! The title and the times are drawn in the font the app writes code in: `skrifa` gives the outlines, `vello_cpu` fills
//! them.

use crate::frames::{Asked, begins, clip_time, playhead};
use crate::read::{ClipRead, Pixels, Unread, not_read, open, percent, picture};
use epaint_default_fonts::HACK_REGULAR;
use eventfull_export_video::Movie;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider as _};
use std::fs::File;
use std::time::Duration;
use sw_api_types::{PictureRect, SessionTime, cut_list};
use sw_picture_api::PICTURE_PIXELS_MAX;
use sw_picture_api::video::{ClipSpan, SHEET_CELLS_MAX, SheetCell, SheetOwned, SheetTimesOwned, VideoError};
use vello_cpu::{Pixmap, RenderContext, Resources, color, kurbo};

/// The space around the frames and between them, in pixels.
const GAP: usize = 8;
/// The height of the text on a sheet, in pixels, and on one narrower than [WIDE].
const TEXT: f32 = 16.0;
const TEXT_SMALL: f32 = 11.0;
/// The width from which a sheet has the larger text, in pixels.
const WIDE: usize = 800;

/// The colour between the frames, that of the title and the times in the film, and that of the playhead's times.
const GROUND: [u8; 3] = [24, 24, 27];
const INK: [u8; 3] = [236, 236, 240];
const PLAYHEAD_INK: [u8; 3] = [255, 190, 90];

/// The frames of `clip` at `times` on one picture `width` pixels wide.
///
/// # Errors
///
/// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
pub(crate) fn sheet(clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError> {
    let places = places(clip, times)?;
    let asked = match times {
        SheetTimesOwned::At(times) => times.iter().map(|at| Asked::new(clip, *at)).collect::<Result<Vec<_>, _>>()?,
        _ => places.into_iter().map(Asked::place).collect(),
    };
    drawn(clip, &asked, usize::from(width)).map_err(|why| not_read(&why))
}

/// The sheet of the frames `asked`, their size halved until its PNG is short enough.
fn drawn(clip: &ClipRead, asked: &[Asked], width: usize) -> Result<SheetOwned, Unread> {
    let mut movie = open(clip)?;
    let film = movie.size().map(|side| side as usize);
    let letters = Letters::new(text_size(width))?;
    let plan = Plan::of((clip, asked), &letters, (width, film));
    let mut grid = plan.grid(film[0]).ok_or(Unread::NoRoom)?;
    let mut shots = shots(clip, &mut movie, (asked, grid.frame))?;
    loop {
        let sheet = drawing(&clip.info.title, &letters, (&plan, &grid), &shots);
        if let Some(png) = sheet.png()? {
            return Ok(SheetOwned {
                cells: cut_list(cells(&grid, &shots)),
                picture: picture(clip, sheet.size, percent(grid.frame[0], film[0]), png),
            });
        }
        grid = plan.halved(&grid).ok_or(Unread::NoRoom)?;
        for shot in &mut shots {
            shot.pixels = shot.pixels.scaled(grid.frame);
        }
    }
}

/// The size of the text on a sheet `width` pixels wide.
const fn text_size(width: usize) -> f32 {
    if width < WIDE { TEXT_SMALL } else { TEXT }
}

/// Where each of the `shots` is on the sheet, and its times.
fn cells(grid: &Grid, shots: &[Shot]) -> impl Iterator<Item = SheetCell> {
    (0..)
        .zip(shots)
        .map(|(place, shot)| SheetCell { at: shot.at, playhead: shot.playhead, rect: grid.rect(place) })
}

/// A frame for a cell of a sheet.
struct Shot {
    at: ClipSpan,
    playhead: Option<SessionTime>,
    pixels: Pixels,
}

/// The frames `asked` in `size`, in the order asked. They are read in the order of the film, so that each part of it is
/// decoded once, and only one of them is held in full.
fn shots(clip: &ClipRead, movie: &mut Movie<File>, (asked, size): (&[Asked], [usize; 2])) -> Result<Vec<Shot>, Unread> {
    let mut rising: Vec<(usize, Asked)> = asked.iter().copied().enumerate().collect();
    rising.sort_by_key(|(_, asked)| asked.read());
    let mut shots: Vec<(usize, Shot)> = Vec::with_capacity(rising.len());
    // from when until when the frame read last shows
    let mut shown = (Duration::ZERO, Duration::ZERO);
    for (place, asked) in rising {
        let again = shots.last().filter(|_| asked.read() < shown.1).map(|(_, shot)| shot.pixels.clone());
        let pixels = if let Some(pixels) = again {
            pixels
        } else {
            let frame = movie.frame(asked.read()).map_err(Unread::Film)?;
            shown = (frame.since, frame.until);
            Pixels::opaque(frame.size, &frame.rgba).scaled(size)
        };
        let at = begins(clip, asked, shown.0);
        shots.push((place, Shot { at, playhead: playhead(clip, at), pixels }));
    }
    shots.sort_by_key(|(place, _)| *place);
    Ok(shots.into_iter().map(|(_, shot)| shot).collect())
}

/// What a sheet has to hold. All sizes are in pixels.
struct Plan {
    width: usize,
    /// How many frames.
    // spirit-level: allow(exact-units-plain-number) divided among columns and rows, which are places in lists
    count: usize,
    /// The size of a frame of the film.
    film: [usize; 2],
    /// The height of a line of text.
    line: usize,
    /// The width of the longest time in the film.
    time: usize,
    /// The width of the longest time of the playhead; `None` without one.
    playhead: Option<usize>,
}

/// Where the frames of a sheet are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Grid {
    columns: usize,
    /// The size of each frame.
    frame: [usize; 2],
    /// The width a frame and its text have.
    cell: usize,
    /// The lines of text below a frame.
    lines: usize,
    /// The height of a line.
    line: usize,
}

impl Plan {
    /// What the sheet of the frames `asked` of `clip` holds, `width` wide, of a film whose frames are `film` large.
    fn of((clip, asked): (&ClipRead, &[Asked]), letters: &Letters, (width, film): (usize, [usize; 2])) -> Self {
        let longest = |texts: &mut dyn Iterator<Item = String>| texts.map(|text| letters.width(&text)).max();
        Self {
            width,
            count: asked.len(),
            film,
            line: letters.line,
            time: longest(&mut asked.iter().map(|asked| film_clock(asked.at))).unwrap_or(0),
            playhead: longest(&mut asked.iter().filter_map(|asked| playhead(clip, asked.at)).map(clock)),
        }
    }

    /// The places with the largest frames, none wider than `widest`. The playhead's times are left out where they do not
    /// fit, or where the frames would be less than half as wide with them.
    fn grid(&self, widest: usize) -> Option<Grid> {
        let one = self.with_lines(1, self.time, widest);
        let both = self.playhead.and_then(|playhead| self.with_lines(2, self.time.max(playhead), widest));
        let is_worth_it = |both: &Grid| one.is_none_or(|one| both.frame[0] * 2 >= one.frame[0]);
        both.filter(is_worth_it).or(one)
    }

    /// The places for frames at most half as wide as those of `grid`.
    fn halved(&self, grid: &Grid) -> Option<Grid> {
        let half = grid.frame[0] / 2;
        (half > 0).then(|| self.grid(half)).flatten()
    }

    /// The places with the largest frames above `lines` of text, the longest of them `text` wide.
    fn with_lines(&self, lines: usize, text: usize, widest: usize) -> Option<Grid> {
        let height = PICTURE_PIXELS_MAX.checked_div(self.width)?;
        let below = height.checked_sub(head(self.line))?;
        let grid = |columns: usize| {
            let column = (self.width.checked_sub(GAP)? / columns).checked_sub(GAP)?;
            let row = (below / self.count.div_ceil(columns)).checked_sub(lines * self.line + GAP)?;
            if column < text || row == 0 {
                return None;
            }
            let [film_width, film_height] = self.film;
            let wide = (row * film_width / film_height).min(column).min(widest).min(film_width).max(1);
            // a frame far higher than wide loses its shape before it is less than a pixel wide
            let high = (wide * film_height / film_width).clamp(1, row);
            Some(Grid {
                columns,
                frame: [wide, high],
                cell: wide.max(text),
                lines,
                line: self.line,
            })
        };
        // of columns that leave the frames as large, the most: the sheet is lower
        (1..=self.count).filter_map(grid).max_by_key(|grid| grid.frame[0])
    }
}

/// The height of the head of a sheet, whose lines are `line` high.
fn head(line: usize) -> usize {
    GAP + line + GAP
}

impl Grid {
    /// The left top corner of the frame at `place` in the order asked.
    fn corner(&self, place: usize) -> [usize; 2] {
        let (row, column) = (place / self.columns, place % self.columns);
        [GAP + column * (self.cell + GAP), head(self.line) + row * self.row()]
    }

    /// The height of a row with its text and the space below it.
    fn row(&self) -> usize {
        self.frame[1] + self.lines * self.line + GAP
    }

    /// Where the frame at `place` is on the sheet, whose sides are far below the limit of a rectangle.
    fn rect(&self, place: usize) -> PictureRect {
        let [x, y] = self.corner(place).map(|side| side as u16);
        let [width, height] = self.frame.map(|side| side as u16);
        PictureRect { x, y, width, height }
    }
}

/// The sheet of `shots`, headed `title`.
fn drawing(title: &str, letters: &Letters, (plan, grid): (&Plan, &Grid), shots: &[Shot]) -> Pixels {
    let height = head(plan.line) + plan.count.div_ceil(grid.columns) * grid.row();
    let mut sheet = Pixels::plain([plan.width, height], GROUND);
    let title = letters.cut(title, plan.width.saturating_sub(2 * GAP));
    letters.write(&mut sheet, (&title, INK), [GAP, GAP]);
    for (place, shot) in shots.iter().enumerate() {
        let [left, top] = grid.corner(place);
        sheet.put(&shot.pixels, [left, top]);
        let below = top + grid.frame[1];
        letters.write(&mut sheet, (&film_clock(shot.at), INK), [left, below]);
        if let Some(playhead) = shot.playhead.filter(|_| grid.lines > 1) {
            letters.write(&mut sheet, (&clock(playhead), PLAYHEAD_INK), [left, below + plan.line]);
        }
    }
    sheet
}

/// `at` as the ruler reads session time: hours, minutes, seconds and thousandths, before the start with a minus.
fn clock(at: SessionTime) -> String {
    let sign = if at.raw() < 0 { "-" } else { "" };
    format!("{sign}{}", since(Duration::from_nanos(at.raw().unsigned_abs())))
}

/// A time in the film in the words of [clock].
fn film_clock(at: ClipSpan) -> String {
    since(Duration::from_nanos(at.get()))
}

fn since(start: Duration) -> String {
    let (whole, part) = (start.as_secs(), start.subsec_millis());
    format!("{:02}:{:02}:{:02}.{part:03}", whole / 3600, whole / 60 % 60, whole % 60)
}

/// Writes text in one size. Every letter of the font is as wide as the others.
struct Letters {
    font: FontRef<'static>,
    size_px: f32,
    /// The width of a letter.
    advance: f32,
    /// How far below the top of a line its letters stand.
    base: f32,
    /// The height of a line.
    line: usize,
}

impl Letters {
    fn new(size: f32) -> Result<Self, Unread> {
        let font = FontRef::new(HACK_REGULAR).map_err(Unread::Font)?;
        let metrics = font.metrics(Size::new(size), LocationRef::default());
        let zero = font.charmap().map('0').unwrap_or(GlyphId::NOTDEF);
        let advance = font.glyph_metrics(Size::new(size), LocationRef::default()).advance_width(zero);
        Ok(Self {
            size_px: size,
            advance: advance.unwrap_or(size),
            base: metrics.ascent.ceil(),
            line: (metrics.ascent.ceil() - metrics.descent.floor()) as usize,
            font,
        })
    }

    /// The pixels `text` takes from left to right.
    fn width(&self, text: &str) -> usize {
        (text.chars().count() as f32 * self.advance).ceil() as usize
    }

    /// `text` as far as `width` pixels have room for it, with a mark where it is cut.
    fn cut(&self, text: &str, width: usize) -> String {
        if self.width(text) <= width {
            return text.to_owned();
        }
        let room = (width as f32 / self.advance) as usize;
        text.chars().take(room.saturating_sub(1)).chain(['…']).collect()
    }

    /// Writes `text` in its colour onto `sheet`, the top left corner of its line at `left` and `top`.
    fn write(&self, sheet: &mut Pixels, (text, ink): (&str, [u8; 3]), [left, top]: [usize; 2]) {
        let size = [self.width(text), self.line].map(|side| side.min(usize::from(u16::MAX)) as u16);
        if size.contains(&0) {
            return;
        }
        let covered = self.filled(text, size);
        let rows = sheet.rgb.chunks_exact_mut(sheet.size[0].max(1)).skip(top);
        for (row, covers) in rows.zip(covered.data_as_u8_slice().chunks_exact(usize::from(size[0]) * 4)) {
            for (pixel, [.., cover]) in row.iter_mut().skip(left).zip(covers.as_chunks::<4>().0) {
                for (value, ink) in pixel.iter_mut().zip(ink) {
                    let (cover, below) = (u32::from(*cover), 255 - u32::from(*cover));
                    *value = ((u32::from(ink) * cover + u32::from(*value) * below + 127) / 255) as u8;
                }
            }
        }
    }

    /// The letters of `text` in white on a picture of `width` and `height`, transparent elsewhere.
    fn filled(&self, text: &str, [width, height]: [u16; 2]) -> Pixmap {
        let (letters, outlines) = (self.font.charmap(), self.font.outline_glyphs());
        let mut context = RenderContext::new(width, height);
        context.set_paint(color::OpaqueColor::<color::Srgb>::WHITE);
        for (place, letter) in text.chars().enumerate() {
            // a letter the font has not is drawn as its empty box
            let glyph = letters.map(letter).unwrap_or(GlyphId::NOTDEF);
            let mut path = Path(kurbo::BezPath::new());
            let settings = DrawSettings::unhinted(Size::new(self.size_px), LocationRef::default());
            let is_drawn = outlines.get(glyph).is_some_and(|outline| outline.draw(settings, &mut path).is_ok());
            if is_drawn && !path.0.elements().is_empty() {
                let at = (f64::from(place as f32 * self.advance), f64::from(self.base));
                context.set_transform(kurbo::Affine::translate(at));
                context.fill_path(&path.0);
            }
        }
        context.flush();
        let mut filled = Pixmap::new(width, height);
        context.render(&mut filled, &mut Resources::new());
        filled
    }
}

/// The outline of a letter. A font counts upwards, a picture downwards.
struct Path(kurbo::BezPath);

/// A point of a font's outline on a picture.
fn point(x: f32, y: f32) -> (f64, f64) {
    (f64::from(x), -f64::from(y))
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(point(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(point(x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(point(cx0, cy0), point(x, y));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(point(cx0, cy0), point(cx1, cy1), point(x, y));
    }

    fn close(&mut self) {
        self.0.close_path();
    }
}

/// The times of the clip that `times` names, in the order asked.
///
/// # Errors
///
/// [VideoError::NoSuchTime] for one past the clip, and for none.
pub(crate) fn places(clip: &ClipRead, times: &SheetTimesOwned) -> Result<Vec<ClipSpan>, VideoError> {
    let places = match times {
        SheetTimesOwned::Even(count) => {
            let count = u64::from(count.get()).min(SHEET_CELLS_MAX as u64);
            // the last one is a moment before the end, where the last frame stands
            let last = clip.info.length.get().saturating_sub(1);
            let place = |n: u64| ClipSpan::new((u128::from(last) * u128::from(n) / u128::from((count - 1).max(1))) as u64);
            (0..count).map(place).collect()
        }
        SheetTimesOwned::At(times) => times.iter().map(|at| clip_time(clip, *at)).collect::<Result<Vec<_>, _>>()?,
        SheetTimesOwned::Unknown(_) => Vec::new(),
    };
    if places.is_empty() || clip.info.length.get() == 0 {
        return Err(VideoError::NoSuchTime);
    }
    Ok(places)
}

#[cfg(test)]
mod tests {
    use super::{GAP, Grid, Letters, PICTURE_PIXELS_MAX, Plan, TEXT, TEXT_SMALL, WIDE, clock, head};
    use sw_api_types::SessionTime;
    use ww_si::Nanos;

    const TIME: &str = "00:00:05.250";

    fn plan(width: usize, count: usize, film: [usize; 2]) -> Plan {
        let letters = Letters::new(if width < WIDE { TEXT_SMALL } else { TEXT }).expect("the font reads");
        let time = letters.width(TIME);
        Plan {
            width,
            count,
            film,
            line: letters.line,
            time,
            playhead: Some(time),
        }
    }

    #[test]
    fn a_time_reads_as_the_ruler_writes_it() {
        let told = |nanos| clock(SessionTime::new(Nanos::new(nanos)));
        assert_eq!(told(5_250_999_999), TIME);
        assert_eq!(told(-3_723_456_000_000), "-01:02:03.456");
        assert_eq!(told(i64::MIN), "-2562047:47:16.854");
    }

    #[test]
    fn every_sheet_has_room_for_its_frames_and_stays_within_the_pixels_of_a_picture() {
        for width in [100, 101, 799, 800, 1600, 4096] {
            for count in [1, 2, 5, 12, 24] {
                for film in [[1920, 1080], [1080, 1920], [64, 32], [4096, 16], [16, 4096]] {
                    let plan = plan(width, count, film);
                    let grid = plan.grid(film[0]).expect("there is room");
                    let what = format!("{count} frames of {film:?} on {width}: {grid:?}");
                    let height = head(plan.line) + count.div_ceil(grid.columns) * grid.row();
                    assert!(width * height <= PICTURE_PIXELS_MAX, "{what}");
                    assert!(GAP + grid.columns * (grid.cell + GAP) <= width, "{what}");
                    assert!(grid.cell >= plan.time, "its time fits: {what}");
                    assert!(grid.frame[0] <= film[0] && grid.frame[1] <= film[1], "none is made larger: {what}");
                }
            }
        }
    }

    #[test]
    fn the_columns_are_those_that_leave_the_frames_largest() {
        let of = |width, count, film| plan(width, count, film).grid(film[0]).expect("there is room");
        assert_eq!(of(1600, 1, [1920, 1080]).columns, 1);
        assert_eq!(of(100, 24, [1920, 1080]).columns, 1, "a time is as wide as the sheet");
        assert_eq!(of(4096, 2, [1920, 1080]).columns, 2);
        let grid = of(1600, 12, [1920, 1080]);
        assert_eq!(grid.columns, 3, "four rows of three are higher than wide, but larger than any other: {grid:?}");
        assert_eq!(of(1600, 3, [64, 32]).frame, [64, 32], "a small frame keeps its size");
        assert_eq!(plan(1600, 12, [1920, 1080]).grid(200).map(|grid| grid.frame), Some([200, 112]));
    }

    #[test]
    fn a_long_time_of_the_playhead_is_left_out_of_a_narrow_sheet() {
        let wide = plan(100, 2, [64, 32]);
        assert_eq!(wide.grid(64).map(|grid| grid.lines), Some(2));
        let long = Plan { playhead: Some(120), ..plan(100, 2, [64, 32]) };
        assert_eq!(long.grid(64).map(|grid| grid.lines), Some(1));
        let none = Plan { playhead: None, ..plan(100, 2, [64, 32]) };
        assert_eq!(none.grid(64).map(|grid| grid.lines), Some(1));
        assert_eq!(Plan { time: 120, ..none }.grid(64), None::<Grid>, "without a time there is no sheet");
    }

    #[test]
    fn a_title_is_cut_where_its_room_ends() {
        let letters = Letters::new(TEXT).expect("the font reads");
        assert_eq!(letters.cut("Timeline", letters.width("Timeline")), "Timeline");
        assert_eq!(letters.cut("Timeline", letters.width("Time")), "Tim…");
        assert_eq!(letters.cut("Timeline", 0), "…");
    }
}
