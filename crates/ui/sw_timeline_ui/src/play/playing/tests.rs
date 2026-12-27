//! A changed mix whose tracks are read late: the readers start only once the test lets them, so nothing hangs on how fast
//! they are.

use super::*;
use eventfull_player::FakeAudioOut;
use eventfull_view::{ManualPlayClock, Speed};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Mutex;
use sw_capture::{Captures, SessionClock};
use sw_session_host::lock::locked;
use sw_sound::{SoundFile, SoundShape, Wait, write};
use sw_sound_testkit::Clip;
use ww_si::Secs;

const RATE: u32 = 8_000;
const SEC_NS: i64 = 1_000_000_000;
/// Samples of a callback of the device: a tenth of a second.
const CALLBACK_SAMPLES: usize = 800;
/// Callbacks that take more than a player reads ahead, half a second.
const PAST_AHEAD: usize = 7;

type Work = Box<dyn FnOnce() + Send>;

/// Starts the readers of a mix, or keeps them while it is shut.
#[derive(Default)]
struct Gate {
    /// The readers kept; none while it is open.
    kept: Mutex<Option<Vec<Work>>>,
}

impl Gate {
    fn spawn(&self, work: Work) {
        match &mut *locked(&self.kept) {
            Some(kept) => kept.push(work),
            None => drop(std::thread::spawn(work)),
        }
    }

    fn shut(&self) {
        *locked(&self.kept) = Some(Vec::new());
    }

    fn open(&self) {
        let kept = locked(&self.kept).take();
        kept.into_iter().flatten().for_each(|work| self.spawn(work));
    }
}

/// A session with two tracks from its time 0: four seconds of a quarter of full scale, and five of a half.
fn two_tracks(dir: &Path) -> Captures {
    let captures = Captures::in_memory(SessionClock::new([7; 16], Tick(0))).expect("a store in memory");
    for (run, (value, seconds)) in (1..).zip([(8_192, 4), (16_384, 5)]) {
        // a file's name makes its track: two of one name would lie on one lane, the later over the other
        let name = format!("{value}.wav");
        let path = dir.join(&name);
        Clip { rate: RATE, bytes: 2 }
            .wav(&path, &vec![value; seconds * RATE as usize])
            .expect("the clip written");
        let mut capture = captures.begin(run).expect("a run");
        let mut file = SoundFile::open_path(&path).expect("the clip opens");
        write(&mut capture, &mut file, &name, Tick(0)).expect("written");
        capture.close().expect("the run closed");
    }
    captures
}

/// A track muted while its mix cannot be read: what was read plays out, then there is silence, the playhead goes on, and
/// the player says that the sound is late until it is there.
#[test]
fn a_changed_mix_that_is_not_ready_in_time_says_so_until_it_is_heard() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let captures = two_tracks(dir.path());
    let lanes = LaneSound::all(&captures).expect("the lanes read");
    assert_eq!(lanes.len(), 2, "a lane for each track");
    let half = lanes.iter().max_by_key(|lane| lane.span().end()).expect("two lanes").track();
    let gate = Arc::new(Gate::default());
    let starts = Arc::clone(&gate);
    let mix = TimelineMix::new(
        lanes,
        Arc::new(move |_name: &str, work: Work| {
            starts.spawn(work);
            Ok(())
        }),
        Arc::new(|wait: &Wait<'_>| wait.waited < RENEWED_WITHIN),
    );
    let shape = SoundShape {
        rate: NonZeroU32::new(RATE).expect("not 0"),
        channels: NonZeroU16::MIN,
    };
    let device = Arc::new(FakeAudioOut::new(shape, 0, RENEWED_WITHIN));
    let out = SoundOut::new(device.clone(), Arc::new(ManualPlayClock::new()));
    let (window, ctx) = (sw_panels::Home::default(), egui::Context::default());
    let stage = Stage {
        captures: &captures,
        clock: captures.clock().key(),
        window: &window,
        ctx: &ctx,
        run: None,
        now: Tick(0),
        records: false,
    };
    let playing = Playing::new(mix.expect("two lanes"), Some(device.clone()), &out, &stage).expect("a player");
    let mut playing = playing.expect("lanes with sound");
    // as with a clock that runs by itself: no frame waits for a read
    playing.waits = false;
    let mut view = crate::drawn::view_on(captures.clock().clone(), Secs::new(10)).expect("a view");
    view.set_cursor(Some(Tick(SEC_NS)));
    view.transport_mut().play(Speed::FORWARD);
    playing.drive(&mut view).expect("it plays");
    assert_eq!(device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES);
    assert!(device.played().iter().all(|value| *value == 0.75), "both");
    playing.drive(&mut view).expect("it plays on");
    assert_eq!(playing.how(), How::Plain);

    gate.shut();
    playing.leave_out(&BTreeSet::from([half]));
    playing.drive(&mut view).expect("it returns at once");
    for _ in 0..PAST_AHEAD {
        device.play_what_is_there(CALLBACK_SAMPLES);
    }
    playing.drive(&mut view).expect("it plays on");
    assert_eq!(playing.how(), How::Late, "what was read is played out");
    assert_eq!(device.played().last(), Some(&0.0), "and there is silence");
    assert!(playing.plays());
    let at = view.cursor().expect("the playhead");
    assert!(at.0 > 3 * SEC_NS / 2, "the playhead goes on: {at:?}");

    gate.open();
    assert!(playing.player.wait_renewed(RENEWED_WITHIN), "the changed mix is read");
    device.play(CALLBACK_SAMPLES);
    playing.drive(&mut view).expect("it plays on");
    assert_eq!(playing.how(), How::Plain);
    assert_eq!(device.played().last(), Some(&0.25), "the other track alone");
}
