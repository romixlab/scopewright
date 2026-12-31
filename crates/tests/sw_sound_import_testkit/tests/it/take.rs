//! A sound card's take read as sound while it still records: behind the newest sample it is what the card gave, a gap
//! is silence, and tracks of single channels play together, each on its side (TL-376, FILE-19).

use eventfull_audio_in::{
    AudioInput as _, CaptureStream as _, Captured, Container, FakeEndpoint, FakeInput, FakeStep, FakeStream, Format, Period, SourceOwned,
    UMC202HD_ID,
};
use eventfull_audio_record::{Recorder, RecorderOptions, Route, Spread};
use eventfull_sound::{SoundRead, SoundShape, SoundStream};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::BTreeSet;
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;
use sw_capture::Captures;
use sw_sound::{LaneSound, TimelineMix, TrackSound};

const RATE: u32 = 192_000;
/// What the card delivers: 24 bits in 32, two channels.
const FORMAT: Format = Format::int(RATE, 2, Container::bounded(32), 24).with_mask(0x3);
const CHANNELS: usize = 2;
/// Frames in a block of the card: 10 ms.
const BLOCK_FRAMES: usize = 1_920;
const BLOCK_NS: i64 = 10_000_000;
/// Where the take's first sample stands on the session's clock.
const START: Tick = Tick(3_000_000_000);
/// Frames the card skips in the test of a gap.
const LOST: u32 = 960;

/// The card's shape.
fn shape() -> SoundShape {
    SoundShape {
        rate: NonZeroU32::new(RATE).expect("not 0"),
        channels: NonZeroU16::new(2).expect("not 0"),
    }
}

/// A take recorded block by block, as the test says.
struct Take {
    captures: Captures,
    stream: FakeStream,
    recorder: Option<Recorder>,
    /// Every value the card gave, each at its place on the device's clock; 0 where the card gave none.
    given: Vec<f32>,
}

impl Take {
    /// A take of `card` just begun, shown from [START] on, its channels put on tracks as `spread` says.
    fn begin(card: FakeEndpoint, spread: Spread) -> Self {
        let captures = Captures::in_memory(sw_session_clock::SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
        let input = FakeInput::new(card);
        let mut stream = input.open(UMC202HD_ID, FORMAT, Period::Default).expect("opens");
        let listed = input.endpoints().expect("lists").remove(0);
        let source = SourceOwned::new(stream.info().clone(), listed, input.state(UMC202HD_ID).expect("a state"), "");
        let mut options = RecorderOptions::new(captures.run_options(1), 1);
        options.route = Route { spread, off: Vec::new() };
        let recorder = Recorder::begin(captures.store(), &source, options).expect("begins");
        let clock = recorder.clock().key();
        captures.place_file(clock, START).expect("placed");
        captures.show_open(recorder.run(), &recorder.tracks().all(), (clock, Tick(0))).expect("shown");
        stream.start().expect("starts");
        Self { captures, stream, recorder: Some(recorder), given: Vec::new() }
    }

    /// Records the card's next `blocks` blocks.
    fn record(&mut self, blocks: usize) {
        let recorder = self.recorder.as_mut().expect("it records");
        let mut taken = 0;
        while taken < blocks {
            let Some(captured) = self.stream.next(Duration::ZERO).expect("the card runs") else {
                continue;
            };
            if let Captured::Block(block) = &captured {
                let at = usize::try_from(block.position.get()).expect("small") * CHANNELS;
                self.given.resize(at, 0.0);
                let words = block.samples.as_slice().chunks_exact(4);
                self.given.extend(words.map(|word| value(i32::from_le_bytes(word.try_into().expect("4 bytes")))));
                taken += 1;
            }
            recorder.take(&captured).expect("recorded");
        }
    }

    /// Ends the take.
    fn end(&mut self) {
        self.recorder.take().expect("it records").finish().expect("closed");
    }

    /// The tick on the session's clock of the end of block `block`.
    fn after(block: i64) -> Tick {
        Tick(START.0 + block * BLOCK_NS)
    }

    fn lane(&self) -> LaneSound {
        LaneSound::at(&self.captures, Tick(START.0 + 1)).expect("a read").expect("the take has a lane")
    }
}

/// A sample of 24 bits at the top of 32, at full scale 1.
fn value(sample: i32) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "24 bits fit a float")]
    let value = (sample >> 8) as f32 / 8_388_608.0;
    value
}

/// The next `frames` frames of `stream`; fewer only where it ends.
fn read(stream: &mut impl SoundStream<Error = sw_sound::SoundError>, frames: usize) -> Vec<f32> {
    let mut out = vec![1.0; frames * CHANNELS];
    let mut got = 0;
    while got < out.len() {
        let values = stream.read(out.get_mut(got..).expect("got fits")).expect("a read");
        if values == 0 {
            break;
        }
        got += values;
    }
    out.truncate(got);
    out
}

/// Whether both hold the same samples.
#[track_caller]
fn assert_same(read: &[f32], given: &[f32], what: &str) {
    assert_eq!(read.len(), given.len(), "{what}: as many values");
    let wrong = read.iter().zip(given).position(|(read, given)| (read - given).abs() > f32::EPSILON);
    assert_eq!(wrong, None, "{what}: the first value that differs");
}

/// One stream reads on into what is recorded after it was opened, and ends at the take's last sample.
#[test]
fn a_stream_of_a_take_reads_on_as_it_records() {
    let mut take = Take::begin(FakeEndpoint::umc202hd(), Spread::Together);
    take.record(20);
    let track = take.lane().track();
    let run = take.recorder.as_ref().expect("it records").run();
    let mut sound = TrackSound::open(&take.captures, run, track).expect("sound");
    assert!(sound.records(), "it still records");
    assert_eq!(sound.span(), TickSpan::new(START, Take::after(20)).expect("ordered"));

    let far = TickSpan::new(START, Tick(START.0 + 60_000_000_000)).expect("ordered");
    let mut stream = sound.sound(far, shape()).expect("a stream");
    let mut heard = read(&mut stream, 15 * BLOCK_FRAMES);
    take.record(20);
    heard.extend(read(&mut stream, 20 * BLOCK_FRAMES));
    take.record(5);
    take.end();
    heard.extend(read(&mut stream, 100 * BLOCK_FRAMES));
    assert_eq!(heard.len(), 45 * BLOCK_FRAMES * CHANNELS, "it ends where the take ended");
    assert_same(&heard, &take.given, "what the card gave");
}

/// The lane's end stays behind the newest sample while the take records, moves on with it, and is its last sample once
/// it ended.
#[test]
fn the_lane_reaches_further_as_the_take_records() {
    let mut take = Take::begin(FakeEndpoint::umc202hd(), Spread::Together);
    take.record(20);
    let lane = take.lane();
    let reach = lane.reach().clone();
    let first = reach.now();
    assert!(first.grows, "it records");
    assert_eq!(first.span.start(), START);
    assert!(first.span.end() < Take::after(20), "behind the newest sample: {first:?}");
    assert!(first.span.end() > Take::after(15), "by no more than the resampler reads ahead: {first:?}");
    take.record(10);
    let second = reach.now();
    assert_eq!(second.span.end().0 - first.span.end().0, 10 * BLOCK_NS, "it moved on with the take");

    let heard_from = |at| {
        let lanes = LaneSound::all(&take.captures).expect("a read");
        TimelineMix::heard_from(lanes, at, Ticks(1_000_000_000)).len()
    };
    assert_eq!(heard_from(START), 1, "a play from its start hears the lane");
    assert_eq!(heard_from(Take::after(30)), 1, "one from the newest sample waits there for the next");
    assert_eq!(heard_from(Take::after(300)), 0, "one far past it does not");
    assert!(LaneSound::is_recorded(&take.captures).expect("a read"), "sound is recorded");

    take.end();
    let ended = reach.now();
    assert_eq!((ended.span.end(), ended.grows), (Take::after(30), false), "its last sample");
    assert!(!LaneSound::is_recorded(&take.captures).expect("a read"), "nothing records");
}

/// Frames the card lost are silence of their length, so what follows is heard where it was recorded.
#[test]
fn lost_frames_are_silence_and_move_nothing() {
    let mut take = Take::begin(FakeEndpoint::umc202hd().with_step(5, FakeStep::Skip(LOST)), Spread::Together);
    take.record(20);
    take.end();
    let mut lane = take.lane();
    let lost = usize::try_from(LOST).expect("small");
    let span = lane.span();
    let mut stream = lane.sound(span, shape()).expect("a stream");
    let heard = read(&mut stream, 100 * BLOCK_FRAMES);
    assert_eq!(heard.len(), (20 * BLOCK_FRAMES + lost) * CHANNELS, "the frames lost count");
    assert_same(&heard, &take.given, "what the card gave, where it gave it");
    let silent = heard.chunks_exact(CHANNELS).filter(|frame| frame.iter().all(|v| *v == 0.0)).count();
    assert!(silent >= lost, "the gap is silent: {silent} frames");
}

/// Two tracks of a channel each sound as the stereo take they are; one left out leaves its side silent alone.
#[test]
fn channels_on_tracks_of_their_own_play_together() {
    let mut take = Take::begin(FakeEndpoint::umc202hd(), Spread::Apart);
    take.record(20);
    take.end();
    let mut lane = take.lane();
    let tracks: Vec<_> = lane.tracks().collect();
    assert_eq!(tracks.len(), CHANNELS, "a track a channel");
    assert_eq!(lane.info().shape(), shape(), "both channels");
    let span = lane.span();
    let mix = lane.mix();
    let mut stream = lane.sound(span, shape()).expect("a stream");
    let half = 10 * BLOCK_FRAMES;
    let (before, after) = take.given.split_at(half * CHANNELS);
    assert_same(&read(&mut stream, half), before, "each channel on its side");

    let run = take.captures.store().project().state().runs.keys().copied().next().expect("the take");
    let recording = eventfull_audio_record::Recording::open(take.captures.store(), run).expect("a recording");
    let left = recording.tracks().samples.first().expect("the first channel").track;
    let out = BTreeSet::from([left]);
    assert!(mix.leave_out(&out), "the left is out now");
    assert!(!mix.leave_out(&out), "and it was");
    let right: Vec<f32> = after.chunks_exact(CHANNELS).flat_map(|frame| [0.0, frame[1]]).collect();
    assert_same(&read(&mut stream, half), &right, "the left is silent, the right stays where it was");

    let alone = LaneSound::open(&take.captures, left).expect("a read").expect("the track");
    assert_eq!(alone.info().channels.get(), 1, "a track asked for alone has its own channel");
}
