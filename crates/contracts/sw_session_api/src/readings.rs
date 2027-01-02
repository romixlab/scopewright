//! What an input is (REC-17) and its level without a recording (REC-16), as `session.inputs` tells them.
//!
//! An input is a source that gives samples, values or items: a sound card's input, a channel of an ADC, a power
//! channel, a bus. A property or a state of a device is a source without an [InputInfo].

#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use sw_api_types::{SessionSpan, SessionTime, SourceRef};
use ww_api::prelude::*;
#[cfg(feature = "std")]
use ww_si::AnyQuantityOwned;
use ww_si::exact_units::prefix::Milli;
use ww_si::exact_units::units::Hertz;
use ww_si::units::{Bit, Byte, Event, Item, Sample};
use ww_si::{AnyQuantity, Count, Fixed, Millis, Nanos};

use crate::SOURCE_NAME_MAX;
use sw_analyses_api::Db;

/// Most sources one stream of readings follows.
pub const READINGS_SOURCES_MAX: usize = 64;
/// Most channels one reading tells.
pub const READING_CHANNELS_MAX: usize = 256;
/// Most rates and bits an input lists.
pub const INPUT_CHOICES_MAX: usize = 64;
/// Most programs an input lists as its users.
pub const INPUT_USERS_MAX: usize = 8;
/// Longest reason an input tells, in bytes.
pub const INPUT_WHY_MAX: usize = 256;
/// Shortest time between two readings of a stream, and the shortest time one reading is taken over.
pub const READING_MIN: Millis<u32> = Millis::new(10);
/// Longest time between two readings of a stream, and the longest time one reading is taken over.
pub const READING_MAX: Millis<u32> = Millis::new(60_000);

/// Samples a second, to a thousandth of a hertz: an ADC's rate need not be whole.
pub type InputRate = Fixed<Hertz, Milli, u64>;

/// Where an input stands now.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum InputState {
    /// Its device is not connected.
    Absent,
    /// It is there and nothing reads it.
    Closed,
    /// It is read for its level alone.
    Listening,
    /// It records.
    Recording,
    /// Another program uses it: [InputInfo::users].
    Held,
    /// It recorded as its device went, and goes on when the device is back.
    Waiting,
}

/// The scale an input's values stand on.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum InputScale<'i> {
    /// Decibels below full scale; 0 dB is the loudest.
    FullScale,
    /// A quantity between two ends, both in its unit.
    Range {
        /// The lowest value the input measures.
        low: AnyQuantity<'i>,
        /// The highest value the input measures.
        high: AnyQuantity<'i>,
    },
    /// A quantity whose ends the device does not tell.
    Open,
    /// Items a second: a bus, a log.
    Items,
}

/// How long the blocks are in which an input delivers its samples.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum InputBlock {
    /// As the device likes it.
    Default,
    /// The shortest the device takes.
    Shortest,
    /// This long.
    Asked {
        /// The block's length.
        length: Nanos<u64>,
    },
}

/// What an input records at.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct InputFormat {
    /// Samples a second.
    pub rate: InputRate,
    /// Bits of a sample that carry the signal; `None` for an input without a choice of them.
    pub bits: Option<Count<Bit, u8>>,
    /// The blocks the samples come in.
    pub block: InputBlock,
}

/// A rate and bits an input lists.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct InputChoice<'i> {
    /// Samples a second.
    pub rate: InputRate,
    /// Bits of a sample that carry the signal; `None` for an input without a choice of them.
    pub bits: Option<Count<Bit, u8>>,
    /// Why it cannot be chosen now; `None` when it can.
    pub refused: Option<MaxLen<&'i str, INPUT_WHY_MAX>>,
}

/// Another program that uses an input.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct InputUser<'i> {
    /// The program's name; `None` when the system does not tell it.
    pub name: Option<MaxLen<&'i str, SOURCE_NAME_MAX>>,
    /// The sound server that holds the input for it; `None` for a program that holds it itself.
    pub through: Option<MaxLen<&'i str, SOURCE_NAME_MAX>>,
}

/// What happens when the device of an input that records is unplugged and comes back.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum WhenBack {
    /// The recording goes on by itself, on the same tracks.
    Resume,
    /// It waits for a call of `capture.record`.
    Wait,
}

/// An input's recording that runs, or its last one.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct InputRecording {
    /// Its number among the input's recordings of the project, from 1.
    pub number: Count<Item, u32>,
    /// When it started.
    pub since: SessionTime,
    /// How long it is.
    pub length: SessionSpan,
    /// The bytes it takes in the project.
    pub stored: Count<Byte, u64>,
    /// The gaps in it.
    pub gaps: Count<Event, u32>,
    /// The time the gaps lost.
    pub lost: SessionSpan,
    /// Where the last gap starts; `None` without one.
    pub last_gap: Option<SessionTime>,
    /// Whether it went on with new tracks after its device was away: the device that came back is another one, or its
    /// rate, channels or bits differ.
    pub is_split: bool,
}

/// What an input tells beside its row in `session.sources.list`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct InputInfo<'i> {
    /// The source it is.
    pub source: SourceRef<'i>,
    /// Where it stands now.
    pub state: InputState,
    /// The other programs that use it.
    pub users: MaxLen<RefVec<'i, InputUser<'i>>, INPUT_USERS_MAX>,
    /// The scale of its values.
    pub scale: InputScale<'i>,
    /// What its next recording records at; `None` for an input that has no rate, such as a bus.
    pub format: Option<InputFormat>,
    /// The rates and bits it offers; empty for an input without a choice.
    pub choices: MaxLen<RefVec<'i, InputChoice<'i>>, INPUT_CHOICES_MAX>,
    /// The bytes a second of recording takes; `None` where it depends on the traffic.
    pub second: Option<Count<Byte, u64>>,
    /// What happens when its device is unplugged and comes back.
    pub when_back: WhenBack,
    /// Its recording that runs, or its last one in the project.
    pub recording: Option<InputRecording>,
    /// Whether it is listened to only once a person or an agent asks: a sound card, so that nobody is heard unasked
    /// (REC-13). `false` for the input of a dongle.
    pub listens_when_asked: bool,
    /// How its next recording uses it.
    pub mode: InputMode,
    /// How the system shares a sound card among programs; `None` where it does not, and for every other input.
    pub sharing: Option<InputSharing<'i>>,
    /// Whether it tells its rates and bits only once it is asked for them, because that opens a sound card alone for a
    /// moment: `choices` is empty until then.
    pub asks_rates: bool,
    /// The rate and bits it was asked for that its device does not offer any more: `format` is used in their place.
    /// `None` while it is used as asked, and once `set_format` chose another, also the one in use (REC-22).
    pub missed: Option<InputFormat>,
    /// Why its recording did not go on though its device came back (TL-4); `None` while it records, waits for its
    /// device, or does not record.
    pub stuck: Option<InputStuck<'i>>,
}

/// A recording that waits though its device is there: the stream did not open again.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct InputStuck<'i> {
    /// When the last try failed.
    pub at: SessionTime,
    /// What did not open and why, in words.
    pub why: MaxLen<&'i str, INPUT_WHY_MAX>,
    /// Whether it is tried again now.
    pub is_trying: bool,
}

/// How a recording uses its input.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum InputMode {
    /// Alone: the samples are kept exactly as the device gives them, and no other program has it meanwhile.
    Exclusive,
    /// Together with other programs, through the system: it may resample and change the gain, so the samples are not
    /// exact. The rate is the system's.
    Shared,
}

/// A sound card as the system shares it among programs.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct InputSharing<'i> {
    /// What shares it, as it names itself.
    pub engine: MaxLen<&'i str, SOURCE_NAME_MAX>,
    /// The rate it runs the card at.
    pub rate: InputRate,
    /// The gain the system's sound settings apply to what programs hear of it; `None` while it is not told.
    pub gain: Option<Db>,
    /// Whether the system's sound settings mute it: programs that share it hear silence. An exclusive recording is not
    /// changed by that.
    pub is_muted: bool,
    /// Whether its device changes how it plays while it is listened to, as a Bluetooth headset that goes to its call
    /// profile.
    pub switches_profile: bool,
    /// Whether it can only be shared: an input of the system without a card a program could have alone.
    pub is_only: bool,
}

/// What one channel gave over a reading's time.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum ChannelReading<'i> {
    /// Sound, below full scale. A level is `None` when every sample was zero.
    Level {
        /// The highest peak.
        peak: Option<Db>,
        /// The average: the root of the mean square.
        average: Option<Db>,
        /// The highest peak of the last seconds, as long as the source holds it.
        held: Option<Db>,
        /// The samples at full scale.
        over: Count<Sample, u64>,
    },
    /// A quantity, every value in its unit.
    Value {
        /// The lowest value.
        lowest: AnyQuantity<'i>,
        /// The highest value.
        highest: AnyQuantity<'i>,
        /// The average.
        average: AnyQuantity<'i>,
        /// The highest value of the last seconds, as long as the source holds it.
        held: AnyQuantity<'i>,
        /// The samples at an end of the scale.
        over: Count<Sample, u64>,
    },
    /// Items that came: frames of a bus, lines of a log.
    Items {
        /// How many came in the reading's time.
        items: Count<Item, u64>,
    },
}

/// What an input gave since its reading before this one. A reader that clears held peaks or counts of samples over
/// range clears what it summed itself: nothing here is shared with another reader.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct SourceReading<'i> {
    /// The input.
    pub source: SourceRef<'i>,
    /// Where it stands: a reading of an input that is held, waits or is not connected has no channels.
    pub state: InputState,
    /// The end of the time it was read over.
    pub at: SessionTime,
    /// The time it was read over.
    pub over: SessionSpan,
    /// Its channels, in the source's order.
    pub channels: MaxLen<RefVec<'i, ChannelReading<'i>>, READING_CHANNELS_MAX>,
    /// Its recording that runs; `None` while it does not record.
    pub recording: Option<InputRecording>,
}
