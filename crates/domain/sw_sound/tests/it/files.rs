//! Files of more formats written on a track and read back as sound (FILE-22).

use crate::{all, written};
use sw_sound::SoundRead as _;
use sw_sound_testkit::files;

/// The click and the tone lie on the track where the file has them, so nothing of the encoder's silence is left.
#[test]
fn a_file_of_each_format_reads_back_with_its_click_in_place() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    for clip in files::ALL {
        let name = clip.name;
        let path = dir.path().join(name);
        std::fs::write(&path, clip.bytes).expect("written");
        let (_, mut sound) = written(&path);
        assert_eq!(sound.info().rate.get(), clip.rate.get(), "{name}");
        assert_eq!(sound.info().channels.get(), u16::from(clip.channels), "{name}");
        let samples: Vec<f32> = all(&mut sound).into_iter().step_by(usize::from(clip.channels)).collect();
        assert_eq!(samples.len(), usize::try_from(clip.samples.get()).expect("small"), "{name}");

        let tone = usize::try_from(clip.tone.get()).expect("small");
        let before = samples.get(..tone - 100).expect("within the sound");
        let loudest = before.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(at, _)| at);
        let click = usize::try_from(clip.click.get()).expect("small");
        assert!(loudest.is_some_and(|at| at.abs_diff(click) <= 1), "{name}: the click at {loudest:?}, not {click}");
        let peak = samples.get(tone + 100..).expect("the tone").iter().fold(0f32, |peak, value| peak.max(value.abs()));
        assert!(peak > 0.3, "{name}: the tone at {peak}");
    }
}
