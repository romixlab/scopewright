//! An app that shows tiles without a window: it answers each picture with the one it was given, under the rules of the
//! real one.

use std::sync::{Arc, Mutex};
use sw_api_types::TileNumber;
use sw_picture_api::{PictureError, PictureOwned};
use sw_pictures::Develop;
use sw_pictures::DevelopSvg;
use sw_pictures::Framed;
use sw_pictures::Photographer;
use sw_pictures::Svg;
use sw_pictures::Wanted;
use sw_session_host::lock::locked;
use sw_tiling::TileSeen;
use sw_tiling::Viewer;
use wire_weaver::call::BoxFuture;

/// The fake app.
pub struct FakePhotographer {
    tiles: Vec<TileSeen>,
    picture: PictureOwned,
    wanted: Mutex<Vec<Wanted>>,
}

impl FakePhotographer {
    /// An app that shows `tiles`; every picture of it is `picture`.
    pub fn new(tiles: Vec<TileSeen>, picture: PictureOwned) -> Arc<Self> {
        Arc::new(Self { tiles, picture, wanted: Mutex::default() })
    }

    /// The pictures asked of it so far, those it refused too.
    pub fn wanted(&self) -> Vec<Wanted> {
        locked(&self.wanted).clone()
    }

    fn refusal(&self, wanted: &Wanted) -> Option<PictureError> {
        let Framed::Tile { tile, title } = &wanted.view else { return None };
        self.tile_refusal(*tile, title.as_deref(), &wanted.viewer)
    }

    /// Why `viewer` gets no picture and no film of `tile`, headed `title` where one is named.
    pub(crate) fn tile_refusal(&self, tile: TileNumber, title: Option<&str>, viewer: &Viewer) -> Option<PictureError> {
        let Some(seen) = self.tiles.iter().find(|seen| seen.tile == tile) else {
            return Some(PictureError::UnknownTile);
        };
        if title.is_some_and(|title| title != seen.short_title()) {
            return Some(PictureError::WrongTitle);
        }
        if !viewer.sees(seen) {
            return Some(PictureError::Private);
        }
        (!seen.is_shown).then_some(PictureError::Hidden)
    }
}

impl Photographer for FakePhotographer {
    fn tiles(&self) -> BoxFuture<'static, Option<Vec<TileSeen>>> {
        let tiles = self.tiles.clone();
        Box::pin(async move { Some(tiles) })
    }

    fn photograph(&self, wanted: Wanted) -> BoxFuture<'static, Result<Develop, PictureError>> {
        let refusal = self.refusal(&wanted);
        locked(&self.wanted).push(wanted);
        let picture = self.picture.clone();
        Box::pin(async move {
            match refusal {
                Some(why) => Err(why),
                None => Ok(Box::new(move || Ok(picture)) as Develop),
            }
        })
    }

    fn draw(&self, wanted: Wanted) -> BoxFuture<'static, Result<DevelopSvg, PictureError>> {
        let refusal = self.refusal(&wanted);
        locked(&self.wanted).push(wanted);
        let svg = Svg { size: self.picture.size, text: b"<svg/>".to_vec() };
        Box::pin(async move {
            match refusal {
                Some(why) => Err(why),
                None => Ok(Box::new(move || Ok(svg)) as DevelopSvg),
            }
        })
    }
}
