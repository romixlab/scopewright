//! What a film shows, looked for again in every frame: where it is, whether the viewer still sees it, and what lies on it
//! that the viewer does not see.

use egui::{Id, LayerId, Pos2, Rect, Vec2, ViewportId, pos2};
use std::sync::OnceLock;
use sw_across::WindowId;
use sw_api::sw_api_types::{AreaOwned, AreaTool, SessionId, TileNumber, TrackId};
use sw_api::sw_picture_api::PictureError;
use sw_commands::{CameraLeave, FilmOf, FilmWanted, Framed, Viewer, Wanted};
use sw_timeline_ui::{Look, Looked};
use ve_picture::{Outline, Place, Tool};

use crate::pictures::cameras::Cameras;
use crate::pictures::develop::Cut;
use crate::pictures::floats::Floats;
use crate::pictures::{Order, Scene};
use crate::scene::{Shown, Tile};

/// How far outside its tile an area may be drawn and still go with it, in points: a hand is not exact.
const BESIDE_MAX: f32 = 2.0;

/// What a film is of.
pub(super) struct Subject {
    session: SessionId,
    viewer: Viewer,
    leave: CameraLeave,
    of: Of,
}

enum Of {
    /// A tile or a lane, found as for a picture.
    Order {
        order: Order,
        lane: Option<TrackId>,
        tile: Option<TileNumber>,
    },
    /// The window, the one it was found in first.
    Window {
        order: Order,
        window: OnceLock<WindowId>,
    },
    Area(AreaAt),
}

/// The place an area was drawn at.
struct AreaAt {
    tool: Tool,
    points: Vec<Pos2>,
    /// The one tile whose widgets lie under it.
    tile: Option<TileNumber>,
    goes_with: OnceLock<GoesWith>,
}

/// What an area moves with.
#[derive(Clone, Copy)]
enum GoesWith {
    /// The tile, whose corner was at `corner` as the film was asked for.
    Tile {
        tile: TileNumber,
        corner: Pos2,
    },
    Window(WindowId),
}

/// Where the subject is in a frame.
#[derive(Clone)]
pub(super) struct Spot {
    pub(super) window: WindowId,
    pub(super) cut: Cut,
    /// What the viewer does not see there, in the window's points.
    pub(super) grey: Vec<Rect>,
    /// Where cameras are whose frames the viewer does not see (CAM-3).
    pub(super) cameras: Vec<Rect>,
    /// The tiles of the window, for what floats over it.
    pub(super) floats: Floats,
    pub(super) title: String,
}

impl Spot {
    /// The rectangle around it; `None` for the whole window.
    pub(super) fn rect(&self) -> Option<Rect> {
        match &self.cut {
            Cut::Window => None,
            Cut::Place(place) => Some(place.rect),
            Cut::Lasso(outline) => Some(outline.bounds()),
        }
    }

    /// Whether `other` cuts the same out of the same window.
    pub(super) fn stayed(&self, other: &Self) -> bool {
        self.window == other.window
            && match (&self.cut, &other.cut) {
                (Cut::Window, Cut::Window) => true,
                (Cut::Place(was), Cut::Place(is)) => was.stayed(is),
                (Cut::Lasso(was), Cut::Lasso(is)) => was == is,
                _ => false,
            }
    }
}

impl Subject {
    /// What `wanted` is of.
    pub(super) fn of(wanted: &FilmWanted) -> Self {
        let order = |view| {
            Order::Of(Wanted {
                session: wanted.session,
                connection: wanted.connection,
                project: wanted.project,
                view,
                viewer: wanted.viewer.clone(),
                cameras: wanted.cameras,
                scale: wanted.how.scale,
            })
        };
        let of = match &wanted.of {
            FilmOf::Track(track) => Of::Order {
                order: order(Framed::Track(*track)),
                lane: Some(*track),
                tile: None,
            },
            FilmOf::Tile { tile, title } => Of::Order {
                order: order(Framed::Tile { tile: *tile, title: title.clone() }),
                lane: None,
                tile: Some(*tile),
            },
            FilmOf::Window => Of::Window { order: order(Framed::Window), window: OnceLock::new() },
            FilmOf::Area(area) => Of::Area(AreaAt::of(area)),
        };
        Self {
            session: wanted.session,
            viewer: wanted.viewer.clone(),
            leave: wanted.cameras,
            of,
        }
    }

    /// Whether all of the window is filmed.
    pub(super) fn is_window(&self) -> bool {
        matches!(self.of, Of::Window { .. })
    }

    /// Finds it in all `windows` of the app the first time: what it moves with is settled there. The window it is in.
    pub(super) fn find(&self, windows: &[Shown]) -> Result<WindowId, PictureError> {
        match &self.of {
            Of::Order { order, .. } => Ok(Scene { windows }.aim(order)?.window),
            Of::Window { order, window } => {
                if window.get().is_none() {
                    let found = Scene { windows }.aim(order)?.window;
                    window.get_or_init(|| found);
                }
                self.aim(windows, |_| Vec::new()).map(|spot| spot.window)
            }
            Of::Area(area) => {
                if area.goes_with.get().is_none() {
                    let found = area.settle(windows, self.session)?;
                    area.goes_with.get_or_init(|| found);
                }
                self.aim(windows, |_| Vec::new()).map(|spot| spot.window)
            }
        }
    }

    /// Where it is in `windows` as they were drawn last, while the viewer sees it. `lanes` gives what the timelines on a
    /// layer told in that frame, on every layer for `None`.
    pub(super) fn aim(&self, windows: &[Shown], lanes: impl FnOnce(Option<LayerId>) -> Vec<Looked>) -> Result<Spot, PictureError> {
        match &self.of {
            Of::Order { order, lane, .. } => self.ordered((order, *lane), windows, lanes),
            Of::Window { order, window } => self.window((order, window), windows, lanes),
            Of::Area(area) => self.area(area, windows, lanes),
        }
    }

    /// The spot of the tile of `order`, or of the `lane` in it, as [Self::aim] finds it.
    fn ordered(
        &self,
        (order, lane): (&Order, Option<TrackId>),
        windows: &[Shown],
        lanes: impl FnOnce(Option<LayerId>) -> Vec<Looked>,
    ) -> Result<Spot, PictureError> {
        let aim = Scene { windows }.aim(order)?;
        let layer = if let Cut::Place(place) = &aim.cut {
            Some(place.layer)
        } else {
            None
        };
        let seen = if lane.is_some() || self.leave != CameraLeave::All {
            lanes(layer)
        } else {
            Vec::new()
        };
        let cameras = aim.cameras.told(&seen).hidden_from(self.leave);
        let (cut, title) = match (lane, aim.cut) {
            (Some(track), Cut::Place(place)) => self.lane(track, place, &seen)?,
            (_, cut) => (cut, aim.title),
        };
        // what floats over the tile is on no picture of it, whosever it is
        let spot = Spot {
            window: aim.window,
            cut,
            grey: Vec::new(),
            cameras,
            floats: Floats::default(),
            title,
        };
        self.is_alone(&spot, windows).then_some(spot).ok_or(PictureError::Hidden)
    }

    /// The spot of all of the window of `order`, while that is the `window` it was found in first.
    fn window(
        &self,
        (order, window): (&Order, &OnceLock<WindowId>),
        windows: &[Shown],
        lanes: impl FnOnce(Option<LayerId>) -> Vec<Looked>,
    ) -> Result<Spot, PictureError> {
        let aim = Scene { windows }.aim(order)?;
        let shown = windows.iter().find(|shown| shown.id == aim.window && window.get() == Some(&shown.id));
        let shown = shown.ok_or(PictureError::Hidden)?;
        Ok(Spot {
            window: aim.window,
            cut: aim.cut,
            grey: self.closed(shown, Rect::EVERYTHING),
            cameras: self.cameras(shown, lanes),
            floats: self.floats(shown),
            title: aim.title,
        })
    }

    /// Whether no tile that the viewer does not see is at `spot`. A tile counts as shown for a pass after it was drawn last, so
    /// in the pass that brought another one to its place both are there.
    fn is_alone(&self, spot: &Spot, windows: &[Shown]) -> bool {
        let shown = windows.iter().find(|shown| shown.id == spot.window);
        let rect = spot.rect().unwrap_or(Rect::EVERYTHING);
        // tiles beside each other share an edge
        let covers = |closed: &Rect| closed.intersect(rect).is_positive();
        shown.is_some_and(|shown| !self.closed(shown, rect).iter().any(covers))
    }

    /// The lane `track` alone, in the timeline at `place`, and its name.
    fn lane(&self, track: TrackId, place: Place, seen: &[Looked]) -> Result<(Cut, String), PictureError> {
        let of = seen.iter().filter(|looked| looked.project == self.session);
        let lanes = of.filter_map(|looked| looked.lane(track));
        let here = lanes.map(|(rect, name)| (place.part(rect), name));
        // the last one: a frame drawn in two passes shows the second
        let (lane, name) = here.filter(|(lane, _)| lane.rect.is_positive()).last().ok_or(PictureError::LaneNotShown)?;
        Ok((Cut::Place(lane), name.to_owned()))
    }

    /// Where cameras are on the window `shown` whose frames the viewer does not see, when its timelines told `lanes`.
    fn cameras(&self, shown: &Shown, lanes: impl FnOnce(Option<LayerId>) -> Vec<Looked>) -> Vec<Rect> {
        if self.leave == CameraLeave::All {
            return Vec::new();
        }
        Cameras::on(shown, None).told(&lanes(None)).hidden_from(self.leave)
    }

    fn area(&self, area: &AreaAt, windows: &[Shown], lanes: impl FnOnce(Option<LayerId>) -> Vec<Looked>) -> Result<Spot, PictureError> {
        let goes_with = *area.goes_with.get().ok_or(PictureError::Hidden)?;
        match goes_with {
            GoesWith::Window(window) => {
                let shown = windows.iter().find(|shown| shown.id == window).ok_or(PictureError::Hidden)?;
                let outline = area.moved(shown.viewport, Vec2::ZERO)?;
                let cameras = self.cameras(shown, lanes);
                Ok(self.spot_of(shown, outline, (None, "Window"), cameras))
            }
            GoesWith::Tile { tile, corner } => {
                let (shown, tile) = with_tile(windows, tile).ok_or(PictureError::UnknownTile)?;
                if !self.viewer.sees(&tile.seen) {
                    return Err(PictureError::Private);
                }
                let place = tile.place.ok_or(PictureError::Hidden)?;
                let outline = area.moved(place.window, place.rect.min - corner)?;
                let cameras = self.cameras(shown, lanes);
                Ok(self.spot_of(shown, outline, (Some(place.rect), &tile.seen.title), cameras))
            }
        }
    }

    /// What `outline` goes around in the window `shown`; of what is outside `tile` nothing is seen, nor of the `cameras`.
    fn spot_of(&self, shown: &Shown, outline: Outline, (tile, title): (Option<Rect>, &str), cameras: Vec<Rect>) -> Spot {
        let mut grey = self.closed(shown, outline.bounds());
        grey.extend(tile.into_iter().flat_map(|tile| beside(outline.bounds(), tile)));
        Spot {
            window: shown.id,
            cut: Cut::Lasso(outline),
            grey,
            cameras,
            floats: self.floats(shown),
            title: title.to_owned(),
        }
    }

    /// The tiles in `within` of the window `shown` that the viewer does not see.
    fn closed(&self, shown: &Shown, within: Rect) -> Vec<Rect> {
        let closed = shown.tiles.iter().chain(&shown.gone).filter(|tile| !self.viewer.sees(&tile.seen));
        closed.filter_map(|tile| Some(tile.place?.rect)).filter(|rect| rect.intersects(within)).collect()
    }

    /// The tiles of the window `shown` as the viewer sees them, for what floats over it.
    fn floats(&self, shown: &Shown) -> Floats {
        Floats::of(shown.tiles.iter().chain(&shown.gone), |tile| self.viewer.sees(&tile.seen))
    }

    /// Whether it can come back in none of `windows`: its tile closed, or its window did.
    pub(super) fn is_gone(&self, windows: &[Shown]) -> bool {
        let has_window = |window: &WindowId| windows.iter().any(|shown| shown.id == *window);
        match &self.of {
            Of::Order { tile: Some(tile), .. } => with_tile(windows, *tile).is_none(),
            Of::Order { tile: None, .. } => {
                let mut tiles = windows.iter().flat_map(|shown| &shown.tiles);
                !tiles.any(|tile| tile.is_timeline && tile.seen.project == Some(self.session))
            }
            Of::Window { window, .. } => window.get().is_some_and(|window| !has_window(window)),
            Of::Area(area) => match area.goes_with.get() {
                Some(GoesWith::Tile { tile, .. }) => with_tile(windows, *tile).is_none(),
                Some(GoesWith::Window(window)) => !has_window(window),
                None => false,
            },
        }
    }
}

impl AreaAt {
    fn of(area: &AreaOwned) -> Self {
        let mut tiles = area.widgets.iter().map(|widget| widget.tile);
        let first = tiles.next().flatten();
        Self {
            tool: match area.tool {
                AreaTool::Rectangle => Tool::Rectangle,
                // one this version does not know has an outline too
                AreaTool::Lasso | AreaTool::Unknown(_) => Tool::Lasso,
                AreaTool::Stroke => Tool::Stroke,
            },
            points: area.outline.iter().map(|point| pos2(point.x, point.y)).collect(),
            tile: first.filter(|_| tiles.all(|tile| tile == first)),
            goes_with: OnceLock::new(),
        }
    }

    /// What it moves with from now on: its tile where it lies on that alone, else the window that shows the project `session`.
    fn settle(&self, windows: &[Shown], session: SessionId) -> Result<GoesWith, PictureError> {
        if let Some((shown, tile)) = self.tile.and_then(|tile| with_tile(windows, tile)) {
            let place = tile.place.ok_or(PictureError::Hidden)?;
            let bounds = self.moved(place.window, Vec2::ZERO)?.bounds();
            return Ok(if place.rect.expand(BESIDE_MAX).contains_rect(bounds) {
                GoesWith::Tile { tile: tile.seen.tile, corner: place.rect.min }
            } else {
                GoesWith::Window(shown.id)
            });
        }
        let own = windows.iter().find(|shown| !shown.is_main && shown.session == Some(session));
        let shown = own.or_else(|| windows.iter().find(|shown| shown.is_main));
        shown.map(|shown| GoesWith::Window(shown.id)).ok_or(PictureError::Hidden)
    }

    /// Its outline in `window`, moved `by`.
    fn moved(&self, window: ViewportId, by: Vec2) -> Result<Outline, PictureError> {
        let points: Vec<Pos2> = self.points.iter().map(|point| *point + by).collect();
        Outline::new(window, self.tool, &points).ok_or(PictureError::Hidden)
    }
}

/// The tile `number` and its window.
fn with_tile(windows: &[Shown], number: TileNumber) -> Option<(&Shown, &Tile)> {
    let mut tiles = windows.iter().flat_map(|shown| shown.tiles.iter().map(move |tile| (shown, tile)));
    tiles.find(|(_, tile)| tile.seen.tile == number)
}

/// What of `all` is not in `tile`.
fn beside(all: Rect, tile: Rect) -> impl Iterator<Item = Rect> {
    let strips = [
        Rect::from_min_max(all.min, pos2(all.max.x, tile.min.y)),
        Rect::from_min_max(pos2(all.min.x, tile.max.y), all.max),
        Rect::from_min_max(all.min, pos2(tile.min.x, all.max.y)),
        Rect::from_min_max(pos2(tile.max.x, all.min.y), all.max),
    ];
    strips.into_iter().map(move |strip| strip.intersect(all)).filter(Rect::is_positive)
}

/// What the timelines of `window` are asked: all on `layer`, as the timeline may move until the next frame.
pub(super) fn look(window: WindowId, layer: Option<LayerId>) -> Look {
    Look::new(window, Rect::EVERYTHING).on_layer(layer)
}

/// The name of the look of the film `clip`.
pub(super) fn look_id(clip: sw_api::sw_picture_api::video::ClipId) -> Id {
    Id::unique(("sw.videos.look", clip.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
    }

    #[test]
    fn what_is_outside_the_tile_is_covered_and_nothing_inside() {
        let tile = rect(10.0, 10.0, 50.0, 50.0);
        assert_eq!(beside(rect(20.0, 20.0, 30.0, 30.0), tile).count(), 0);
        let strips: Vec<Rect> = beside(rect(0.0, 20.0, 60.0, 60.0), tile).collect();
        let covered = |at: Pos2| strips.iter().any(|strip| strip.contains(at));
        for outside in [pos2(5.0, 30.0), pos2(55.0, 30.0), pos2(30.0, 55.0), pos2(5.0, 55.0)] {
            assert!(covered(outside), "{outside}: {strips:?}");
        }
        assert!(!covered(pos2(30.0, 30.0)), "{strips:?}");
    }
}
