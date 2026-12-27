//! The looks of the open projects at work (SCR-12): the scripts that show the items of tracks.
//!
//! [Looks::of] gives what shows each track that has a look, for the decoders of a lane. A look gets a thread of its own once a
//! lane asks it (`worker`), and its answers are kept with the track until the text of the script changes. One that may not
//! run yet shows nothing, and its lane says why (`unready`).

mod unready;
mod values;
mod wakes;
mod worker;

pub use eventfull_view::decode::ShownBy;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::{SessionId, TrackId};
use sw_script::{Language, Limits};
use sw_script_api::{ScriptId, ScriptTextOwned};
use sw_session_host::lock::locked;
use wakes::Wakes;
pub use wakes::{Listening, Wake};
use worker::Worker;

/// A track, the script chosen for it, and that script with its text; `None` once it is gone.
pub type Chosen = (TrackId, ScriptId, Option<ScriptTextOwned>);

/// The looks at work, of every open session.
#[derive(Default)]
pub struct Looks {
    running: Mutex<HashMap<(SessionId, ScriptId), Running>>,
    /// Counts what may change how a track is shown, but for the answers themselves.
    revision: AtomicU64,
    wakes: Arc<Wakes>,
}

/// A script that shows tracks.
struct Running {
    text: String,
    worker: Arc<Worker>,
    /// What each of them is shown by. Apart, so an item one track fails at leaves the others as they are.
    tracks: BTreeMap<TrackId, ShownBy>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.worker.stop();
    }
}

impl Looks {
    /// What shows each track of `chosen`, those of session `session`, by scripts in `language`. What was answered stays for a
    /// script whose text is the same; the looks of the session that are not among them end.
    pub fn of(&self, session: SessionId, chosen: Vec<Chosen>, language: Option<&Arc<dyn Language>>) -> Vec<(TrackId, ShownBy)> {
        let mut running = locked(&self.running);
        let is_chosen = |script: ScriptId, track: TrackId| chosen.iter().any(|(of, by, _)| *of == track && *by == script);
        running.retain(|(of, script), look| {
            if *of == session {
                look.tracks.retain(|track, _| is_chosen(*script, *track));
            }
            !look.tracks.is_empty()
        });
        let shown = chosen.into_iter().map(|(track, script, text)| {
            let by = match unready::ready(text, language) {
                Ok((text, language)) => {
                    let look = running.entry((session, script)).or_insert_with(|| Running::new(&text, language));
                    if look.text != text {
                        *look = Running::new(&text, language);
                    }
                    look.shown(track, &self.wakes)
                }
                Err(why) => ShownBy::unready(why),
            };
            (track, by)
        });
        shown.collect()
    }

    /// Lets the look of `track` in `session` run again if it failed: the person or an agent chose it once more.
    pub fn again(&self, session: SessionId, track: TrackId) {
        let mut running = locked(&self.running);
        for (_, look) in running.iter_mut().filter(|((of, _), _)| *of == session) {
            look.tracks.retain(|of, by| *of != track || by.fault().is_none());
        }
    }

    /// Ends the looks of `session`, whose project closed.
    pub fn forget(&self, session: SessionId) {
        locked(&self.running).retain(|(of, _), _| *of != session);
        self.moved();
    }

    /// Says that a choice, a script or what may run changed: who shows lanes asks [Self::of] again.
    pub fn moved(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.wakes.wake();
    }

    /// Another number after each [Self::moved].
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Runs `wake` after each answer of a look and each [Self::moved], on any thread, until the [Listening] is dropped.
    pub fn listen(&self, wake: Wake) -> Listening {
        self.wakes.listen(wake)
    }
}

impl Running {
    fn new(text: &str, language: &Arc<dyn Language>) -> Self {
        let (made_of, language) = (text.to_owned(), Arc::clone(language));
        let make = move |go| language.look(&made_of, &Limits::default(), go);
        Self {
            text: text.to_owned(),
            worker: Arc::new(Worker::new(Box::new(make))),
            tracks: BTreeMap::new(),
        }
    }

    /// What shows `track`; an answer runs `wakes`.
    fn shown(&mut self, track: TrackId, wakes: &Arc<Wakes>) -> ShownBy {
        let made = || {
            let wakes = Arc::clone(wakes);
            ShownBy::new(Arc::clone(&self.worker) as _, move || wakes.wake())
        };
        self.tracks.entry(track).or_insert_with(made).clone()
    }
}
