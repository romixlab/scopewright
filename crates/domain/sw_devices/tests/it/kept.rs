//! What is remembered of each device, held and kept in its file (TL-296, REC-22).

use eventfull_audio_in::{ChannelSetupOwned, Gain, InputKind, SetupOwned};
use std::collections::BTreeSet;
use std::path::Path;
use sw_api::sw_camera_api::{CameraSetUp, CameraSize};
use sw_api::sw_session_api::{InputBlock, InputFormat, InputRate, TakeLayoutOwned, TakeOnto, TakeSpread};
use sw_devices::{KEPT_INPUTS_MAX, KeptInput, KeptInputs, KeptInputsError};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::exact_units::Index;
use ww_si::{Count, Nanos};

/// Everything other than the default.
fn changed() -> KeptInput {
    KeptInput {
        camera: Some(CameraSetUp {
            size: Some(CameraSize { width: 1_280, height: 720 }),
            rate: Some(29_970),
            exposure: Some(Nanos::new(10_000_000)),
            keeps_rate: true,
        }),
        name: Some("Bench mic".to_owned()),
        layout: TakeLayoutOwned {
            spread: TakeSpread::Apart,
            onto: TakeOnto::New,
            off: MaxLen::new(vec![Index::new(0), Index::new(3)]).expect("two channels"),
        },
        ticked: BTreeSet::from(["samples".to_owned()]),
        format: Some(InputFormat {
            rate: InputRate::new(96_000_000),
            bits: Some(Count::new(24)),
            block: InputBlock::Asked { length: Nanos::new(5_000_000) },
        }),
        is_shared: true,
        has_knob: Some(false),
        setup: SetupOwned {
            channels: vec![
                ChannelSetupOwned {
                    input: InputKind::Mic,
                    gain: Some(Gain::try_new(12.5).expect("a number")),
                    phantom: Some(true),
                    pad: Some(false),
                    note: "the left one".to_owned(),
                },
                ChannelSetupOwned::default(),
            ],
        },
    }
}

/// What is kept in `file`, as after a start of the app.
fn started(file: &Path) -> KeptInputs {
    let inputs = KeptInputs::default();
    inputs.keep_in(file.to_owned()).expect("the file reads");
    inputs
}

/// Remembers [changed] of `key` and writes it.
fn keep(inputs: &KeptInputs, key: &str) -> Result<(), KeptInputsError> {
    inputs.change(key, |input| *input = changed())?;
    inputs.save()
}

#[test]
fn everything_is_kept_over_a_restart_by_the_devices_key() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("library").join("sources.json");
    let first = started(&file);
    assert_eq!(first.of("card-a"), KeptInput::default(), "nothing set");

    keep(&first, "card-a").expect("kept");

    let again = started(&file);
    assert_eq!(again.of("card-a"), changed());
    assert_eq!(again.of("card-b"), KeptInput::default(), "another device's is its own");
}

#[test]
fn a_file_of_an_older_version_keeps_its_layouts() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let older =
        r#"{"format":"scopewright-sources","version":1,"sources":{"card-a":{"track_each":true,"new_tracks":false,"channels_off":[1]}}}"#;
    std::fs::write(&file, older).expect("written");

    let kept = started(&file).of("card-a");

    let off = kept.layout.off.iter().map(|channel| channel.get()).collect::<Vec<_>>();
    assert_eq!((kept.layout.spread, kept.layout.onto, off), (TakeSpread::Apart, TakeOnto::Last, vec![1]));
    let rest = KeptInput { layout: TakeLayoutOwned::default(), ..kept };
    assert_eq!(rest, KeptInput::default(), "nothing else was kept then");
}

#[test]
fn two_processes_keep_each_others_choices_also_of_one_device() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let (one, other) = (started(&file), started(&file));

    keep(&one, "card-a").expect("kept");
    keep(&other, "card-b").expect("kept");
    other.change("card-a", |input| input.has_knob = Some(true)).expect("room");
    other.save().expect("kept");

    let again = started(&file);
    assert_eq!(again.of("card-a"), KeptInput { has_knob: Some(true), ..changed() }, "the rest of it stays");
    assert_eq!(again.of("card-b"), changed());
}

#[test]
fn a_change_counts_before_it_is_saved() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let inputs = started(&file);

    inputs.change("card-a", |input| *input = changed()).expect("room");

    assert_eq!(inputs.of("card-a"), changed());
    assert!(!file.exists(), "only a save touches the disk");
}

#[test]
fn a_file_that_does_not_read_is_told_and_left_as_it_is() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let later = r#"{"format":"scopewright-sources","version":2,"sources":{}}"#;
    for text in ["not json", "{}", later] {
        std::fs::write(&file, text).expect("written");
        let inputs = KeptInputs::default();

        let read = inputs.keep_in(file.clone());
        let set = keep(&inputs, "card-a");

        assert!(matches!(read, Err(KeptInputsError::NotKept(_))), "{text}: {read:?}");
        assert!(matches!(set, Err(KeptInputsError::NotKept(_))), "{text}: not kept, and it says so: {set:?}");
        assert_eq!(inputs.of("card-a"), changed(), "holds until the process ends");
        assert_eq!(std::fs::read_to_string(&file).expect("reads"), text, "not written over");
    }
}

#[test]
fn an_entry_that_does_not_read_holds_no_other_up_and_stays() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let bad = r#"{"name":"Ice mic","set_up":[{"input":"optical"}]}"#;
    let text = format!(r#"{{"format":"scopewright-sources","version":1,"sources":{{"bad":{bad},"good":{{"name":"Desk"}}}}}}"#);
    std::fs::write(&file, text).expect("written");

    let inputs = started(&file);
    assert_eq!(inputs.of("good").name.as_deref(), Some("Desk"));
    assert_eq!(inputs.of("bad"), KeptInput::default());
    keep(&inputs, "card-a").expect("written");

    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).expect("reads")).expect("JSON");
    let left: serde_json::Value = serde_json::from_str(bad).expect("JSON");
    assert_eq!(written["sources"]["bad"], left, "as it was");
    assert_eq!(started(&file).of("good").name.as_deref(), Some("Desk"));

    keep(&inputs, "bad").expect("written");
    assert_eq!(started(&file).of("bad"), changed(), "set again, it reads");
}

#[test]
fn one_device_past_the_most_is_refused_and_a_default_frees_its_place() {
    let inputs = KeptInputs::default();
    for at in 0..KEPT_INPUTS_MAX {
        keep(&inputs, &format!("card-{at}")).expect("within the limit");
    }

    let refused = keep(&inputs, "one-more");

    assert!(matches!(refused, Err(KeptInputsError::TooMany)), "{refused:?}");
    assert_eq!(inputs.of("one-more"), KeptInput::default());
    inputs.change("card-0", |input| *input = KeptInput::default()).expect("one that is held changes");
    keep(&inputs, "one-more").expect("card-0 left its place");
}

/// What the disk refuses once is written by the next save.
#[test]
fn a_change_whose_write_failed_is_in_the_next_one() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let inputs = started(&file);
    std::fs::create_dir(&file).expect("a folder in the file's place");
    assert!(matches!(keep(&inputs, "card-a"), Err(KeptInputsError::Io(_))), "the file cannot be read");
    assert!(matches!(keep(&inputs, "card-b"), Err(KeptInputsError::Io(_))), "nor the next time");
    assert!(matches!(inputs.save(), Err(KeptInputsError::Io(_))), "what waits is not told as kept");
    std::fs::remove_dir(&file).expect("the file can be written again");

    inputs.change("card-a", |input| input.name = Some("Later".to_owned())).expect("room");
    inputs.save().expect("kept");

    let again = started(&file);
    let later = KeptInput { name: Some("Later".to_owned()), ..changed() };
    assert_eq!(again.of("card-a"), later, "the changes in their order");
    assert_eq!(again.of("card-b"), changed());
}

/// A device without room in the file, as another process of the app filled it, keeps no other from being written.
#[test]
fn a_device_without_room_holds_no_other_up() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let file = root.path().join("sources.json");
    let (one, other) = (started(&file), started(&file));
    for device in 0..KEPT_INPUTS_MAX {
        one.change(&format!("card-{device}"), |input| input.has_knob = Some(true)).expect("room");
    }
    one.save().expect("kept");

    other.change("one-more", |input| input.has_knob = Some(true)).expect("room in this process");
    other.change("card-0", |input| input.name = Some("Bench mic".to_owned())).expect("room");
    assert!(matches!(other.save(), Err(KeptInputsError::TooMany)), "told");

    let again = started(&file);
    assert_eq!(again.of("card-0").name.as_deref(), Some("Bench mic"));
    assert_eq!(again.of("one-more"), KeptInput::default());
    other.save().expect("nothing waits: what has no room is not tried again");
}
