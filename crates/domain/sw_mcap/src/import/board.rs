//! The topics of a file and their tracks.

use super::can::{Frames, is_frame};
use super::items::{Lane, count};
use super::log::{Log, levels};
use super::topic::{Field, Kind, Shared, Values};
use super::track::{What, bus_name, unique};
use crate::container::{Message, Reader};
use crate::decode::{Decoder, Fault};
use eventfull_reader_module::EventItems;
use eventfull_reader_module::tables::name;
use std::collections::{BTreeMap, BTreeSet};
use ww_si::units::Item;
use ww_si::{Count, Nanos};
use ww_tape::TrackNum;

/// What a topic holds.
#[derive(Debug)]
pub(super) enum Holds {
    Values(Values),
    Log(Log),
    Frames(Frames),
    /// It is not read, for this reason.
    Nothing(String),
}

/// A topic, or one of several with its name whose messages are of other types.
#[derive(Debug)]
pub(super) struct Topic {
    pub(super) name: String,
    decoder: Option<Decoder>,
    pub(super) holds: Holds,
    /// Its messages that do not read, and why the first of them does not.
    pub(super) broken: Option<(Count<Item, u64>, Fault)>,
    /// How many messages it has.
    pub(super) messages: Count<Item, u64>,
}

impl Topic {
    /// Its tracks, each with what its items are.
    pub(super) fn lanes(&self) -> Vec<(&Lane, What)> {
        match &self.holds {
            Holds::Values(values) => {
                let tracks = values.fields.values().filter_map(|field| match field {
                    Field::Track(lane, Kind::Quantity(_)) => Some((lane, What::Quantity)),
                    Field::Track(lane, Kind::Number) => Some((lane, What::Number)),
                    Field::Track(lane, Kind::State(_)) => Some((lane, What::State)),
                    Field::Left(_) | Field::Moment => None,
                });
                tracks.collect()
            }
            Holds::Log(log) => vec![(&log.lane, What::Line)],
            Holds::Frames(frames) => vec![(&frames.lane, What::Frame)],
            Holds::Nothing(_) => vec![],
        }
    }

    fn lanes_mut(&mut self) -> Vec<&mut Lane> {
        match &mut self.holds {
            Holds::Values(values) => {
                let tracks = values.fields.values_mut().filter_map(|field| match field {
                    Field::Track(lane, _) => Some(lane),
                    Field::Left(_) | Field::Moment => None,
                });
                tracks.collect()
            }
            Holds::Log(log) => vec![&mut log.lane],
            Holds::Frames(frames) => vec![&mut frames.lane],
            Holds::Nothing(_) => vec![],
        }
    }
}

/// Counts a message in `broken` that did not read.
fn note(broken: &mut Option<(Count<Item, u64>, Fault)>, read: Result<(), Fault>) {
    if let Err(why) = read {
        count(&mut broken.get_or_insert((Count::new(0), why)).0);
    }
}

/// The topics and tracks of a file.
#[derive(Debug, Default)]
pub(super) struct Board {
    pub(super) topics: Vec<Topic>,
    /// The place of the topic of each channel.
    channels: BTreeMap<u16, usize>,
    /// The places of the topics by their name, the encoding of their messages and the number of their schema.
    known: BTreeMap<(String, String, u16), usize>,
    names: BTreeSet<String>,
    pub(super) shared: Shared,
    /// The time of the first message and that of the last.
    pub(super) span: Option<(Nanos<u64>, Nanos<u64>)>,
    /// Messages of channels that the file does not define.
    pub(super) homeless: Count<Item, u64>,
    /// The bytes of the messages whose items wait.
    waiting: usize,
}

impl Board {
    /// Notes the topic of `message`, which is of `file`, and the tracks it needs.
    pub(super) fn find(&mut self, message: &Message<'_>, file: &Reader) {
        let Some(place) = self.topic(message.channel, file) else {
            return count(&mut self.homeless);
        };
        let Some(topic) = self.topics.get_mut(place) else { return };
        count(&mut topic.messages);
        let Topic { decoder: Some(decoder), holds, broken, .. } = topic else {
            return;
        };
        self.span = Some(
            self.span
                .map_or((message.at, message.at), |(first, last)| (first.min(message.at), last.max(message.at))),
        );
        if let Holds::Values(values) = holds {
            note(broken, values.find(decoder, message.data, &mut self.shared));
        }
    }

    /// The place of the topic of `channel`, which is made where it is new.
    fn topic(&mut self, channel: u16, file: &Reader) -> Option<usize> {
        if let Some(place) = self.channels.get(&channel) {
            return Some(*place);
        }
        let def = file.channels().get(&channel)?;
        let key = (def.topic.clone(), def.encoding.clone(), def.schema);
        let place = match self.known.get(&key).copied() {
            // two nodes that write to one topic have a channel each
            Some(place) => place,
            None => {
                let topic = self.begin(channel, file)?;
                self.topics.push(topic);
                self.known.insert(key, self.topics.len() - 1);
                self.topics.len() - 1
            }
        };
        self.channels.insert(channel, place);
        Some(place)
    }

    /// The topic of `channel`.
    fn begin(&mut self, channel: u16, file: &Reader) -> Option<Topic> {
        let def = file.channels().get(&channel)?;
        let schema = file.schemas().get(&def.schema);
        let said = name(def.topic.trim().trim_start_matches('/'));
        let said = if said.is_empty() { format!("channel {channel}") } else { said };
        let topic = unique(&said, &mut self.names);
        let type_name = schema.map_or("", |schema| schema.name.as_str());
        let (decoder, holds) = match Decoder::of(schema, &def.encoding) {
            Ok(decoder) => {
                // the bytes of a frame are a list of numbers in JSON, which stay values
                let type_name = if is_frame(type_name) && matches!(decoder, Decoder::Json) {
                    ""
                } else {
                    type_name
                };
                (Some(decoder), self.holds(&topic, (type_name, &def.metadata)))
            }
            Err(why) => (None, Holds::Nothing(why)),
        };
        Some(Topic {
            name: topic,
            decoder,
            holds,
            broken: None,
            messages: Count::new(0),
        })
    }

    /// What the topic `name` holds, whose messages are of the type `type_name`.
    fn holds(&mut self, name: &str, (type_name, metadata): (&str, &BTreeMap<String, String>)) -> Holds {
        let levels = levels(type_name);
        if levels.is_none() && !is_frame(type_name) {
            return Holds::Values(Values::new(name.to_owned(), metadata.clone()));
        }
        if !self.shared.has_room() {
            return Holds::Nothing("the file has more tracks than there may be".to_owned());
        }
        match levels {
            Some(levels) => Holds::Log(Log { lane: Lane::new(unique(name, &mut self.shared.labels)), levels }),
            // the label of a bus is its name, which its track has as a dimension
            None => Holds::Frames(Frames::new(Lane::new(unique(&bus_name(name), &mut self.shared.labels)))),
        }
    }

    /// Whether there is no track.
    pub(super) fn is_empty(&self) -> bool {
        self.topics.iter().all(|topic| topic.lanes().is_empty())
    }

    /// Numbers the tracks from 1, topic by topic, and forgets what did not read: the writing counts it again.
    pub(super) fn number(&mut self) {
        for topic in &mut self.topics {
            topic.broken = None;
        }
        for (number, lane) in (1..).zip(self.topics.iter_mut().flat_map(Topic::lanes_mut)) {
            lane.number = TrackNum::new(number);
        }
    }

    /// Writes `message` on its tracks.
    pub(super) fn put(&mut self, message: &Message<'_>) {
        let origin = self.span.map_or(0, |(first, _)| first.get());
        let topic = self.channels.get(&message.channel).and_then(|place| self.topics.get_mut(*place));
        let Some(Topic { decoder: Some(decoder), holds, broken, .. }) = topic else {
            return;
        };
        // a time past the end of the clock stands there
        let at = Nanos::new(i64::try_from(message.at.get().saturating_sub(origin)).unwrap_or(i64::MAX));
        let (part, counts) = ((at, message.data), &mut self.shared.counts);
        let read = match holds {
            Holds::Values(values) => values.put(decoder, part, counts),
            Holds::Log(log) => log.put(decoder, part, counts),
            Holds::Frames(frames) => frames.put(decoder, part, counts),
            Holds::Nothing(_) => Ok(()),
        };
        note(broken, read);
        self.waiting += message.data.len();
    }

    /// Ends the states that last still, where the file does.
    pub(super) fn close(&mut self) {
        let Some((first, last)) = self.span else { return };
        let end = Nanos::new(i64::try_from(last.get() - first.get()).unwrap_or(i64::MAX));
        for lane in self.topics.iter_mut().flat_map(Topic::lanes_mut) {
            lane.close(end);
        }
    }

    pub(super) fn waiting(&self) -> usize {
        self.waiting
    }

    /// Takes the items of each track that has at least `bytes_min` of them.
    // spirit-level: allow(exact-units-plain-number) the length of a buffer, compared with that of others
    pub(super) fn take(&mut self, bytes_min: usize) -> Vec<(TrackNum, EventItems)> {
        let lanes = self.topics.iter_mut().flat_map(Topic::lanes_mut);
        let due = lanes.filter(|lane| lane.waiting() >= bytes_min).map(|lane| (lane.number, lane.take())).collect();
        self.waiting = 0;
        due
    }
}
