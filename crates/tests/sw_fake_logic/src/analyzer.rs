//! The logic analyzer of the fake: a signal a test made, captured as a device does it.

use std::sync::{Mutex, MutexGuard, PoisonError};
use wire_weaver::by_path::{PathAnswer, PathOp, decode, encode, not_done};
use wire_weaver::call::Error;
use ww_api::prelude::*;
use ww_api::ww_error::{DetailOwned, RawCommonErrorOwned};
use ww_logic_analyzer::{
    CaptureActual, CaptureConfigOwned, CaptureStatus, ChannelCondition, ChannelInfoOwned, Condition, Encoding, Fixed, LaCapabilitiesOwned,
    LaError, Level, MAX_EDGES, MAX_READ_LEN, RateLimit, RawChunkOwned, RawLayout, SampleRange, TransitionsChunkOwned, TriggerCapabilities,
    TriggerOwned, TriggerStageOwned,
};
use ww_si::units::{Channel, Sample};
use ww_si::{Bytes, Count, Hertz, Index, Second};

/// The channels of the analyzer, by name.
pub const CHANNELS: [&str; 8] = ["CS", "SCK", "MOSI", "MISO", "D4", "D5", "D6", "D7"];
/// The bytes it keeps a capture in, one for each sample.
const MEMORY: Bytes<u32> = Bytes::new(1 << 20);

/// The arguments of `read_transitions`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct TransitionsArgsOwned {
    channel: Index<Channel, u8>,
    from: Index<Sample, u32>,
}

/// How an analyzer garbles what it reads out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Garble {
    /// A chunk without a sample, again and again.
    Empty,
    /// A chunk of other samples than those asked for.
    Elsewhere,
    /// Fewer bytes than the samples take.
    Short,
}

/// The analyzer.
#[derive(Debug, Default)]
pub struct FakeAnalyzer {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// The levels of the pins, a word for each sample, bit `n` that of pin `n`.
    signal: Vec<u32>,
    /// The device's time of the first sample of the signal.
    begins: Option<Second>,
    /// The rate it sets, whatever is asked for.
    rate: Option<Hertz>,
    /// Whether it gives transitions alone.
    gives_transitions: bool,
    /// Whether its trigger does not come yet.
    is_held: bool,
    garble: Option<Garble>,
    /// The capture under way or done.
    capture: Option<Captured>,
    aborts: usize,
}

/// A capture, as the memory holds it.
#[derive(Debug, Clone)]
struct Captured {
    /// The levels of the captured channels, a byte for each sample.
    samples: Vec<u8>,
    channels: usize,
    t_first: Second,
    trigger_at: Option<Index<Sample, u32>>,
}

impl FakeAnalyzer {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pins have the levels `signal` from the device's time `begins` on: a word for each sample at whatever rate a
    /// capture sets, bit `n` that of pin `n`. After its end the last levels stay.
    pub fn set_signal(&self, begins: Second, signal: Vec<u32>) {
        let mut state = self.state();
        state.signal = signal;
        state.begins = Some(begins);
    }

    /// It sets `rate`, whatever is asked for; `None` for what is asked for.
    pub fn set_rate(&self, rate: Option<Hertz>) {
        self.state().rate = rate;
    }

    /// Whether it stores and gives transitions alone, no raw words.
    pub fn set_transitions(&self, gives_transitions: bool) {
        self.state().gives_transitions = gives_transitions;
    }

    /// Whether a capture waits: its trigger comes once this is false.
    pub fn hold(&self, is_held: bool) {
        self.state().is_held = is_held;
    }

    /// Garbles what is read out.
    pub fn garble(&self, garble: Option<Garble>) {
        self.state().garble = garble;
    }

    /// How often a capture was aborted.
    pub fn aborts(&self) -> usize {
        self.state().aborts
    }

    /// Whether it holds a capture, armed or done.
    pub fn is_armed(&self) -> bool {
        self.state().capture.is_some()
    }

    /// Does `op` on the item `name` of the analyzer, which lies at `path`.
    pub(crate) fn serve(&self, name: &str, op: PathOp, path: &[u32]) -> Result<PathAnswer, Error> {
        let mut state = self.state();
        let PathOp::Call(args) = &op else { return Err(not_done(&op, path)) };
        let bytes = match name {
            "capabilities" => encode(&capabilities(state.gives_transitions)),
            "capture" => encode(&state.capture(&decode(args)?)?),
            "status" => encode(&state.status()),
            "read_raw" | "read_transitions" => state.read_out(name, args),
            "abort" => {
                state.capture = None;
                state.aborts += 1;
                Ok(Vec::new())
            }
            _ => Err(not_done(&op, path)),
        };
        bytes.map(PathAnswer::Bytes)
    }
}

fn capabilities(gives_transitions: bool) -> LaCapabilitiesOwned {
    let channel = |(name, pin): (&&str, u8)| ChannelInfoOwned {
        name: MaxLen::new((*name).to_owned()).expect("a short name"),
        gpio_pin: Some(Index::new(pin)),
        threshold: None,
    };
    let limit = |channels, mega: u32| RateLimit { channels: Count::new(channels), max_rate: Hertz::mega(mega) };
    LaCapabilitiesOwned {
        channels: MaxLen::new(CHANNELS.iter().zip(0..).map(channel).collect()).expect("few channels"),
        rates: MaxLen::new(vec![limit(4, 100), limit(8, 50)]).expect("few limits"),
        memory: MEMORY,
        storage: if gives_transitions { Encoding::Transitions } else { Encoding::Raw },
        raw: !gives_transitions,
        transitions: true,
        trigger: TriggerCapabilities {
            max_stages: Count::new(1),
            max_conditions: Count::new(4),
            edges: true,
            uart_byte: false,
            i2c_address: false,
            spi_first_byte: false,
            external: false,
            trigger_out: false,
        },
    }
}

fn refused(arg: u8, reason: &str) -> Error {
    Error::common(RawCommonErrorOwned::InvalidArgument { arg: Index::new(arg), reason: DetailOwned::text(reason) })
}

impl State {
    /// The answer of the method `name` that reads samples.
    fn read_out(&self, name: &str, args: &[u8]) -> Result<Vec<u8>, Error> {
        if name == "read_raw" {
            return encode(&Ok::<_, LaError>(self.read_raw(decode(args)?)?));
        }
        let args: TransitionsArgsOwned = decode(args)?;
        encode(&Ok::<_, LaError>(self.read_transitions(args.channel, args.from)?))
    }

    /// The levels of the pins at sample `at` of the signal.
    fn pins(&self, at: usize) -> u32 {
        self.signal.get(at).or(self.signal.last()).copied().unwrap_or(0)
    }

    /// The first sample of the signal from `from` on where `conditions` hold for the pins `channels`.
    fn find(&self, conditions: &[ChannelCondition], channels: &[Index<Channel, u8>], from: usize) -> Option<usize> {
        let level = |at: usize, place: Index<Channel, u8>| {
            let pin = channels.get(usize::from(place.get())).map_or(u32::MAX, |pin| u32::from(pin.get()));
            self.pins(at).checked_shr(pin).unwrap_or(0) & 1 == 1
        };
        let holds = |at: usize, condition: &ChannelCondition| {
            let (before, now) = (level(at - 1, condition.channel), level(at, condition.channel));
            match condition.when {
                Condition::Low => !now,
                Condition::High => now,
                Condition::Rising => now && !before,
                Condition::Falling => !now && before,
                Condition::AnyEdge => now != before,
                _ => false,
            }
        };
        (from.max(1)..self.signal.len()).find(|at| conditions.iter().all(|condition| holds(*at, condition)))
    }

    fn capture(&mut self, config: &CaptureConfigOwned) -> Result<Result<CaptureActual, LaError>, Error> {
        if config.channels.iter().any(|channel| usize::from(channel.get()) >= CHANNELS.len()) {
            return Ok(Err(LaError::NoSuchChannel));
        }
        if config.samples.get() == 0 || config.samples.get() > MEMORY.get() {
            return Err(refused(0, "the memory holds 1 to 1048576 samples"));
        }
        let before = config.pre_trigger.get() as usize;
        let triggered = match &config.trigger {
            TriggerOwned::Now => None,
            TriggerOwned::Stages(stages) => {
                let Some(TriggerStageOwned::Pattern(conditions)) = stages.first() else {
                    return Err(Error::common(RawCommonErrorOwned::Unsupported));
                };
                let found = self.find(conditions, &config.channels, before);
                Some(found.ok_or_else(|| refused(0, "the signal of this fake never triggers"))?)
            }
            _ => return Err(Error::common(RawCommonErrorOwned::Unsupported)),
        };
        let first = triggered.map_or(0, |at| at - before);
        let rate = self.rate.unwrap_or(config.rate);
        let bit = |word: u32, (place, channel): (usize, &Index<Channel, u8>)| ((word >> channel.get()) & 1) << place;
        let word = |at: usize| config.channels.iter().enumerate().fold(0, |all, channel| all | bit(self.pins(at), channel));
        let samples = (first..first + config.samples.get() as usize).map(|at| word(at) as u8).collect();
        let after = first as f64 / rate.to_f64();
        let begins = self.begins.map_or(0.0, |begins| begins.to_f64());
        self.capture = Some(Captured {
            samples,
            channels: config.channels.len(),
            // in nanoseconds, as the clock of a device counts
            t_first: Second::nano(((begins + after) * 1e9).round() as u64),
            trigger_at: triggered.map(|_| Index::new(config.pre_trigger.get())),
        });
        Ok(Ok(CaptureActual {
            rate,
            samples: config.samples,
            layout: RawLayout { width: Fixed::new(8) },
        }))
    }

    fn status(&self) -> CaptureStatus {
        match &self.capture {
            None => CaptureStatus::Idle,
            Some(_) if self.is_held => CaptureStatus::Armed,
            Some(capture) => CaptureStatus::Done {
                t_first: capture.t_first,
                trigger_at: capture.trigger_at,
                samples: Count::new(capture.samples.len() as u32),
            },
        }
    }

    /// The finished capture.
    fn done(&self) -> Result<&Captured, Error> {
        let capture = self.capture.as_ref().filter(|_| !self.is_held);
        capture.ok_or_else(|| Error::common(RawCommonErrorOwned::WrongState { reason: DetailOwned::text("no finished capture") }))
    }

    fn read_raw(&self, range: SampleRange) -> Result<RawChunkOwned, Error> {
        let capture = self.done()?;
        let first = range.first.get() as usize;
        let count = (range.count.get() as usize).min(usize::from(MAX_READ_LEN.get()));
        let data: Vec<u8> = capture.samples.iter().skip(first).take(count).copied().collect();
        if data.is_empty() {
            return Err(refused(0, "outside the capture"));
        }
        let samples = Count::new(data.len() as u32);
        let chunk = |first, samples, data| RawChunkOwned {
            first,
            samples,
            data: MaxLen::new(data).expect("as much as is read"),
        };
        Ok(match self.garble {
            None => chunk(range.first, samples, data),
            Some(Garble::Empty) => chunk(range.first, Count::new(0), Vec::new()),
            Some(Garble::Elsewhere) => chunk(Index::new(range.first.get() + 1), samples, data),
            Some(Garble::Short) => chunk(range.first, samples, data.get(1..).unwrap_or_default().to_vec()),
        })
    }

    fn read_transitions(&self, channel: Index<Channel, u8>, from: Index<Sample, u32>) -> Result<TransitionsChunkOwned, Error> {
        let capture = self.done()?;
        let (bit, first) = (channel.get(), from.get() as usize);
        if usize::from(bit) >= capture.channels || first >= capture.samples.len() {
            return Err(refused(1, "outside the capture"));
        }
        let level = |at: usize| (capture.samples[at] >> bit) & 1 == 1;
        let mut edges = (first + 1..capture.samples.len()).filter(|at| level(*at) != level(at - 1));
        let taken: Vec<_> = edges.by_ref().take(MAX_EDGES).map(|at| Index::new(at as u32)).collect();
        let scanned_to = edges.next().unwrap_or(capture.samples.len());
        Ok(TransitionsChunkOwned {
            channel,
            level: if level(first) { Level::High } else { Level::Low },
            from,
            scanned_to: if self.garble.is_some() {
                from
            } else {
                Index::new(scanned_to as u32)
            },
            edges: taken.into(),
        })
    }
}
