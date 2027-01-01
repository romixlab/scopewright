//! What a film asks of the person (PLAT-82): the words of its question at the gate, and the microphone for its voice.
//!
//! `start_with_voice` passes the gate first. It then waits here, until the person picks a card, films without the voice
//! or wants no film. No card is opened before: nobody is heard unasked.

use crate::host::{PictureHost, PicturedSession};
use futures_channel::oneshot;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, SessionSpan};
use sw_devices::VoiceSource;
use sw_picture_api::SubjectOwned;
use sw_picture_api::video::VideoError;
use sw_session_host::lock::locked;
use wire_weaver::ConnectionId;
use wire_weaver::call::{CallError, Error};
use ww_si::Millis;

/// Longest a film waits for the person to pick a microphone.
pub const VOICE_ANSWER_MAX: SessionSpan = SessionSpan::new(300_000_000_000);

/// Most films that wait for the person to pick a microphone.
pub const VOICES_WANTED_MAX: usize = 4;

/// The name of the work that looks which sound cards there are.
const CARDS_TASK: &str = "sw-voice-cards";

/// The number of a film that waits for a microphone, for as long as the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoiceWantedId(pub u32);

/// A film that waits for the person to pick a microphone.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceWanted {
    /// Its number, for the answer.
    pub id: VoiceWantedId,
    /// Who films.
    pub by: ActorId,
    /// The caller's connection: a window answers its own call at once.
    pub connection: ConnectionId,
    /// What is filmed.
    pub what: SubjectOwned,
    /// When the film ends by itself; `None`: once it is stopped.
    pub longest: Option<Millis<u64>>,
}

/// What the person says to a film that wants a voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceAnswer {
    /// It gets the voice of the card with this device key.
    Card(String),
    /// It is filmed without a voice.
    WithoutVoice,
    /// It is not filmed.
    NoFilm,
}

/// A film on the list, and where its answer goes.
type Waiting = (VoiceWanted, oneshot::Sender<VoiceAnswer>);

/// The sound cards a voice can come from, and the films that wait for one.
#[derive(Default)]
pub(crate) struct Voices {
    source: Mutex<Option<Arc<dyn VoiceSource>>>,
    waiting: Mutex<WaitingFilms>,
}

/// The films that wait, oldest first.
#[derive(Default)]
struct WaitingFilms {
    /// The number the last one got.
    last: u32,
    films: Vec<Waiting>,
}

impl Voices {
    /// Takes the sound cards from `source` from now on.
    pub(crate) fn take_from(&self, source: Arc<dyn VoiceSource>) {
        *locked(&self.source) = Some(source);
    }

    /// The sound cards a voice can come from, once the app gave them.
    pub(crate) fn source(&self) -> Option<Arc<dyn VoiceSource>> {
        locked(&self.source).clone()
    }

    /// The films that wait, oldest first.
    pub(crate) fn wanted(&self) -> Vec<VoiceWanted> {
        locked(&self.waiting).films.iter().map(|(wanted, _)| wanted.clone()).collect()
    }

    /// Takes the film `id` off the list.
    fn take(&self, id: VoiceWantedId) -> Option<Waiting> {
        let mut waiting = locked(&self.waiting);
        let at = waiting.films.iter().position(|(wanted, _)| wanted.id == id)?;
        Some(waiting.films.remove(at))
    }
}

/// A film on the list, which leaves it with this: a caller that goes away takes its question along.
struct Asked<H: PictureHost> {
    process: Arc<H>,
    id: VoiceWantedId,
}

impl<H: PictureHost> Drop for Asked<H> {
    fn drop(&mut self) {
        if self.process.studio().voices.take(self.id).is_some() {
            wake(&*self.process);
        }
    }
}

/// Wakes who follows the sessions, among them the windows that show the question.
fn wake<H: PictureHost>(process: &H) {
    for session in process.sessions() {
        session.wake();
    }
}

/// Who films what, and for how long.
pub(crate) struct Film {
    pub(crate) by: ActorId,
    pub(crate) connection: ConnectionId,
    pub(crate) what: SubjectOwned,
    pub(crate) longest: Option<Millis<u64>>,
}

/// Puts `film` on the list; the answer comes on the receiver.
fn ask<H: PictureHost>(process: &Arc<H>, film: Film) -> Result<(Asked<H>, oneshot::Receiver<VoiceAnswer>), VideoError> {
    let Film { by, connection, what, longest } = film;
    let (answer, answered) = oneshot::channel();
    let id = {
        let mut waiting = locked(&process.studio().voices.waiting);
        if waiting.films.len() >= VOICES_WANTED_MAX {
            return Err(VideoError::Busy);
        }
        waiting.last = waiting.last.wrapping_add(1);
        let id = VoiceWantedId(waiting.last);
        waiting.films.push((VoiceWanted { id, by, connection, what, longest }, answer));
        id
    };
    wake(&**process);
    Ok((Asked { process: process.clone(), id }, answered))
}

/// The device key of the card the person picks for `film`; `None` for a film without a voice.
///
/// # Errors
///
/// [VideoError::NoMicrophone] on a PC without a card, before the person is asked, [VideoError::Busy] while as many films
/// wait as may, and a denial when the person wants no film or does not answer in time.
pub(crate) async fn picked<H: PictureHost>(process: &Arc<H>, film: Film) -> Result<Option<String>, CallError<VideoError>> {
    let source = process.studio().voices.source().ok_or(CallError::Api(VideoError::NoMicrophone))?;
    let cards = sw_session_host::host::blocking(&**process.tasks(), CARDS_TASK, move || source.cards()).await?;
    if cards.is_empty() {
        return Err(CallError::Api(VideoError::NoMicrophone));
    }
    let (asked, answered) = ask(process, film).map_err(CallError::Api)?;
    let expired = process.clock().sleep_until(process.clock().now() + VOICE_ANSWER_MAX);
    let said = futures_lite::future::or(async { answered.await.ok() }, async {
        expired.await;
        None
    })
    .await;
    drop(asked);
    match said {
        Some(VoiceAnswer::Card(key)) => Ok(Some(key)),
        Some(VoiceAnswer::WithoutVoice) => Ok(None),
        Some(VoiceAnswer::NoFilm) => Err(Error::denied("the person wants no film").into()),
        None => Err(Error::denied("nobody picked a microphone within 5 minutes").into()),
    }
}

/// Answers the film `wanted`, for the person; nothing happens where it no longer waits.
pub fn answer_voice<H: PictureHost>(process: &H, wanted: VoiceWantedId, answer: VoiceAnswer) {
    if let Some((_, waits)) = process.studio().voices.take(wanted) {
        // a caller that went away meanwhile wants no answer
        waits.send(answer).ok();
        wake(process);
    }
}

/// What the question for the frames of cameras says after the name of who asks (CAM-3).
const SEES_FRAMES: &str = "wants to see what the cameras of this project recorded, until the project closes. An agent on a cloud model \
                           sends what it sees to the maker of that model";

/// What the question of the call at `path` with `args` says after the name of who asks: what is filmed, and for how long.
/// Every other call says `otherwise`. `args` gives the arguments as text; `None` where they are not known whole.
pub fn says<'a>(path: &str, args: impl FnOnce() -> Option<&'a str>, otherwise: String) -> String {
    if path == "camera.see_frames" {
        return SEES_FRAMES.to_owned();
    }
    if !path.starts_with("picture.video.start_") {
        return otherwise;
    }
    let args = args().and_then(|args| serde_json::from_str::<Value>(args).ok());
    args.and_then(|args| question(path, &args)).unwrap_or(otherwise)
}

/// The question of the film that the command at `path` starts with `args`; `None` for another command.
fn question(path: &str, args: &Value) -> Option<String> {
    let length = length(args.get("how")?.get("longest")?)?;
    match path {
        "picture.video.start_window" => Some(format!("wants to film the whole window {length}")),
        "picture.video.start_private_tile" => {
            // a title comes from a stranger: in quotes, its own escaped
            let title = args.get("title")?.as_str()?;
            Some(format!("wants to film the tile {title:?} {length}"))
        }
        "picture.video.start_with_voice" => Some(format!(
            "wants to film with your voice {length}. You pick the microphone next, or film without the voice"
        )),
        _ => None,
    }
}

/// How long a film runs whose argument `longest` is this.
fn length(longest: &Value) -> Option<String> {
    if longest.is_null() {
        return Some("until it is stopped".to_owned());
    }
    let text = longest.as_str()?;
    let whole = text.strip_suffix(" ms").and_then(|number| number.parse().ok()).map(Millis::new);
    Some(format!("for at most {}", whole.map_or_else(|| text.to_owned(), worded)))
}

/// `span` in minutes and seconds.
fn worded(span: Millis<u64>) -> String {
    let (minutes, rest) = (span.get() / 60_000, span.get() % 60_000);
    let seconds = match (rest / 1000, rest % 1000) {
        (whole, 0) => format!("{whole} s"),
        (whole, part) => format!("{} s", format!("{whole}.{part:03}").trim_end_matches('0')),
    };
    match (minutes, rest) {
        (0, _) => seconds,
        (_, 0) => format!("{minutes} min"),
        _ => format!("{minutes} min {seconds}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{question, worded};
    use serde_json::json;
    use ww_si::Millis;

    #[test]
    fn a_question_names_what_is_filmed_and_the_length() {
        let window = question("picture.video.start_window", &json!({ "how": { "longest": "30000 ms" } }));
        assert_eq!(window.as_deref(), Some("wants to film the whole window for at most 30 s"));
        let args = json!({ "title": "Claude \"6\"", "tile": 4, "how": { "longest": null } });
        let tile = question("picture.video.start_private_tile", &args);
        assert_eq!(tile.as_deref(), Some(r#"wants to film the tile "Claude \"6\"" until it is stopped"#));
        let voice = question("picture.video.start_with_voice", &json!({ "how": { "longest": "2 min" } })).expect("a question");
        assert!(voice.starts_with("wants to film with your voice for at most 2 min."), "{voice}");
        assert_eq!(question("picture.video.start_window", &json!({})), None, "arguments that do not say it");
    }

    #[test]
    fn a_length_is_told_in_minutes_and_seconds() {
        for (span, words) in [
            (500, "0.5 s"),
            (30_000, "30 s"),
            (60_000, "1 min"),
            (90_050, "1 min 30.05 s"),
            (7_200_000, "120 min"),
        ] {
            assert_eq!(worded(Millis::new(span)), words);
        }
    }
}
