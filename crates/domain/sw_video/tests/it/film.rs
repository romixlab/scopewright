//! The file of a film: its names, and what stays of it.

use eventfull_export_video::{FilmSettings, Movie, Sounds};
use std::fs::File;
use std::path::Path;
use std::time::Duration;
use sw_video::{Film, FilmError};

const SETTINGS: FilmSettings = FilmSettings { size: [64, 32], rate_max: 10, sounds: Sounds::None };

/// A frame of one grey.
fn grey(level: u8) -> Vec<u8> {
    [level, level, level, 255].repeat(64 * 32)
}

fn names(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).expect("the folder is there");
    files.map(|file| file.expect("listed").file_name().into_string().expect("text")).collect()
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
