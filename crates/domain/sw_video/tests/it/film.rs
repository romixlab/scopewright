//! The file of a film: its names, what stays of it, and what a crash leaves.

use eventfull_export_video::{FilmSettings, Movie, Sounds};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use sw_video::{Film, FilmError, discard, mend, recover};

const SETTINGS: FilmSettings = FilmSettings { size: [64, 32], rate_max: 10, sounds: Sounds::None };

/// A frame of one grey.
fn grey(level: u8) -> Vec<u8> {
    [level, level, level, 255].repeat(64 * 32)
}

fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).expect("the folder is there");
    let mut names: Vec<String> = files.map(|file| file.expect("listed").file_name().into_string().expect("text")).collect();
    names.sort_unstable();
    names
}

/// The name of a film as the app gives it, without its extension.
const NAME: &str = "Timeline 26dec2026 14-03-22 UTC";

/// Adds the frames `numbers`, a tenth of a second each, the greyer the later.
fn add(film: &mut Film, numbers: std::ops::Range<u8>) {
    for n in numbers {
        film.frame(Duration::from_millis(100 * u64::from(n)), &grey(5 * n)).expect("a frame");
    }
}

/// The bytes a crash leaves of a film, cut off in the middle of its third second.
fn cut_off() -> Vec<u8> {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut film = Film::begin(folder.path().join("a.mp4"), SETTINGS).expect("it begins");
    let part = folder.path().join("a.part.mp4");
    add(&mut film, 0..25);
    let two_seconds = std::fs::read(&part).expect("the part").len();
    add(&mut film, 25..35);
    let mut bytes = std::fs::read(&part).expect("the part");
    assert!(bytes.len() > two_seconds + 1, "a second more is on the disk");
    bytes.truncate(two_seconds.midpoint(bytes.len()));
    bytes
}

/// Makes `path` a file that nobody wrote to for an hour.
fn aged(path: &Path) {
    let file = File::options().append(true).open(path).expect("the file");
    file.set_modified(SystemTime::now() - Duration::from_secs(3_600)).expect("its time is set");
}

/// Leaves `bytes` in `folder` as the part of the film `name`, an hour old.
fn leave(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let part = folder.join(format!("{name}.part.mp4"));
    std::fs::write(&part, bytes).expect("written");
    aged(&part);
    part
}

#[test]
fn a_film_has_its_name_once_it_is_whole() {
    let scratch = tempfile::tempdir().expect("a scratch folder");
    let folder = scratch.path().join("videos");
    let path = folder.join("Timeline.mp4");
    let mut film = Film::begin(path.clone(), SETTINGS).expect("it begins");
    assert_eq!(names(&folder), ["Timeline.part.mp4"]);
    assert!(matches!(Film::begin(path.clone(), SETTINGS), Err(FilmError::Taken)), "it is being made");
    for n in 0..20_u8 {
        film.frame(Duration::from_millis(100 * u64::from(n)), &grey(10 * n)).expect("a frame");
    }
    assert!(film.bytes().get() > 0);
    let filmed = film.end(Duration::from_secs(2)).expect("it ends");
    assert_eq!(filmed.length, Duration::from_secs(2));
    assert_eq!(names(&folder), ["Timeline.mp4"]);
    let mut movie = Movie::open(File::open(&path).expect("the film")).expect("it reads");
    let frame = movie.frame(Duration::from_millis(1_050)).expect("a frame");
    assert!(frame.rgba[0].abs_diff(100) <= 4, "the tenth frame is as grey as it was: {}", frame.rgba[0]);
    assert!(matches!(Film::begin(path, SETTINGS), Err(FilmError::Taken)), "none is replaced");
}

#[test]
fn a_film_that_is_given_up_leaves_nothing() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut film = Film::begin(folder.path().join("a.mp4"), SETTINGS).expect("it begins");
    film.frame(Duration::ZERO, &grey(1)).expect("a frame");
    drop(film);
    assert!(names(folder.path()).is_empty());
}

#[test]
fn a_film_of_a_size_there_is_none_of_leaves_nothing() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let odd = FilmSettings { size: [63, 32], ..SETTINGS };
    assert!(matches!(Film::begin(folder.path().join("a.mp4"), odd), Err(FilmError::Film(_))));
    assert!(names(folder.path()).is_empty());
}

#[test]
fn a_file_that_took_the_name_meanwhile_is_not_replaced() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let path = folder.path().join("a.mp4");
    let mut film = Film::begin(path.clone(), SETTINGS).expect("it begins");
    add(&mut film, 0..5);
    std::fs::write(&path, "mine").expect("written");
    assert!(matches!(film.end(Duration::from_secs(1)), Err(FilmError::Taken)));
    assert_eq!(std::fs::read(&path).expect("it is there"), b"mine");
    assert_eq!(names(folder.path()), ["a.mp4", "a.part.mp4"], "the film stays beside it");
}

#[test]
fn a_film_that_a_crash_cut_off_plays_to_its_last_whole_second() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    leave(folder.path(), NAME, &cut_off());
    let path = folder.path().join(format!("{NAME}.mp4"));
    assert_eq!(recover(folder.path()), [path.clone()]);
    assert_eq!(names(folder.path()), [format!("{NAME}.mp4")]);
    let mut movie = Movie::open(File::open(&path).expect("the film")).expect("it reads");
    assert_eq!(movie.length(), Duration::from_secs(2));
    let last = movie.frame(Duration::from_millis(1_950)).expect("its last frame");
    assert!(last.rgba[0].abs_diff(95) <= 4, "as grey as it was: {}", last.rgba[0]);
    assert!(recover(folder.path()).is_empty(), "it is told once");
}

#[test]
fn what_a_full_disk_cut_off_plays_at_once_and_never_takes_the_place_of_another() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let path = folder.path().join("a.mp4");
    let part = folder.path().join("a.part.mp4");
    std::fs::write(&part, cut_off()).expect("written");
    std::fs::write(&path, "mine").expect("written");
    assert!(!mend(&path));
    assert_eq!(std::fs::read(&path).expect("it is there"), b"mine");
    std::fs::remove_file(&path).expect("removed");
    assert!(mend(&path), "however young it is: its film is over");
    let movie = Movie::open(File::open(&path).expect("the film")).expect("it reads");
    assert_eq!(movie.length(), Duration::from_secs(2));
    assert!(!mend(&path), "nothing is left");
}

#[test]
fn a_recovered_film_does_not_replace_one_of_its_name() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let there = folder.path().join(format!("{NAME}.mp4"));
    std::fs::write(&there, "mine").expect("written");
    leave(folder.path(), NAME, &cut_off());
    assert_eq!(recover(folder.path()), [folder.path().join(format!("{NAME} (2).mp4"))]);
    assert_eq!(std::fs::read(&there).expect("it is there"), b"mine");
}

#[test]
fn a_file_without_a_whole_second_goes_and_one_of_somebody_else_stays() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    leave(folder.path(), NAME, b"");
    leave(folder.path(), "holiday", b"no film of the app");
    std::fs::write(folder.path().join("notes.txt"), "x").expect("written");
    assert!(recover(folder.path()).is_empty());
    assert_eq!(names(folder.path()), ["holiday.part.mp4", "notes.txt"]);
    assert!(recover(&folder.path().join("none")).is_empty(), "a folder that is not there has none");
}

#[test]
fn a_film_that_may_still_be_written_is_not_touched() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let bytes = cut_off();
    let part = leave(folder.path(), NAME, &bytes);
    // as if its last second was written an hour from now: it is not old at any speed of the test
    let file = File::options().append(true).open(&part).expect("the file");
    file.set_modified(SystemTime::now() + Duration::from_secs(3_600)).expect("its time is set");
    assert!(recover(folder.path()).is_empty());
    assert_eq!(std::fs::read(&part).expect("it is there"), bytes);
}

#[test]
fn a_film_paused_for_an_hour_is_not_taken_for_a_leftover() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut film = Film::begin(folder.path().join("a.mp4"), SETTINGS).expect("it begins");
    add(&mut film, 0..25);
    aged(&folder.path().join("a.part.mp4"));
    assert!(recover(folder.path()).is_empty(), "its app holds it");
    add(&mut film, 25..30);
    assert_eq!(film.end(Duration::from_secs(3)).expect("it ends").length, Duration::from_secs(3));
}

#[test]
fn what_a_failed_film_left_is_discarded_and_one_being_made_is_not() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let path = folder.path().join("a.mp4");
    let mut film = Film::begin(path.clone(), SETTINGS).expect("it begins");
    add(&mut film, 0..5);
    discard(&path);
    assert_eq!(names(folder.path()), ["a.part.mp4"], "it is being made");
    std::fs::write(&path, "mine").expect("written");
    assert!(film.end(Duration::from_secs(1)).is_err(), "its name is taken");
    discard(&path);
    assert_eq!(names(folder.path()), ["a.mp4"], "the part alone goes");
    discard(&path);
}
