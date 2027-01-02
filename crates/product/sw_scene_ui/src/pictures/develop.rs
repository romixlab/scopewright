//! Cuts a picture out of a window's frame, packs it as PNG and tells what is on it. It runs off the window's thread.

use egui::{Color32, Rect};
use std::sync::Arc;
use sw_api::sw_api_types::{
    Blanked, BlankedWhy, PICTURE_BLANKS_MAX, PICTURE_KIND_MAX, PICTURE_WIDGETS_MAX, PictureAboutOwned, PictureRect, SessionId,
    WidgetSeenOwned, cut_list, cut_text,
};
use sw_api::sw_picture_api::{PICTURE_BYTES_MAX, PICTURE_PIXELS_MAX, PictureError, PictureOwned, PictureSize};
use sw_commands::{AreaPictures, CameraLeave, ForAgents, NoCameras, ReportPngs, TileSeen};
use sw_timeline_ui::Looked;
use ve_picture::{Blank, Holds, Outline, Part, Picture, Place, Shot, What, Why};

use super::cameras::Cameras;
use super::floats::Floats;
use crate::scene::{Shown, Tile};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Percent};

/// What to cut out of a frame.
#[derive(Clone)]
pub(crate) enum Cut {
    /// All of it.
    Window,
    /// A tile, or a lane of one.
    Place(Place),
    /// What a lasso goes around.
    Lasso(Outline),
}

impl Cut {
    pub(crate) fn what(&self) -> What<'_> {
        match self {
            Self::Window => What::Window,
            Self::Place(place) => What::Place(place),
            Self::Lasso(outline) => What::Outline(outline),
        }
    }
}

/// Why `ve_picture` took none, as the command says it.
pub(crate) fn why(error: ve_picture::PictureError) -> PictureError {
    match error {
        ve_picture::PictureError::Busy => PictureError::Busy,
        ve_picture::PictureError::Late => PictureError::Late,
        ve_picture::PictureError::Empty => PictureError::Hidden,
        ve_picture::PictureError::TooBig | ve_picture::PictureError::Encode => PictureError::TooBig,
    }
}

/// A tile that some agent does not see by itself.
struct ClosedTile {
    seen: TileSeen,
    place: Place,
}

/// Such tiles in the window of an area, with where they were: the terminals, each its own program's, and
/// what is of no project. The tiles of every open project are open to all.
#[derive(Default)]
pub(crate) struct Closed {
    tiles: Vec<ClosedTile>,
    floats: Floats,
    /// What the area is headed without them.
    title: String,
}

impl Closed {
    /// Those of the window `shown`, for what `outline` goes around.
    pub(crate) fn on(shown: &Shown, outline: &Outline) -> Self {
        let is_closed = |tile: &Tile| tile.seen.terminal.is_some() || tile.seen.project.is_none();
        let on = |tile: &Tile| Some(tile.place?.rect).filter(|rect| rect.intersects(outline.bounds()));
        let drawn = || shown.tiles.iter().chain(&shown.gone);
        let closed = drawn().filter(|tile| is_closed(tile));
        let open = shown.tiles.iter().find(|tile| !is_closed(tile) && on(tile).is_some());
        Self {
            tiles: closed.filter_map(|tile| Some(ClosedTile { seen: tile.seen.clone(), place: tile.place? })).collect(),
            floats: Floats::of(drawn(), |tile| !is_closed(tile)),
            title: open.map_or("Window", |tile| &tile.seen.title).to_owned(),
        }
    }

    /// These and the `later` ones.
    pub(crate) fn and(mut self, later: Self) -> Self {
        self.tiles.extend(later.tiles);
        self.floats.join(&later.floats);
        self
    }

    /// What of them is on the part of `shot` that `within` goes around: the rectangles, and whose they are.
    fn on_area(&self, shot: &Shot, within: Rect) -> (Vec<Rect>, Vec<TileSeen>) {
        let mut rects = Vec::new();
        let mut whose: Vec<TileSeen> = Vec::new();
        let mut add = |rect: Rect, is_its: &dyn Fn(&ClosedTile) -> bool| {
            if !rect.intersects(within) {
                return;
            }
            rects.push(rect);
            for tile in self.tiles.iter().filter(|tile| is_its(tile)) {
                if !whose.contains(&tile.seen) {
                    whose.push(tile.seen.clone());
                }
            }
        };
        for tile in &self.tiles {
            add(tile.place.rect, &|other| other.place.root == tile.place.root);
        }
        for (rect, owner) in self.floats.private(shot) {
            // what nobody owns may be of each of them
            add(rect, &|tile| owner.is_none_or(|owner| tile.place.root == owner));
        }
        (rects, whose)
    }
}

/// Blanks `rects` on `picture` for the reason `why`, with a pixel around, and leaves out the widgets there.
pub(super) fn blank(rects: &[Rect], why: Why, picture: &mut Picture) {
    let [width, height] = picture.size();
    let rects: Vec<Rect> = rects.iter().filter_map(|rect| picture.at(*rect)).collect();
    for rect in rects {
        let wide = rect.expand(1.0);
        let (from, to) = (wide.min.floor(), wide.max.ceil());
        let columns = (from.x.max(0.0) as usize)..(to.x.max(0.0) as usize).min(width);
        let rows = (from.y.max(0.0) as usize)..(to.y.max(0.0) as usize).min(height);
        for line in picture.image.pixels_mut().chunks_exact_mut(width.max(1)).skip(rows.start).take(rows.len()) {
            if let Some(pixels) = line.get_mut(columns.clone()) {
                pixels.fill(CLOSED);
            }
        }
        picture.parts.retain(|part| !part.rect.intersect(rect).is_positive());
        picture.blanked.push(ve_picture::Blanked { rect, why });
    }
}

/// Why the spot of a camera is blank. What a picture leaves out for a report goes into a file without words, so on a picture
/// told in words this stands for cameras alone.
pub(super) const CAMERA: Why = Why::Holds(Holds::Recorded);

/// What a closed tile is filled with: the grey of the other blanked spots.
// spirit-level: allow(ui-colour-literal) a blanked spot of a picture is the same grey in every theme, as in `ve_picture`
const CLOSED: Color32 = Color32::from_rgb(110, 110, 118);

/// The picture of `cut` in `shot` at `scale`, headed `title`, with what the timelines on it told in `looked`; the `cameras`
/// on it are blank.
pub(super) fn develop(
    shot: &Shot,
    cut: &Cut,
    looked: Vec<Looked>,
    (title, scale): (String, Percent<u8>),
    cameras: &[Rect],
) -> Result<PictureOwned, PictureError> {
    let picture = shot.picture(cut.what(), f32::from(scale.get()) / 100.0, PICTURE_PIXELS_MAX);
    let mut picture = picture.ok_or(PictureError::Hidden)?;
    blank(cameras, CAMERA, &mut picture);
    packed(picture, looked, &title)
}

/// `picture` as the commands answer it, headed `title`.
fn packed(picture: Picture, looked: Vec<Looked>, title: &str) -> Result<PictureOwned, PictureError> {
    let (picture, png) = picture.png(PICTURE_BYTES_MAX).map_err(why)?;
    let [width, height] = picture.size().map(|pixels| u32::try_from(pixels).unwrap_or(u32::MAX));
    Ok(PictureOwned {
        size: PictureSize {
            width,
            height,
            scale: Percent::new((picture.scale * 100.0).round().clamp(1.0, 100.0) as u8),
            length: Bytes::new(u32::try_from(png.len()).unwrap_or(u32::MAX)),
        },
        about: about(picture, looked, title),
        png: MaxLen::new(png).map_err(|_over| PictureError::TooBig)?,
    })
}

/// The pictures of the area `cut` in `shot`: as [develop] makes it, and those a bug report chooses from.
pub(super) fn develop_area(
    shot: &Shot,
    cut: &Cut,
    looked: Vec<Looked>,
    (title, scale): (String, Percent<u8>),
    (closed, cameras): (Closed, &Cameras),
) -> Result<AreaPictures, PictureError> {
    let of = cameras.projects(within(cut));
    let hidden = cameras.hidden_from(CameraLeave::None);
    let for_agents = picture_for_agents(shot, cut, &looked, closed, (&of, &hidden))?;
    let no_cameras = if of.is_empty() {
        None
    } else {
        let picture = develop(shot, cut, looked.clone(), (title.clone(), scale), &hidden)?;
        Some(NoCameras { of, picture: Arc::new(picture) })
    };
    let shown = develop(shot, cut, looked, (title, scale), &[])?;
    Ok(AreaPictures {
        for_agents,
        no_cameras,
        for_report: Some(Arc::new(pngs_for_report(shot, cut, cameras.previews())?)),
        shown: Arc::new(shown),
    })
}

/// The pictures of `cut` a bug report chooses from: with and without the terminals and what is recorded. The `previews` of
/// cameras are blank on each: they are not recorded, and an agent may have put the area in.
fn pngs_for_report(shot: &Shot, cut: &Cut, previews: &[Rect]) -> Result<ReportPngs, PictureError> {
    let without = |blank: Blank| {
        let picture = shot.picture_without(blank, cut.what(), 1.0, PICTURE_PIXELS_MAX);
        let mut picture = picture.ok_or(PictureError::Hidden)?;
        self::blank(previews, CAMERA, &mut picture);
        let (_, png) = picture.png(PICTURE_BYTES_MAX).map_err(why)?;
        Ok::<_, PictureError>(png)
    };
    let (no_terminals, no_recorded) = (Blank::NOTHING.with(Holds::Terminal), Blank::NOTHING.with(Holds::Recorded));
    Ok(ReportPngs {
        recorded: without(no_terminals)?,
        neither: without(no_terminals.with(Holds::Recorded))?,
        terminals: without(no_recorded)?,
        both: without(Blank::NOTHING)?,
    })
}

/// The rectangle around `cut`.
fn within(cut: &Cut) -> Rect {
    match cut {
        Cut::Window => Rect::EVERYTHING,
        Cut::Place(place) => place.rect,
        Cut::Lasso(outline) => outline.bounds(),
    }
}

/// The picture of the area `cut` for an agent that does not see every tile on it; `None` where nothing of the `closed` ones is on
/// it. `of` are the projects of the cameras on it, `cameras` their places.
fn picture_for_agents(
    shot: &Shot,
    cut: &Cut,
    looked: &[Looked],
    closed: Closed,
    (of, cameras): (&[Option<SessionId>], &[Rect]),
) -> Result<Option<ForAgents>, PictureError> {
    let (rects, whose) = closed.on_area(shot, within(cut));
    if whose.is_empty() {
        return Ok(None);
    }
    let taken = |cameras: &[Rect]| {
        let mut picture = shot.picture(cut.what(), 1.0, PICTURE_PIXELS_MAX).ok_or(PictureError::Hidden)?;
        blank(&rects, Why::Secret, &mut picture);
        blank(cameras, CAMERA, &mut picture);
        packed(picture, looked.to_vec(), &closed.title).map(Arc::new)
    };
    let no_cameras = if of.is_empty() {
        None
    } else {
        Some(NoCameras { of: of.to_vec(), picture: taken(cameras)? })
    };
    Ok(Some(ForAgents { closed: whose, picture: taken(&[])?, no_cameras }))
}

/// What is on `picture`, its image left aside.
pub(super) fn about(picture: Picture, looked: Vec<Looked>, title: &str) -> PictureAboutOwned {
    let at = |rect| picture.at(rect).map(on_picture);
    let timelines = cut_list(looked.into_iter().filter_map(|looked| looked.told(at)));
    let blanked = picture.blanked.iter().map(|blanked| Blanked {
        rect: on_picture(blanked.rect),
        why: match blanked.why {
            CAMERA => BlankedWhy::Camera,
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
