//! One connection to the app: the tracks made on it, and the calls that fill them.

use crate::OpenError;
use crate::clock::Clock;
use crate::queue::Queue;
use crate::state::{Head, Holds, Load, Piece, Told};
use core::fmt::Display;
use std::collections::BTreeMap;
use sw_api_types::{SessionTime, TrackRef, cut_list, cut_text};
use sw_capture_api::{
    MADE_TRACKS_MAX, MADE_VALUES_MAX, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, SampledOwned, TrackKind,
};
use sw_client::{Client, Options, connect};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::{AnyQuantityOwned, Millis, Nanos};

/// How long the app may take for a call before its values count as lost.
const CALL_WAIT_MAX: Millis<u32> = Millis::new(30_000);
/// How long the app may take to make tracks: where the person set the app to ask for edits, it asks here.
const MAKE_WAIT_MAX: Millis<u32> = Millis::new(600_000);
/// How often the time is asked at the start of a connection. The quickest answer counts.
const CLOCK_ASKS: u32 = 4;

/// A connection, and the tracks made on it.
pub(crate) struct Link {
    client: Client,
    /// What a time on the program's clock is ahead of the session's.
    ahead: Nanos<i64>,
    /// By the track's place in the list; for one the app did not make, why.
    made: BTreeMap<usize, Result<TrackRef, String>>,
}

/// What became of a call.
enum Done {
    /// The app has it.
    Sent,
    /// The connection is over: it did not arrive, or nobody knows.
    Lost,
    /// The app has too much to do: again in a moment.
    Busy,
    /// The app does not take it, in words.
    Refused(String),
}

/// How [Link::send] ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    /// Every load is on the timeline or counted as dropped.
    All,
    /// The app has too much to do; what is left is back in the queue.
    Busy,
    /// The connection is over; what is left is back in the queue.
    Lost,
}

impl Link {
    /// Connects as `options` say and learns the session's time.
    pub(crate) async fn open(options: &Options, clock: &Clock) -> Result<Self, OpenError> {
        let client = connect(options).await.map_err(OpenError::Connect)?;
        let mut best: Option<(i64, i64)> = None;
        for _ in 0..CLOCK_ASKS {
            let before = clock.now().get();
            let told = client.session().now(&within(&client, CALL_WAIT_MAX)).await;
            let after = clock.now().get();
            let told = told.map_err(|error| OpenError::Clock(error.kind().unwrap_or(ErrorKind::Internal), error.to_string()))?;
            let took = after - before;
            if best.is_none_or(|(shortest, _)| took < shortest) {
                best = Some((took, before + took / 2 - told.raw()));
            }
        }
        let ahead = Nanos::new(best.map_or(0, |(_, ahead)| ahead));
        Ok(Self { client, ahead, made: BTreeMap::new() })
    }

    /// Where the session's time 0 is on the program's clock.
    pub(crate) fn zero(&self) -> Nanos<i64> {
        self.ahead
    }

    /// Returns once the connection is over.
    pub(crate) async fn gone(&self) {
        self.client.disconnected().await;
    }

    /// Closes the connection: the app ends the tracks.
    pub(crate) async fn close(self) {
        // over already is as good
        let _over = self.client.close().await;
    }

    /// `at` of the program's clock on the session's.
    fn time(&self, at: Nanos<i64>) -> SessionTime {
        SessionTime::new(Nanos::new(at.get().saturating_sub(self.ahead.get())))
    }

    /// Sends `loads` and tells `queue` what became of each.
    pub(crate) async fn send(&mut self, queue: &Queue, loads: Vec<Load>) -> Sent {
        let mut end = self.make(&loads).await;
        let mut left = Vec::new();
        for load in loads {
            if end != Sent::All {
                left.push(load);
                continue;
            }
            let done = match self.made.get(&load.nth) {
                Some(Ok(track)) => self.fill(*track, &load).await,
                Some(Err(why)) => Done::Refused(why.clone()),
                None => Done::Refused("Scopewright did not make its track".to_owned()),
            };
            match done {
                Done::Sent => {}
                Done::Refused(why) => queue.drop_load(&load, format!("{:?}: {why}", load.head.name)),
                Done::Busy => {
                    end = Sent::Busy;
                    left.push(load);
                }
                Done::Lost => {
                    end = Sent::Lost;
                    left.push(load);
                }
            }
        }
        left.into_iter().for_each(|load| queue.put_back(load));
        end
    }

    /// Makes the tracks of `loads` that are not there yet, as many as a call takes on one run.
    async fn make(&mut self, loads: &[Load]) -> Sent {
        let new: Vec<&Load> = loads.iter().filter(|load| !self.made.contains_key(&load.nth)).collect();
        for some in new.chunks(MADE_TRACKS_MAX) {
            let tracks = some.iter().map(|load| self.described(&load.head, load.pieces.first()));
            let asked = NewTracksOwned { tape: None, tracks: cut_list(tracks) };
            let cx = within(&self.client, MAKE_WAIT_MAX);
            let refs = match self.client.capture().create_tracks(&cx, asked).await {
                Ok(refs) => refs.iter().copied().map(Ok).collect(),
                Err(error) => match self.done(&error) {
                    Done::Lost => return Sent::Lost,
                    Done::Busy => return Sent::Busy,
                    Done::Refused(why) => vec![Err(why); some.len()],
                    Done::Sent => Vec::new(),
                },
            };
            self.made.extend(some.iter().map(|load| load.nth).zip(refs));
        }
        Sent::All
    }

    /// The track of `head` as it is made, its first samples `first`.
    fn described(&self, head: &Head, first: Option<&Piece>) -> NewTrackOwned {
        let (kind, sampled) = match (&head.holds, first) {
            (Holds::Values(kind), _) => (*kind, None),
            (Holds::Series(pace), first) => {
                let start = first.map_or(Nanos::new(0), |piece| match piece {
                    Piece::Block(block) => block.at,
                    Piece::Value(at, _) | Piece::Note(at, ..) => *at,
                });
                let period = AnyQuantityOwned::from(pace.rate.clone());
                let sampled = SampledOwned { start: self.time(start), period, channels: pace.channels.get() };
                (TrackKind::Series, Some(sampled))
            }
        };
        NewTrackOwned {
            name: cut_text(&head.name),
            kind,
            unit: cut_text(head.unit.text()),
            sampled,
        }
    }

    /// Appends `load` to `track`.
    async fn fill(&self, track: TrackRef, load: &Load) -> Done {
        let cx = within(&self.client, CALL_WAIT_MAX);
        if let Some(Piece::Block(block)) = load.pieces.first() {
            let at = (!block.follows).then(|| self.time(block.at));
            let values = cut_list(block.values.iter().copied());
            return match self.client.capture().append_samples(&cx, track, values, at).await {
                Ok(_held) => Done::Sent,
                Err(error) => self.done(&error),
            };
        }
        let items: MaxLen<Vec<MadeItemOwned>, MADE_VALUES_MAX> =
            cut_list(load.pieces.iter().filter_map(|piece| self.item(&load.head, piece)));
        match self.client.capture().append(&cx, track, items).await {
            Ok(_held) => Done::Sent,
            Err(error) => self.done(&error),
        }
    }

    /// `piece` as an item of the track of `head`; `None` for samples.
    fn item(&self, head: &Head, piece: &Piece) -> Option<MadeItemOwned> {
        let text = |text: &str| MadeValueOwned::Text(cut_text(text));
        let (at, value) = match piece {
            Piece::Value(at, Told::Number(number)) => (*at, MadeValueOwned::Quantity(head.unit.quantity(*number))),
            Piece::Value(at, Told::Text(told)) | Piece::Note(at, told, _) => (*at, text(told)),
            Piece::Block(_) => return None,
        };
        Some(MadeItemOwned { at: self.time(at), end: None, value })
    }

    /// What `error` of a call means for its values.
    fn done<E: Display>(&self, error: &CallError<E>) -> Done {
        if !self.client.is_connected() {
            return Done::Lost;
        }
        match error.kind() {
            Some(ErrorKind::Overloaded) => Done::Busy,
            _ => Done::Refused(error.to_string()),
        }
    }
}

/// The context of a call of `client` that waits at most `limit`.
fn within(client: &Client, limit: Millis<u32>) -> CallContext {
    client.cx().with_deadline(limit)
}
