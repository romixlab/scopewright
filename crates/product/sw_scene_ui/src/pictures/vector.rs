//! A picture of what is on screen as an SVG (FILE-41): the shapes of the pass whose widgets the picture tells, without what the
//! PNG of it hides. What has no shape the window draws once more beside its frame, and reads it back over the next ones.

use super::alone::not_drawn;
use super::develop::{self, CAMERA, Cut};
use super::named::named;
use super::{Exposed, SvgTaken, shapes};
use egui::emath::TSTransform;
use egui::epaint::ClippedShape;
use egui::{Context, Id, Rect, vec2};
use egui_wgpu::RenderState;
use futures_channel::oneshot;
use std::sync::{Arc, Mutex};
use sw_api::sw_picture_api::{PictureError, PictureSize, SVG_BYTES_MAX};
use sw_commands::{DevelopSvg, Framed, Svg};
use sw_export_ui::{Drawing, Named, NamedKind, OverSvg, Pixels, Raster, SvgError, cut, svg_text};
use ve_picture::Picture;
use ww_si::{Bytes, Percent};

/// What a side in points loses where rounding would make it a pixel longer.
const HAIR: f32 = 0.01;

/// What an SVG is made of.
pub(super) struct Sheet {
    pub(super) drawing: Box<Drawing>,
    /// Its size in points.
    pub(super) size: egui::Vec2,
    pub(super) title: String,
    pub(super) over: OverSvg,
}

impl Sheet {
    /// The work that writes it with `pixels`, those of what has no shape.
    pub(super) fn develop(self, pixels: Option<Pixels>) -> DevelopSvg {
        Box::new(move || {
            let text = svg_text(&self.drawing, pixels.as_ref(), (&self.title, &self.over), SVG_BYTES_MAX).map_err(|why| refused(&why))?;
            Ok(Svg {
                size: PictureSize {
                    width: self.size.x.round() as u32,
                    height: self.size.y.round() as u32,
                    scale: Percent::new(100),
                    length: Bytes::new(u32::try_from(text.len()).unwrap_or(u32::MAX)),
                },
                text,
            })
        })
    }
}

/// Why there is no SVG, as the commands say it.
pub(super) fn refused(error: &SvgError) -> PictureError {
    match error {
        SvgError::TooBig => PictureError::TooBig,
        other => not_drawn(&other.to_string()),
    }
}

/// An SVG whose pixels are on their way.
struct Tracing {
    sheet: Sheet,
    raster: Raster,
    /// The blank places, in pixels of the picture.
    blank: Vec<Rect>,
    answer: oneshot::Sender<SvgTaken>,
}

/// Those of a window.
#[derive(Clone, Default)]
struct Tracings(Arc<Mutex<Vec<Tracing>>>);

fn tracings(ctx: &Context) -> Tracings {
    let key = Id::unique(("sw.pictures.tracing", ctx.viewport_id()));
    ctx.data_mut(|data| data.get_temp_mut_or_default::<Tracings>(key).clone())
}

/// The GPU of the main window, which has no plugin that tells it.
#[derive(Clone)]
struct MainState(RenderState);

/// Notes the GPU `state` of the main window, whose context `ctx` is.
pub(super) fn note(ctx: &Context, state: &RenderState) {
    ctx.data_mut(|data| data.insert_temp(Id::NULL, MainState(state.clone())));
}

fn state_of(ctx: &Context) -> Option<RenderState> {
    let main = || ctx.data(|data| data.get_temp::<MainState>(Id::NULL)).map(|MainState(state)| state);
    sw_panels::render_state(ctx).or_else(main)
}

/// Answers with the SVG of `exposed`, whose shapes were kept for `look`, once its pixels are there. `view` says what it is of;
/// `tiles` are those of its window with their titles, in points of it.
pub(super) fn begin(
    ctx: &Context,
    (exposed, look): (Exposed, Id),
    (view, tiles): (Option<&Framed>, Vec<Named>),
    answer: oneshot::Sender<SvgTaken>,
) {
    let made = page_of(&exposed).and_then(|page| {
        let shapes = shapes::taken(ctx, look).ok_or(PictureError::NotDrawn)?;
        let tiles = match view {
            Some(Framed::Window) => tiles.into_iter().filter_map(|tile| page.place(tile)).collect(),
            Some(Framed::Tile { .. }) => vec![Named::new(NamedKind::Tile, exposed.title.as_str(), page.whole())],
            _ => Vec::new(),
        };
        traced(ctx, (exposed, shapes), page, tiles)
    });
    match made {
        Ok((sheet, None)) => {
            let _unheard = answer.send(Ok(sheet.develop(None)));
        }
        Ok((sheet, Some((raster, blank)))) => {
            if let Ok(mut all) = tracings(ctx).0.lock() {
                all.push(Tracing { sheet, raster, blank, answer });
            }
            ctx.request_repaint();
        }
        Err(why) => {
            let _unheard = answer.send(Err(why));
        }
    }
}

/// Goes on with those of the window `ctx`, and answers those whose pixels came. Called once a frame.
pub(super) fn go_on(ctx: &Context) {
    let all = tracings(ctx);
    let Ok(mut all) = all.0.lock() else { return };
    let waiting = std::mem::take(&mut *all);
    for mut tracing in waiting.into_iter().filter(|tracing| !tracing.answer.is_canceled()) {
        match tracing.raster.poll(&tracing.blank) {
            Ok(None) => all.push(tracing),
            Ok(Some(pixels)) => {
                let _unheard = tracing.answer.send(Ok(tracing.sheet.develop(Some(pixels))));
            }
            Err(why) => {
                let _unheard = tracing.answer.send(Err(refused(&why.into())));
            }
        }
    }
    if !all.is_empty() {
        ctx.request_repaint();
    }
}

/// The part of a window that a picture shows.
struct Page {
    picture: Picture,
    /// In points of the window.
    rect: Rect,
    /// Its first pixel in the window.
    min: [u32; 2],
    pixels_per_point: f32,
}

impl Page {
    fn size(&self) -> [f32; 2] {
        self.picture.size().map(|pixels| side_of(pixels as f32, self.pixels_per_point))
    }

    /// All of it, in its own points.
    fn whole(&self) -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, self.size().into())
    }

    /// `tile`, in points of the window, in those of the page; `None` where it is not on it.
    fn place(&self, mut tile: Named) -> Option<Named> {
        tile.rect = tile.rect.intersect(self.rect).translate(-self.rect.min.to_vec2());
        tile.rect.is_positive().then_some(tile)
    }
}

/// The points of a side of `pixels`, as many as make no pixel more when rounded up.
fn side_of(pixels: f32, pixels_per_point: f32) -> f32 {
    let exact = pixels / pixels_per_point;
    if (exact * pixels_per_point).ceil() > pixels {
        (pixels - HAIR) / pixels_per_point
    } else {
        exact
    }
}

/// The part of the window that `exposed` shows, what an agent may not see blank on it as on the PNG.
fn page_of(exposed: &Exposed) -> Result<Page, PictureError> {
    let Exposed { shot, cut, cameras, leave, .. } = exposed;
    let mut picture = shot.picture(cut.what(), 1.0, usize::MAX).ok_or(PictureError::Hidden)?;
    develop::blank(&cameras.hidden_from(*leave), CAMERA, &mut picture);
    let wanted = match cut {
        Cut::Place(place) => place.rect,
        Cut::Window => Rect::EVERYTHING,
        // what a lasso goes around is no rectangle
        Cut::Lasso(_) => return Err(PictureError::NotDrawn),
    };
    let pixels_per_point = shot.pixels_per_point();
    let seen = wanted.intersect(shot.rect());
    let from = picture.at(seen).ok_or(PictureError::Hidden)?.min.to_vec2();
    let min = (seen.min * pixels_per_point - from).round();
    let [width, height] = picture.size();
    Ok(Page {
        rect: Rect::from_min_size(min / pixels_per_point, vec2(width as f32, height as f32) / pixels_per_point),
        min: [min.x, min.y].map(|at| at.max(0.0) as u32),
        picture,
        pixels_per_point,
    })
}

/// What the GPU still draws, and the places of it that are blank.
type Rest = (Raster, Vec<Rect>);

/// The SVG of `page`, and its pixels where some of `shapes`, those of the window, have no shape.
fn traced(
    ctx: &Context,
    (exposed, shapes): (Exposed, Vec<ClippedShape>),
    page: Page,
    tiles: Vec<Named>,
) -> Result<(Sheet, Option<Rest>), PictureError> {
    let size = eventfull_export_picture::PictureSize::new(page.size().into(), page.pixels_per_point).map_err(|why| refused(&why.into()))?;
    let Page { picture, rect, min, pixels_per_point } = page;
    let to_page = TSTransform::from_translation(-rect.min.to_vec2());
    // a pixel around, as a place may end within one
    let blank: Vec<Rect> = picture.blanked.iter().map(|blanked| blanked.rect.expand(1.0)).collect();
    let on_page: Vec<Rect> = blank.iter().map(|blank| *blank / pixels_per_point).collect();
    let in_window: Vec<Rect> = on_page.iter().map(|blank| to_page.inverse() * *blank).collect();
    let shapes = cut(shapes, rect, &in_window).map_err(|why| refused(&why.into()))?;
    let ground = ctx.style_of(ctx.theme()).visuals.panel_fill;
    let fonts = ctx.fonts(|fonts| fonts.definitions().clone());
    let mut drawing = Box::new(Drawing::new(shapes, size, ground, &fonts).map_err(|why| refused(&why.into()))?);
    let about = develop::about(picture, exposed.looked, &exposed.title);
    let named = named(&about, 1.0 / pixels_per_point, tiles);
    let rest = if drawing.needs_pixels() {
        let state = state_of(ctx).ok_or(PictureError::NotDrawn)?;
        let mut shapes = drawing.take_raster();
        shapes.iter_mut().for_each(|shape| shape.transform(to_page.inverse()));
        let raster = Raster::of((ctx, &state), shapes, (min, size)).map_err(|why| refused(&why.into()))?;
        Some((raster, blank))
    } else {
        None
    };
    let over = OverSvg { named, blank: on_page };
    Ok((
        Sheet {
            drawing,
            size: size.points(),
            title: about.title.to_string(),
            over,
        },
        rest,
    ))
}

#[cfg(test)]
mod tests {
    use super::side_of;

    #[test]
    fn a_side_in_points_makes_as_many_pixels_as_it_was_made_of() {
        for pixels in 1..4_000_u16 {
            for pixels_per_point in [1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.6] {
                let side = side_of(f32::from(pixels), pixels_per_point);
                let back = (side * pixels_per_point).ceil();
                assert!((back - f32::from(pixels)).abs() < 0.5, "{pixels} pixels at {pixels_per_point}: {back}");
            }
        }
    }
}
