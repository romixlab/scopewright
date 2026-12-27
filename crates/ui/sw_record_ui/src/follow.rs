//! The levels the panel listens to while it is drawn: the inputs it shows, followed as one reader (REC-13).
//!
//! Whether an input is taken from the program that uses it holds for a whole stream of readings, so the inputs the
//! person takes over have a stream of their own.
//!
//! The session refuses a whole stream for one input it cannot give, so a refused stream is opened again in halves: the
//! input at fault ends up alone, and the others are heard.

use crate::model::Key;
use egui::Context;
use futures_lite::StreamExt as _;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned};
use sw_api::sw_session_api::{InputState, Inputs as _, READINGS_SOURCES_MAX, Session as _, SessionError, SourceReadingOwned};
use sw_panels::{Api, window_time};
use ve_basics::calls::im_promise::{Follow as Stream, FollowEnd};
use wire_weaver::call::CallError;
use wire_weaver::promise::{Opens, Streamed};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// The time between two readings of an input: the bars move on their own between them.
pub(crate) const EVERY: Millis<u32> = Millis::new(50);

/// How long after a stream ended or was refused it is opened again.
const REOPEN: Millis<u64> = Millis::new(1_000);

/// Most readings of one stream taken in a frame; the rest wait for the next one.
const READINGS_PER_FRAME_MAX: Count<Item, u32> = Count::new(1_024);

/// Most readings of one input that come while the panel is not drawn before its stream ends: those of two seconds.
const UNSEEN_MAX: Count<Item, u64> = Count::new(40);

/// An item of a stream: its open first, then the readings, or the error that ends it.
type Reading = Result<Streamed<(), SourceReadingOwned>, CallError<SessionError>>;

/// The inputs of one stream.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    inputs: Vec<Key>,
    /// Whether they are taken from the program that uses them.
    take_over: bool,
}

/// The inputs whose levels the panel follows.
#[derive(Debug, Default)]
pub(crate) struct Follow {
    streams: Vec<Heeded>,
    /// The streams of the inputs asked for before, kept until those that replace them are open: an input in both is
    /// not closed in between.
    before: Vec<Heeded>,
}

impl Follow {
    /// Follows `inputs`, taking those of `take_over` from the program that uses them, and gives the readings that came
    /// since the last frame. An input whose stream ended gives one reading without channels, so no level stands still.
    ///
    /// The stream is opened again when either set changes and closed when `inputs` is empty; a panel that is not drawn
    /// follows nothing. Which inputs may be listened to is for the caller to say.
    pub(crate) fn poll(&mut self, ctx: &Context, api: &Api, inputs: BTreeSet<Key>, take_over: &BTreeSet<Key>) -> Vec<SourceReadingOwned> {
        self.ask(streams_of(inputs, take_over));
        let mut heard = Vec::new();
        for mut stream in std::mem::take(&mut self.streams) {
            match stream.take(ctx, api, &mut heard) {
                Next::Stays => self.streams.push(stream),
                Next::Halves => self.streams.extend(stream.halves(api)),
            }
        }
        if !self.streams.iter().any(Heeded::is_opening) {
            self.before.clear();
        }
        heard
    }

    /// Whether it follows an input.
    pub(crate) fn is_on(&self) -> bool {
        !self.streams.is_empty()
    }

    /// Whether a stream ended because the panel was not drawn: it opens again in the next [Self::poll].
    pub(crate) fn ran_out(&self) -> bool {
        self.streams.iter().any(Heeded::ran_out)
    }

    /// Why nothing is heard of `source`: the reason its stream was refused or broke, until it is open again.
    pub(crate) fn refused(&self, source: &SourceRefOwned) -> Option<&str> {
        let input = Key::of(source);
        let stream = self.streams.iter().find(|stream| stream.asked.inputs.contains(&input))?;
        stream.refused.as_deref()
    }

    /// Keeps the streams of `asked` that run and adds those that do not.
    fn ask(&mut self, asked: Vec<Asked>) {
        // one that was asked for before and is again goes on
        let running = std::mem::take(&mut self.streams).into_iter().chain(std::mem::take(&mut self.before));
        let (kept, left) = running.partition::<Vec<_>, _>(|stream| asked.contains(&stream.whole));
        self.streams = kept;
        self.before = left;
        for asked in asked {
            if !self.streams.iter().any(|stream| stream.whole == asked) {
                let link = Link::Closed(Millis::new(0));
                self.streams.push(Heeded { whole: asked.clone(), asked, link, refused: None });
            }
        }
    }
}

/// The streams `inputs` need: those of `take_over` apart from the others, each as many as one stream follows.
fn streams_of(inputs: BTreeSet<Key>, take_over: &BTreeSet<Key>) -> Vec<Asked> {
    let (taken, others) = inputs.into_iter().partition::<Vec<_>, _>(|input| take_over.contains(input));
    [(others, false), (taken, true)]
        .into_iter()
        .flat_map(|(inputs, take_over)| {
            let streams = inputs.chunks(READINGS_SOURCES_MAX).map(|inputs| Asked { inputs: inputs.to_vec(), take_over });
            streams.collect::<Vec<_>>()
        })
        .collect()
}

/// Where the panel stands with a stream.
#[derive(Debug)]
enum Link {
    /// Opened at this time of the window's clock.
    Closed(Millis<u64>),
    /// Followed; `is_open` once the session answered the open.
    Following {
        stream: Stream<Reading>,
        watched: Watched,
        is_open: bool,
    },
}

/// What becomes of a stream after a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// It stays as it is.
    Stays,
    /// The session refused it for one of its inputs, so its halves take its place.
    Halves,
}

/// A stream of readings and what it was opened for.
#[derive(Debug)]
struct Heeded {
    /// The stream the panel asked for, of which this one is a part once the session refused it.
    whole: Asked,
    asked: Asked,
    link: Link,
    /// Why it was refused or broke, until it is open again.
    refused: Option<String>,
}

/// When a stream that broke or `ended` at `now` is opened again: at once where it ended while nobody looked.
fn reopens(ended: Option<FollowEnd>, ran_out: bool, now: Millis<u64>) -> Millis<u64> {
    let is_unseen = ended == Some(FollowEnd::Ended) && ran_out;
    if is_unseen { now } else { now.saturating_add(REOPEN) }
}

impl Heeded {
    /// Whether the session has not answered the open yet.
    fn is_opening(&self) -> bool {
        matches!(self.link, Link::Following { is_open: false, .. })
    }

    /// Whether it ended because the panel was not drawn.
    fn ran_out(&self) -> bool {
        matches!(&self.link, Link::Following { watched, .. } if watched.ran_out())
    }

    /// Adds the readings that came to `heard`, opening the stream when it is time to. The runtime wakes `ctx` for each
    /// reading.
    fn take(&mut self, ctx: &Context, api: &Api, heard: &mut Vec<SourceReadingOwned>) -> Next {
        let now = window_time(ctx);
        let (stream, watched, is_open) = match &mut self.link {
            Link::Closed(until) => {
                let until = *until;
                self.open_from(until, now, ctx, api);
                return Next::Stays;
            }
            Link::Following { stream, watched, is_open } => (stream, watched, is_open),
        };
        watched.seen();
        let refusal = drain(stream, is_open, heard);
        if *is_open {
            self.refused = None;
        }
        // The session's own refusal is about an input; a link that is down is about them all.
        let is_for_one = matches!(refusal, Some(CallError::Api(_))) && !*is_open;
        if stream.has_items() {
            ctx.request_repaint();
        } else if is_for_one && self.asked.inputs.len() > 1 {
            return Next::Halves;
        } else if refusal.is_some() || stream.ended().is_some() {
            let until = reopens(stream.ended(), watched.ran_out(), now);
            let why = reason(refusal, stream.ended());
            heard.extend(self.close(why, until));
            ctx.request_repaint_after(until.saturating_sub(now).into());
        }
        Next::Stays
    }

    /// Closes the stream for `why`, to be opened again from `until` on; what its inputs read meanwhile.
    fn close(&mut self, why: Option<String>, until: Millis<u64>) -> impl Iterator<Item = SourceReadingOwned> {
        self.refused = why;
        self.link = Link::Closed(until);
        self.asked.inputs.iter().filter_map(source).map(nothing)
    }

    /// Opens the stream once it is `until`; before that, wakes `ctx` then.
    fn open_from(&mut self, until: Millis<u64>, now: Millis<u64>, ctx: &Context, api: &Api) {
        if now < until {
            ctx.request_repaint_after(until.saturating_sub(now).into());
        } else {
            self.link = open(api, &self.asked);
        }
    }

    /// The streams of each half of the inputs, opened at once.
    fn halves(self, api: &Api) -> Vec<Self> {
        let Self { whole, asked, .. } = self;
        let half = asked.inputs.len().div_ceil(2).max(1);
        let halves = asked
            .inputs
            .chunks(half)
            .map(|inputs| Asked { inputs: inputs.to_vec(), take_over: asked.take_over });
        halves
            .map(|asked| Self {
                whole: whole.clone(),
                link: open(api, &asked),
                asked,
                refused: None,
            })
            .collect()
    }
}

/// Adds the readings that came on `stream` to `heard`; the error that ended it.
fn drain(stream: &mut Stream<Reading>, is_open: &mut bool, heard: &mut Vec<SourceReadingOwned>) -> Option<CallError<SessionError>> {
    let max = usize::try_from(READINGS_PER_FRAME_MAX.get()).unwrap_or(usize::MAX);
    let mut refusal = None;
    for item in stream.take(max) {
        match item {
            Ok(Streamed::Opened(())) => *is_open = true,
            Ok(Streamed::Item(reading)) => heard.push(reading),
            Err(error) => refusal = Some(error),
        }
    }
    refusal
}

/// Why a stream gives nothing more: the `refusal` that ended it, or how it `ended`; `None` for one that came to its end.
fn reason(refusal: Option<CallError<SessionError>>, ended: Option<FollowEnd>) -> Option<String> {
    refusal.map(|error| error.to_string()).or_else(|| match ended? {
        FollowEnd::Ended => None,
        FollowEnd::Lost => Some("the session stopped reading the level".to_owned()),
        FollowEnd::Full(full) => Some(format!("not opened: {full}")),
    })
}

/// The stream of `asked`, followed on the session's runtime until the panel is not drawn any more.
fn open(api: &Api, asked: &Asked) -> Link {
    let watched = Watched::new(asked.inputs.len());
    let sources: Vec<SourceRefOwned> = asked.inputs.iter().filter_map(source).collect();
    let (caller, take_over, seen) = (sw_panels::caller(api), asked.take_over, watched.clone());
    let make = move || {
        let seen = seen.clone();
        let opened = Opens::opened(readings(caller.clone(), sources.clone(), take_over));
        opened.take_while(move |_| seen.item())
    };
    Link::Following {
        stream: Stream::spawn(api.runtime(), "record.readings", make),
        watched,
        is_open: false,
    }
}

/// The type of an open that answers with a stream of readings.
type Opened = Result<Result<((), wire_weaver::call::ItemStream<SourceReadingOwned>), SessionError>, wire_weaver::call::Error>;

/// Opens the readings of `sources` as the person at the window.
async fn readings(api: Caller, sources: Vec<SourceRefOwned>, take_over: bool) -> Opened {
    let cx = api.cx();
    let sources = MaxLen::new(sources).unwrap_or_default();
    api.session().inputs().readings(&cx, sources, EVERY, take_over).await
}

/// The input `key` names; `None` for a name longer than the session takes, which it never lists.
fn source(key: &Key) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(key.role.clone()).ok()?),
        path: MaxLen::new(key.path.clone()).ok()?,
    })
}

/// A reading of `source` that says nothing is heard of it.
fn nothing(source: SourceRefOwned) -> SourceReadingOwned {
    SourceReadingOwned {
        source,
        state: InputState::Closed,
        at: SessionTime::new(Nanos::new(0)),
        over: Nanos::new(0),
        channels: MaxLen::default(),
        recording: None,
    }
}

/// Whether anyone looks at the levels of one stream: the panel says so in each frame it is drawn, and the stream ends
/// once it no longer does, which lets the inputs go.
#[derive(Debug, Clone)]
struct Watched(Arc<Watch>);

#[derive(Debug)]
struct Watch {
    /// The readings since the panel was drawn last.
    unseen: AtomicU64,
    /// The most of them before the stream ends.
    max: Count<Item, u64>,
    /// Whether the stream ended because nobody looked; it stays so.
    ran_out: AtomicBool,
}

impl Watched {
    /// The watch of a stream of `inputs` inputs.
    fn new(inputs: usize) -> Self {
        let inputs = u64::try_from(inputs).unwrap_or(u64::MAX).max(1);
        Self(Arc::new(Watch {
            unseen: AtomicU64::new(0),
            max: Count::new(UNSEEN_MAX.get().saturating_mul(inputs)),
            ran_out: AtomicBool::new(false),
        }))
    }

    /// The panel was drawn.
    fn seen(&self) {
        self.0.unseen.store(0, Ordering::Relaxed);
    }

    /// Whether the stream ended because the panel was not drawn.
    fn ran_out(&self) -> bool {
        self.0.ran_out.load(Ordering::Acquire)
    }

    /// Counts an item; whether the stream goes on.
    fn item(&self) -> bool {
        let goes_on = self.0.unseen.fetch_add(1, Ordering::Relaxed) < self.0.max.get();
        if !goes_on {
            self.0.ran_out.store(true, Ordering::Release);
        }
        goes_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use sw_record_testkit::{AT_48K, Bench, SOUND};
    use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

    /// Most turns a test waits for the session's own threads, and how long each is.
    const TURNS_MAX: usize = 1_000;
    const TURN: Duration = Duration::from_millis(5);

    fn key(at: usize) -> Key {
        Key { role: format!("audio{at:03}"), path: "samples".to_owned() }
    }

    #[test]
    fn an_input_taken_over_has_a_stream_of_its_own() {
        let inputs = BTreeSet::from([key(0), key(1), key(2)]);
        let streams = streams_of(inputs, &BTreeSet::from([key(1), key(7)]));
        assert_eq!(
            streams,
            [
                Asked { inputs: vec![key(0), key(2)], take_over: false },
                Asked { inputs: vec![key(1)], take_over: true },
            ]
        );
    }

    #[test]
    fn no_input_needs_no_stream_and_many_need_several() {
        assert_eq!(streams_of(BTreeSet::new(), &BTreeSet::from([key(0)])), []);
        let many = streams_of((0..=READINGS_SOURCES_MAX).map(key).collect(), &BTreeSet::new());
        let lengths: Vec<usize> = many.iter().map(|asked| asked.inputs.len()).collect();
        assert_eq!(lengths, [READINGS_SOURCES_MAX, 1]);
    }

    #[test]
    fn a_change_keeps_the_streams_it_does_not_touch() {
        let mut follow = Follow::default();
        let taken = BTreeSet::from([key(2)]);
        follow.ask(streams_of(BTreeSet::from([key(0), key(2)]), &taken));
        follow.ask(streams_of(BTreeSet::from([key(0), key(1), key(2)]), &taken));

        let asked: Vec<&Asked> = follow.streams.iter().map(|stream| &stream.asked).collect();
        assert_eq!(asked.len(), 2);
        assert!(asked.contains(&&Asked { inputs: vec![key(2)], take_over: true }));
        assert!(asked.contains(&&Asked { inputs: vec![key(0), key(1)], take_over: false }));
        assert_eq!(follow.before.len(), 1, "the stream before runs until the new one is open");
    }

    #[test]
    fn a_second_change_keeps_what_waits_for_the_first() {
        let mut follow = Follow::default();
        let nobody = BTreeSet::new();
        for inputs in [vec![key(0)], vec![key(0), key(1)], vec![key(0), key(1), key(2)]] {
            follow.ask(streams_of(inputs.into_iter().collect(), &nobody));
        }
        assert_eq!(follow.before.len(), 2, "none of those before is closed until the last one is open");

        follow.ask(streams_of(BTreeSet::from([key(0)]), &nobody));
        assert_eq!(follow.streams.len(), 1);
        assert_eq!(follow.before.len(), 2, "the first one is taken back, not opened a second time");
    }

    #[test]
    fn an_input_the_session_refuses_does_not_silence_the_others() {
        let bench = Bench::new();
        bench.set_card_format(AT_48K);
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let api = bench.api.clone().promises(runtime);
        let sound = Key::of(&sw_record_testkit::source(SOUND, "samples"));
        let unknown = [key(1), key(2)];
        let inputs = BTreeSet::from([unknown[0].clone(), sound.clone(), unknown[1].clone()]);

        let (ctx, mut follow) = (Context::default(), Follow::default());
        let refused = |follow: &Follow, input: &Key| follow.refused(&source(input)?).map(str::to_owned);
        let mut is_heard = false;
        for _ in 0..TURNS_MAX {
            let heard = follow.poll(&ctx, &api, inputs.clone(), &BTreeSet::new());
            is_heard |= heard.iter().any(|reading| Key::of(&reading.source) == sound && !reading.channels.is_empty());
            if is_heard && unknown.iter().all(|input| refused(&follow, input).is_some()) {
                break;
            }
            bench.release(1);
            manual.settle();
            std::thread::sleep(TURN);
        }
        assert!(is_heard, "the sound card is heard beside inputs the session does not know");
        assert_eq!(refused(&follow, &sound), None);
        for input in &unknown {
            assert!(refused(&follow, input).is_some_and(|why| !why.is_empty()), "{input:?} says why it is silent");
        }
        let with_sound: Vec<_> = follow.streams.iter().filter(|stream| stream.asked.inputs.contains(&sound)).collect();
        assert_eq!(with_sound.len(), 1);
        assert_eq!(with_sound[0].asked.inputs, [sound], "it has left those that are refused");
    }

    #[test]
    fn a_stream_nobody_looks_at_ends() {
        let watched = Watched::new(1);
        for _ in 0..UNSEEN_MAX.get() {
            assert!(watched.item());
        }
        watched.seen();
        assert!(watched.item(), "it was looked at in time");
        for _ in 1..UNSEEN_MAX.get() {
            assert!(watched.item());
        }
        assert!(!watched.ran_out());
        assert!(!watched.item());
        assert!(watched.ran_out());
    }
}
