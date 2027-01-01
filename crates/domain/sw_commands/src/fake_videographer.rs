//! An app that films without a window: each film begins at once under the rules of the real one and has a known length. Its
//! files are films without a picture. A film of recorded time waits until the test has it drawn.

use crate::commands::Commands;
use crate::fake_photographer::FakePhotographer;
use eventfull_export_video::{Encoder, FilmSettings, Sound, Sounds};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_jobs::Ended;
use sw_picture_api::PictureError;
use sw_picture_api::video::{ClipEnd, ClipId, ClipSound, ClipSpan, SceneSound, ShownStretch, Speed};
use sw_pictures::FilmOf;
use sw_pictures::FilmWanted;
use sw_pictures::RenderWanted;
use sw_pictures::Videographer;
use sw_session_host::lock::locked;
use sw_video::{Began, ClipTeller, Progress};
use wire_weaver::call::BoxFuture;
use ww_si::{Bytes, Count, Permille};

/// The length of each of its films.
const LENGTH: ClipSpan = ClipSpan::new(4_000_000_000);

/// The width and the height of each of its films, in pixels.
const SIZE: [u16; 2] = [64, 32];

/// What a film whose job was cancelled says.
const CANCELLED: &str = "cancelled";

/// A film that began.
struct Filming {
    teller: ClipTeller,
    file: PathBuf,
    sounds: Sounds,
}

impl Filming {
    /// Begins the film of `teller`, headed `title`, with its file in `folder`.
    fn begin(teller: ClipTeller, (folder, title): (&Path, &str), sounds: Sounds) -> Self {
        let file = folder.join(format!("{title} {}.mp4", teller.clip().0));
        teller.began(Began {
            title: title.to_owned(),
            file: file.clone(),
            size: SIZE,
            sounds: match sounds {
                Sounds::None => Vec::new(),
                Sounds::One(Sound::Data) => vec![ClipSound::Data],
                Sounds::One(Sound::Voice) => vec![ClipSound::Voice],
                Sounds::Both => vec![ClipSound::Mix, ClipSound::Data, ClipSound::Voice],
            },
        });
        teller.shows(ShownStretch { from: ClipSpan::new(0), playhead: None, speed: Speed::RECORDED });
        Self { teller, file, sounds }
    }

    /// Writes its file and ends it for `end`.
    fn end(self, end: ClipEnd) {
        let bytes = self.write();
        self.teller.grew(Progress {
            length: LENGTH,
            bytes,
            frames: Count::new(40),
            missed: Count::new(0),
        });
        self.teller.ready(end);
    }

    /// Writes a black and silent film.
    fn write(&self) -> Bytes<u64> {
        std::fs::create_dir_all(self.file.parent().expect("it lies in a folder")).expect("the folder of a test");
        let file = std::fs::File::create(&self.file).expect("a file of a test");
        let settings = FilmSettings { size: SIZE.map(u32::from), rate_max: 30, sounds: self.sounds };
        let mut film = Encoder::new(file, settings).expect("a film starts");
        let black = vec![0; usize::from(SIZE[0]) * usize::from(SIZE[1]) * 4];
        film.frame(Duration::ZERO, &black).expect("a frame of its size");
        let (filmed, _file) = film.finish(Duration::from_nanos(LENGTH.get())).expect("it has a frame");
        Bytes::new(filmed.bytes)
    }
}

/// The fake app.
pub struct FakeVideographer {
    /// The app whose tiles it films.
    app: Arc<FakePhotographer>,
    filming: Mutex<Vec<Filming>>,
    films: Mutex<Vec<FilmWanted>>,
    /// The films of recorded time not drawn yet, in the order asked.
    drawing: Mutex<Vec<(RenderWanted, ClipTeller)>>,
}

impl FakeVideographer {
    /// Films the tiles of `app`.
    pub fn new(app: Arc<FakePhotographer>) -> Arc<Self> {
        Arc::new(Self {
            app,
            filming: Mutex::default(),
            films: Mutex::default(),
            drawing: Mutex::default(),
        })
    }

    /// The films asked of it so far, those it refused too.
    pub fn films(&self) -> Vec<FilmWanted> {
        locked(&self.films).clone()
    }

    /// The films of recorded time that wait to be drawn.
    pub fn drawing(&self) -> Vec<RenderWanted> {
        locked(&self.drawing).iter().map(|(wanted, _)| wanted.clone()).collect()
    }

    /// Tells `commands` that each film of recorded time that waits is half drawn.
    pub fn draw_half(&self, commands: &Commands) {
        for wanted in self.drawing() {
            commands.render_progress(wanted.session, wanted.job, Permille::new(500), "drawing");
        }
    }

    /// Draws each film of recorded time that waits, or gives up the one whose job was cancelled, and tells `commands`.
    pub fn draw(&self, commands: &Commands) {
        let drawing = std::mem::take(&mut *locked(&self.drawing));
        for (wanted, teller) in drawing {
            if wanted.stop.asked() {
                teller.failed(CANCELLED);
                commands.render_ended(wanted.session, wanted.job, Ended::Cancelled);
                continue;
            }
            let sounds = if wanted.how.sound == SceneSound::Silent {
                Sounds::None
            } else {
                Sounds::One(Sound::Data)
            };
            Filming::begin(teller, (&wanted.folder, "Lane"), sounds).end(ClipEnd::Done);
            commands.render_ended(wanted.session, wanted.job, Ended::Done);
        }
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
                let sounds = match (wanted.how.sound, wanted.voice.is_some()) {
                    (true, true) => Sounds::Both,
                    (true, false) => Sounds::One(Sound::Data),
                    (false, true) => Sounds::One(Sound::Voice),
                    (false, false) => Sounds::None,
                };
                let film = Filming::begin(teller, (&wanted.folder, "Timeline"), sounds);
                locked(&self.filming).push(film);
                Ok(())
            }
        };
        locked(&self.films).push(wanted);
        Box::pin(async move { begun })
    }

    fn stop(&self, clip: ClipId, end: ClipEnd) {
        let stopped: Vec<_> = locked(&self.filming).extract_if(.., |film| film.teller.clip() == clip).collect();
        for film in stopped {
            film.end(end);
        }
    }

    fn render(&self, wanted: RenderWanted, teller: ClipTeller) {
        locked(&self.drawing).push((wanted, teller));
    }
}
