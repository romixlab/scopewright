//! The app's side of `picture.video`: it finds the window of each film asked for and begins its thread.

use eframe::{egui, egui_wgpu::RenderState};
use futures_channel::oneshot;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use sw_across::{Across, WindowId};
use sw_api::sw_picture_api::PictureError;
use sw_api::sw_picture_api::video::{ClipEnd, ClipId};
use sw_commands::{Commands, FilmWanted, RenderWanted, Videographer};
use sw_session_host::lock::locked;
use sw_session_host::{Tasks as _, Threads};
use sw_video::ClipTeller;
use wire_weaver::call::BoxFuture;

use super::subject::Subject;
use super::take::{Followed, Running, Take};
use super::writer;
use crate::scene::{self, Shown};
use crate::videos::FilmShown;
use crate::videos::render::Renders;

/// The thread of a film.
const FILM_TASK: &str = "sw-film";

/// The thread that finishes the films a crash cut off.
const RECOVER_TASK: &str = "sw-film-recover";

/// How often the windows are looked through for films whose tile closed.
const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// How long the end of the app waits for the files of its films.
const SETTLE_MAX: Duration = Duration::from_secs(3);

/// Who asked for a film hears whether it began.
pub(super) type Answer = oneshot::Sender<Result<(), PictureError>>;

/// A film asked for, until the next frame of the main window takes it.
struct Wish {
    wanted: FilmWanted,
    teller: ClipTeller,
    answer: Answer,
}

/// The films asked for since the last frame of the main window; the clips allow a few at once.
#[derive(Default)]
struct Wishes(Mutex<Vec<Wish>>);

/// What became of the films a crash cut off.
enum Recovery {
    /// The folders are not known yet.
    Waits,
    Runs(Arc<Mutex<Option<Vec<PathBuf>>>>),
    Told,
}

/// Films of the app, held by the app beside its pictures.
pub(crate) struct Films {
    wishes: Arc<Wishes>,
    running: Arc<Running>,
    /// Those drawn from recorded time; they end with this.
    _renders: Arc<Renders>,
    recovery: Recovery,
}

impl Films {
    /// With the videographer to give the session's `commands`, which wakes the main window `ctx`; `state` is the GPU of that
    /// window.
    pub(crate) fn new(ctx: &egui::Context, state: Option<RenderState>, commands: &Commands) -> (Self, Arc<dyn Videographer>) {
        let wishes: Arc<Wishes> = Arc::default();
        let running: Arc<Running> = Arc::default();
        let renders = Arc::new(Renders::new(ctx, state, commands));
        // the commands hold the videographer and each film holds the commands: a videographer that held the films would keep all
        let videographer = AppVideographer {
            wishes: Arc::downgrade(&wishes),
            running: Arc::downgrade(&running),
            renders: Arc::downgrade(&renders),
            ctx: ctx.clone(),
        };
        let own = Self { wishes, running, _renders: renders, recovery: Recovery::Waits };
        (own, Arc::new(videographer))
    }

    /// Begins the films asked for since the last frame and looks after those that run. Once a frame of the main window `ctx`.
    pub(crate) fn frame(&mut self, ctx: &egui::Context, commands: &Commands) {
        self.recover(ctx, commands);
        let running = Arc::downgrade(&self.running);
        let across = Across::of(ctx);
        across.with(|Followed(followed)| *followed = running);
        let wishes = std::mem::take(&mut *locked(&self.wishes.0));
        let mut takes = locked(&self.running.0).clone();
        takes.retain(|take| !take.is_over());
        // only this thread adds one
        locked(&self.running.0).clone_from(&takes);
        if wishes.is_empty() && takes.is_empty() {
            return;
        }
        let windows = scene::windows(ctx);
        for take in takes {
            take.look_for(&windows);
        }
        for wish in wishes {
            if let Some(window) = self.begin(wish, (ctx, commands), &windows) {
                across.wake_window(window);
            }
        }
        ctx.request_repaint_after(LOOK_AGAIN);
    }

    /// Begins the film `wish` where its subject is in `windows`; its window.
    fn begin(&self, wish: Wish, main: (&egui::Context, &Commands), windows: &[Shown]) -> Option<WindowId> {
        let Wish { wanted, teller, answer } = wish;
        if answer.is_canceled() {
            teller.failed(writer::UNHEARD);
            return None;
        }
        let subject = Subject::of(&wanted);
        let window = match subject.find(windows) {
            Ok(window) => window,
            Err(why) => {
                teller.failed(&why.to_string());
                // an ask that stopped waiting is told nothing
                let _unheard = answer.send(Err(why));
                return None;
            }
        };
        let take = Arc::new(Take::new((teller.clip(), wanted), (subject, window), main));
        locked(&self.running.0).push(Arc::clone(&take));
        let filmed = Arc::clone(&take);
        // a thread that does not start drops the teller and the answer, and both then say that there is no film
        if Threads.blocking(FILM_TASK, Box::new(move || writer::film(&filmed, teller, answer))).is_err() {
            take.close();
        }
        Some(window)
    }

    /// Finishes the films a crash cut off, on a thread, and tells of them in the window `ctx`.
    fn recover(&mut self, ctx: &egui::Context, commands: &Commands) {
        let next = match &self.recovery {
            Recovery::Told => return,
            Recovery::Waits => {
                let Some(folders) = commands.video_folders() else { return };
                let found: Arc<Mutex<Option<Vec<PathBuf>>>> = Arc::default();
                let (finds, wakes) = (Arc::clone(&found), ctx.clone());
                let work = move || {
                    let films: Vec<PathBuf> = folders.iter().flat_map(|folder| sw_video::recover(folder)).collect();
                    *locked(&finds) = Some(films);
                    wakes.request_repaint();
                };
                // the next start tries again
                let is_begun = Threads.blocking(RECOVER_TASK, Box::new(work)).is_ok();
                if is_begun { Recovery::Runs(found) } else { Recovery::Told }
            }
            Recovery::Runs(found) => {
                let Some(films) = locked(found).take() else { return };
                if let Some((title, why)) = words(&films) {
                    sw_panels::notice::raise(ctx, title, why);
                }
                Recovery::Told
            }
        };
        self.recovery = next;
    }

    /// The films of the screen, for their outlines and chips.
    pub(crate) fn shown(&self) -> Vec<FilmShown> {
        let takes = locked(&self.running.0).clone();
        takes.iter().filter_map(|take| take.shown()).collect()
    }

    /// Makes the voice of `clip` silence, or heard again.
    pub(crate) fn mute(&self, clip: ClipId, is_muted: bool) {
        if let Some(take) = self.running.of(clip) {
            take.mute(is_muted);
        }
    }
}

impl Drop for Films {
    /// The app ends: each film is kept.
    fn drop(&mut self) {
        locked(&self.wishes.0).clear();
        let takes = std::mem::take(&mut *locked(&self.running.0));
        for take in &takes {
            take.end(ClipEnd::ProjectClosed);
        }
        let until = Instant::now() + SETTLE_MAX;
        for take in takes {
            take.settle(until.saturating_duration_since(Instant::now()));
        }
    }
}

impl Running {
    fn of(&self, clip: ClipId) -> Option<Arc<Take>> {
        locked(&self.0).iter().find(|take| take.clip == clip).cloned()
    }
}

impl Wishes {
    /// Takes back the film `clip` when it is not begun yet.
    fn give_up(&self, clip: ClipId) -> Option<Wish> {
        let mut wishes = locked(&self.0);
        let at = wishes.iter().position(|wish| wish.teller.clip() == clip)?;
        Some(wishes.remove(at))
    }
}

/// What the person is told of the `films` that were finished; nothing when there are none.
fn words(films: &[PathBuf]) -> Option<(String, String)> {
    let title = match films.len() {
        0 => return None,
        1 => "A film was cut off and plays now".to_owned(),
        count => format!("{count} films were cut off and play now"),
    };
    let names: Vec<_> = films.iter().filter_map(|film| film.file_name()).map(|name| name.to_string_lossy()).collect();
    let folder = films.first().and_then(|film| film.parent()).map(|folder| folder.display().to_string());
    Some((title, format!("{} in {}", names.join(", "), folder.unwrap_or_default())))
}

/// What the commands film with: it leaves a wish and wakes the main window.
struct AppVideographer {
    wishes: Weak<Wishes>,
    running: Weak<Running>,
    renders: Weak<Renders>,
    ctx: egui::Context,
}

/// Takes a film nobody waits for off the wishes: the main window may not draw for long.
struct GiveUp {
    wishes: Weak<Wishes>,
    clip: ClipId,
}

impl Drop for GiveUp {
    fn drop(&mut self) {
        if let Some(wish) = self.wishes.upgrade().and_then(|wishes| wishes.give_up(self.clip)) {
            wish.teller.failed(writer::UNHEARD);
        }
    }
}

impl Videographer for AppVideographer {
    fn film(&self, wanted: FilmWanted, teller: ClipTeller) -> BoxFuture<'static, Result<(), PictureError>> {
        let Some(wishes) = self.wishes.upgrade() else {
            teller.failed("the app ends");
            return Box::pin(async { Err(PictureError::NotDrawn) });
        };
        let (answer, answered) = oneshot::channel();
        let given_up = GiveUp { wishes: Weak::clone(&self.wishes), clip: teller.clip() };
        locked(&wishes.0).push(Wish { wanted, teller, answer });
        self.ctx.request_repaint();
        Box::pin(async move {
            let _given_up = given_up;
            // without an answer the film's thread ended before its first frame
            answered.await.unwrap_or(Err(PictureError::NotDrawn))
        })
    }

    fn stop(&self, clip: ClipId, end: ClipEnd) {
        if let Some(take) = self.running.upgrade().and_then(|running| running.of(clip)) {
            take.end(end);
        } else if let Some(wish) = self.wishes.upgrade().and_then(|wishes| wishes.give_up(clip)) {
            wish.teller.failed(writer::STOPPED);
            let _unheard = wish.answer.send(Err(PictureError::Late));
        }
    }

    fn render(&self, wanted: RenderWanted, teller: ClipTeller) {
        match self.renders.upgrade() {
            Some(renders) => renders.add(wanted, teller),
            None => teller.failed("the app ends"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_person_is_told_of_finished_films_by_name() {
        assert_eq!(words(&[]), None);
        let one = words(&[PathBuf::from("/videos/Timeline.mp4")]).expect("one film");
        assert_eq!(one.1, "Timeline.mp4 in /videos");
        let two = words(&[PathBuf::from("/videos/A.mp4"), PathBuf::from("/videos/B.mp4")]).expect("two films");
        assert_eq!(two.0, "2 films were cut off and play now");
    }
}
