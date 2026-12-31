//! The stream of the fake's analyzer: a test feeds its chunks, says which were lost and pulls the plug.

use crate::CHANNELS;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_fake_device::room;
use tokio::sync::watch;
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode, not_done};
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::stream::{Cause, Positioned, Run, Session};
use ww_api::prelude::*;
use ww_logic_analyzer::{
    Encoding, Fixed, LaError, Level, RateLimit, RawChunkOwned, RawLayout, StreamActual, StreamCapabilitiesOwned, StreamChunkOwned,
    StreamConfigOwned, TransitionsChunkOwned,
};
use ww_si::units::Item;
use ww_si::{Count, Hertz, Index, Second};

/// The session of every stream: the fake never restarts.
const SESSION: u32 = 1;

/// What the stream was fed.
#[derive(Debug, Clone)]
enum Fed {
    /// A chunk as its bytes, at a time of the device where it tells one.
    Chunk(Option<Second>, Vec<u8>),
    /// So many chunks the device lost.
    Lost(Count<Item, u64>),
    /// The device was pulled out.
    Unplugged,
}

/// The stream of an analyzer.
#[derive(Debug, Default)]
pub struct FakeStream {
    fed: watch::Sender<Vec<Fed>>,
    set: Mutex<Set>,
    /// How many read it now.
    readers: Arc<AtomicUsize>,
}

#[derive(Debug, Default)]
struct Set {
    /// The rate it sets, whatever is asked for.
    rate: Option<Hertz>,
    /// What it was last opened with.
    config: Option<StreamConfigOwned>,
}

/// A reader of the stream, counted until it is dropped.
struct Reader(Arc<AtomicUsize>);

impl Reader {
    fn new(readers: &Arc<AtomicUsize>) -> Self {
        readers.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(readers))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl FakeStream {
    fn set(&self) -> MutexGuard<'_, Set> {
        self.set.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn feed(&self, fed: Fed) {
        self.fed.send_modify(|all| {
            room(all);
            all.push(fed);
        });
    }

    /// Gives `chunk` to whoever reads the stream, its first sample taken at the device's time `t`.
    ///
    /// # Panics
    ///
    /// When the chunk does not encode.
    pub fn send(&self, chunk: &StreamChunkOwned, t: Option<Second>) {
        self.feed(Fed::Chunk(t, encode(chunk).expect("a chunk encodes")));
    }

    /// Says that so many `chunks` were lost.
    pub fn lose(&self, chunks: Count<Item, u64>) {
        self.feed(Fed::Lost(chunks));
    }

    /// Ends the stream as a device does that is pulled out.
    pub fn unplug(&self) {
        self.feed(Fed::Unplugged);
    }

    /// It sets `rate`, whatever is asked for; `None` for what is asked for.
    pub fn set_rate(&self, rate: Option<Hertz>) {
        self.set().rate = rate;
    }

    /// What it was last opened with.
    pub fn config(&self) -> Option<StreamConfigOwned> {
        self.set().config.clone()
    }

    /// Whether somebody reads it now.
    pub fn is_open(&self) -> bool {
        self.readers.load(Ordering::Acquire) > 0
    }

    /// Does `op` on the item `name` of the stream, which lies at `path`.
    pub(crate) fn serve(&self, name: &str, op: PathOp, path: &[u32]) -> Result<PathAnswer, Error> {
        match (name, &op) {
            ("stream_capabilities", PathOp::Call(_)) => encode(&capabilities()).map(PathAnswer::Bytes),
            ("data", PathOp::Open(args)) => self.open(decode(args)?),
            _ => Err(not_done(&op, path)),
        }
    }

    fn open(&self, config: StreamConfigOwned) -> Result<PathAnswer, Error> {
        if config.channels.iter().any(|channel| usize::from(channel.get()) >= CHANNELS.len()) {
            let refused: Result<StreamActual, LaError> = Err(LaError::NoSuchChannel);
            return encode(&refused).map(PathAnswer::Bytes);
        }
        let mut set = self.set();
        let actual = StreamActual {
            rate: set.rate.unwrap_or(config.rate),
            layout: RawLayout { width: Fixed::new(8) },
        };
        set.config = Some(config);
        let opened = encode(&Ok::<_, LaError>(actual))?;
        Ok(PathAnswer::Positioned { opened, items: self.items() })
    }

    /// What is fed from now on.
    fn items(&self) -> ItemStream<Positioned<Vec<u8>>> {
        let fed = self.fed.subscribe();
        let (next, pos) = {
            let before = fed.borrow();
            (before.len(), before.iter().map(units).sum::<u64>())
        };
        let start = futures_lite::stream::once(Ok(Positioned::Session(Session::new(SESSION, pos))));
        let state = (fed, next, pos, Reader::new(&self.readers));
        let items = futures_lite::stream::unfold(state, |(mut fed, next, pos, reader)| async move {
            loop {
                let entry = fed.borrow_and_update().get(next).cloned();
                if let Some(entry) = entry {
                    let after = pos + units(&entry);
                    return Some((Ok(item(entry, pos)), (fed, next + 1, after, reader)));
                }
                // also the end once the fake is gone
                fed.changed().await.ok()?;
            }
        });
        item_stream(futures_lite::StreamExt::chain(start, items))
    }
}

/// The positions `fed` takes.
fn units(fed: &Fed) -> u64 {
    match fed {
        Fed::Chunk(..) => 1,
        Fed::Lost(chunks) => chunks.get(),
        Fed::Unplugged => 0,
    }
}

/// `fed` as a counted stream gives it at the position `at`.
fn item(fed: Fed, at: u64) -> Positioned<Vec<u8>> {
    match fed {
        Fed::Chunk(t, value) => Positioned::Item { pos: at, units: 1, t, clock_epoch: None, run: Run::Live, value },
        Fed::Lost(chunks) => Positioned::Gap { run: Run::Live, at, units: chunks.get(), cause: Cause::Device },
        Fed::Unplugged => Positioned::Disconnected,
    }
}

fn capabilities() -> StreamCapabilitiesOwned {
    let limit = |channels, mega: u32| RateLimit { channels: Count::new(channels), max_rate: Hertz::mega(mega) };
    StreamCapabilitiesOwned {
        raw_rates: MaxLen::new(vec![limit(4, 50), limit(8, 25)]).expect("few limits"),
        transitions_rate: Some(Hertz::mega(100_u32)),
    }
}

/// The chunks a device makes of `signal`, a word for each sample whose bit `n` is the level of channel `n`: as many samples
/// in each as `per_chunk` says, the first with the index `first`, which wraps. Transitions come for each channel by itself.
///
/// # Panics
///
/// When a chunk is longer than the stream carries, or of an encoding of a newer version.
pub fn stream_chunks(encoding: Encoding, channels: u8, (first, signal): (u32, &[u32]), per_chunk: usize) -> Vec<StreamChunkOwned> {
    let mut all = Vec::new();
    for (nth, words) in signal.chunks(per_chunk).enumerate() {
        let from = first.wrapping_add((nth * per_chunk) as u32);
        match encoding {
            Encoding::Raw => all.push(StreamChunkOwned::Raw(RawChunkOwned {
                first: Index::new(from),
                samples: Count::new(words.len() as u32),
                data: MaxLen::new(words.iter().map(|word| *word as u8).collect()).expect("a chunk the stream carries"),
            })),
            Encoding::Transitions => all.extend((0..channels).map(|channel| transitions(channel, from, words))),
            _ => unreachable!("an encoding of a newer version, which this fake has to learn first"),
        }
    }
    all
}

fn transitions(channel: u8, from: u32, words: &[u32]) -> StreamChunkOwned {
    let level = |word: u32| (word >> channel) & 1 == 1;
    let toggles = words
        .iter()
        .zip(words.iter().skip(1))
        .zip(1_u32..)
        .filter(|((before, now), _)| level(**before) != level(**now));
    StreamChunkOwned::Transitions(TransitionsChunkOwned {
        channel: Index::new(channel),
        level: if words.first().is_some_and(|word| level(*word)) {
            Level::High
        } else {
            Level::Low
        },
        from: Index::new(from),
        scanned_to: Index::new(from.wrapping_add(words.len() as u32)),
        edges: toggles.map(|(_, after)| Index::new(from.wrapping_add(after))).collect(),
    })
}
