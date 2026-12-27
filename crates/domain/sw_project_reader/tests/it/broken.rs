//! Projects that are damaged, cut short, without a part or not finished: an error or a note, never a panic or silence.

use crate::{Made, numbers, span};
use std::io;
use sw_project_reader::{ErrorKind, NoteKind, Project, Span};
use sw_py_testkit::{FIRST_SAMPLES, GAP_START, number};

#[test]
fn what_is_no_project_is_an_error() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let none = Project::open(&folder.path().join("none.wwt")).expect_err("no file");
    assert_eq!(none.kind(), ErrorKind::Io(io::ErrorKind::NotFound), "{}", none.text());
    let text = folder.path().join("text.wwt");
    std::fs::write(&text, "no project at all, only a text of some length".repeat(20)).expect("written");
    let error = Project::open(&text).expect_err("no project");
    assert!(!matches!(error.kind(), ErrorKind::Io(_)), "{}", error.text());
}

#[test]
fn a_project_without_its_folder_of_files_opens_and_its_samples_say_so() {
    let made = Made::new();
    let project = made.open("alone").expect("the project itself is whole");
    let run = project.run("first.csv").expect("listed");
    // its definition lies with its samples
    let error = run.track("ADC").expect_err("the file is not there");
    assert_eq!(error.kind(), ErrorKind::Io(io::ErrorKind::NotFound), "{}", error.text());
    assert_eq!(run.notes().expect("read").iter().map(|note| note.kind).collect::<Vec<_>>(), [NoteKind::Damage]);
    assert!(run.track("CAN").is_ok(), "the events lie in the project's own file");
    let whole = made.open("whole").expect("open");
    assert!(whole.notes().is_empty(), "{whole:?}");
    let run = whole.run("first.csv").expect("listed");
    assert!(run.notes().expect("read").is_empty());
    assert_eq!(run.track("nothing").expect_err("no such track").kind(), ErrorKind::Unknown);
}

#[test]
fn a_wrong_byte_among_the_samples_is_told() {
    let made = Made::new();
    let project = made.open("flipped").expect("the project itself is whole");
    let mut told = 0;
    for track in project.run("first.csv").and_then(|run| run.tracks()).expect("listed") {
        let Ok(names) = track.lanes() else { continue };
        let read = track.samples(Span::default(), Some(&[0])).and_then(|samples| {
            let mut row = vec![0.0; samples.len()];
            samples.scaled_into(&mut [&mut row])?;
            Ok(samples.notes().iter().any(|note| note.kind == NoteKind::Damage))
        });
        match read {
            Ok(is_told) => told += usize::from(is_told),
            Err(error) => {
                assert_eq!(error.kind(), ErrorKind::Damaged, "{names:?}: {}", error.text());
                told += 1;
            }
        }
    }
    assert_eq!(told, 1, "one file has a wrong byte");
}

#[test]
fn a_project_cut_short_is_an_error_or_says_what_it_lost() {
    let made = Made::new();
    if let Ok(project) = made.open("cut") {
        let kinds = [NoteKind::Damage, NoteKind::Unfinished];
        assert!(project.notes().iter().any(|note| kinds.contains(&note.kind)), "{project:?}");
    }
}

#[test]
fn an_unfinished_run_gives_what_it_holds_and_says_so() {
    let made = Made::new();
    let project = made.open("written").expect("it opens while it is written");
    let run = project.runs().iter().find(|run| run.is_open()).expect("the run goes on");
    let track = run.track("ADC").expect("its track");
    let samples = track.samples(Span::default(), None).expect("laid out");
    let expected: Vec<i16> = (0..FIRST_SAMPLES).map(number).collect();
    assert_eq!(numbers(&samples).expect("decoded"), expected);
    assert_eq!(samples.notes().iter().map(|note| note.kind).collect::<Vec<_>>(), [NoteKind::Unfinished]);
    let held = track.samples(span(0, GAP_START), None).expect("the file holds all of it");
    assert_eq!((held.len(), held.notes().len()), (FIRST_SAMPLES, 0));
    let past = track.samples(span(0, GAP_START + 1), None).expect_err("the file does not hold it yet");
    assert_eq!(past.kind(), ErrorKind::Unfinished, "{}", past.text());
}
