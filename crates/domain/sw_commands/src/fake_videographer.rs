//! An app that films without a window: each film begins at once under the rules of the real one and has a known length.

use crate::{FakePhotographer, FilmOf, FilmWanted, RenderWanted, Videographer};
use std::sync::{Arc, Mutex};
use sw_picture_api::PictureError;
use sw_picture_api::video::{ClipEnd, ClipId, ClipSpan, ShownStretch, Speed};
use sw_session_host::lock::locked;
use sw_video::{Began, ClipTeller, Progress};
use wire_weaver::call::BoxFuture;
use ww_si::{Bytes, Count};

/// The length of each of its films.
const LENGTH: ClipSpan = ClipSpan::new(4_000_000_000);

/// What is known of each of its films.
fn began(folder: &std::path::Path, clip: ClipId, title: &str) -> Began {
    Began {
        title: title.to_owned(),
        file: folder.join(format!("{title} {}.mp4", clip.0)),
        size: [64, 32],
        sounds: Vec::new(),
    }
}

/// The fake app.
pub struct FakeVideographer {
    /// The app whose tiles it films.
    app: Arc<FakePhotographer>,
    filming: Mutex<Vec<ClipTeller>>,
    films: Mutex<Vec<FilmWanted>>,
}

impl FakeVideographer {
    /// Films the tiles of `app`.
    pub fn new(app: Arc<FakePhotographer>) -> Arc<Self> {
        Arc::new(Self { app, filming: Mutex::default(), films: Mutex::default() })
    }

    /// The films asked of it so far, those it refused too.
    pub fn films(&self) -> Vec<FilmWanted> {
        locked(&self.films).clone()
    }

    fn end(teller: ClipTeller, end: ClipEnd) {
        teller.grew(Progress {
            length: LENGTH,
            bytes: Bytes::new(1_000),
            frames: Count::new(40),
            missed: Count::new(0),
        });
        teller.ready(end);
    }
}

impl Videographer for FakeVideographer {
    fn film(&self, wanted: FilmWanted, teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>> {
        let refusal = match &wanted.of {
            FilmOf::Tile { tile, title } => self.app.tile_refusal(*tile, title.as_deref(), &wanted.viewer),
            _ => None,
        };
        let begun = match refusal {
            Some(why) => Err(why),
            None => {
                teller.began(began(&wanted.folder, teller.clip(), "Timeline"));
                teller.shows(ShownStretch { from: ClipSpan::new(0), playhead: None, speed: Speed::RECORDED });
                locked(&self.filming).push(teller);
                Ok(())
            }
        };
        locked(&self.films).push(wanted);
        Box::pin(async move { begun })
    }

    fn stop(&self, clip: ClipId, end: ClipEnd) {
        let stopped: Vec<_> = locked(&self.filming).extract_if(.., |teller| teller.clip() == clip).collect();
        for teller in stopped {
            Self::end(teller, end);
        }
    }

    fn render(&self, wanted: RenderWanted, teller: ClipTeller) {
        if wanted.stop.asked() {
            return teller.failed("cancelled");
        }
        teller.began(began(&wanted.folder, teller.clip(), "Lane"));
        Self::end(teller, ClipEnd::Done);
    }
}
