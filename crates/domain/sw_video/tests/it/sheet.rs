//! Single frames and sheets out of real films: each frame carries its number in its grey.

use eventfull_export_video::{FilmSettings, Sounds};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sw_api_types::{ActorId, PictureRect, SessionTime};
use sw_picture_api::video::{ClipEnd, ClipSpan, ClipTime, SheetCell, SheetOwned, SheetTimesOwned, ShownStretch, Speed, VideoError};
use sw_picture_api::{PICTURE_BYTES_MAX, PICTURE_PIXELS_MAX, PictureOwned};
use sw_video::{Began, ClipRead, ClipReader as _, Clips, FakeReader, FileReader, Film, Looks, NewClip, Progress};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Nanos, Percent};

const SECOND: u64 = 1_000_000_000;
/// Frames in a second of the films here.
const RATE: u64 = 30;
/// How far a grey is off once it was coded and read back, at most.
const GREY_OFF_MAX: u8 = 8;

/// When frame `number` of a film begins, in nanoseconds.
fn at(number: u64) -> u64 {
    number * SECOND / RATE
}

fn clip_time(nanos: u64) -> ClipTime {
    ClipTime::Clip(ClipSpan::new(nanos))
}

fn session(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// The grey of frame `number`: far from that of the frames beside it.
fn grey(number: u64) -> u8 {
    20 + (number * 37 % 200) as u8
}

/// A film of `size` with `frames` frames, whose pixels `paint` gives, and of which `shows` is known.
fn filmed(folder: &Path, size: [u32; 2], frames: u64, shows: &[ShownStretch], paint: impl Fn(u64) -> Vec<u8>) -> ClipRead {
    let file: PathBuf = folder.join("film.mp4");
    let settings = FilmSettings { size, rate_max: RATE as u32, sounds: Sounds::None };
    let mut film = Film::begin(file.clone(), settings).expect("it begins");
    for number in 0..frames {
        film.frame(Duration::from_nanos(at(number)), &paint(number)).expect("a frame");
    }
    film.end(Duration::from_nanos(at(frames))).expect("it ends");
    let clips = Clips::default();
    let teller = clips.begin(NewClip { by: ActorId(1), job: None, stays: false }).expect("room");
    teller.began(Began {
        title: "Timeline: motor".to_owned(),
        file,
        size: size.map(|side| side as u16),
        sounds: Vec::new(),
    });
    for stretch in shows {
        teller.shows(*stretch);
    }
    teller.grew(Progress {
        length: Nanos::new(at(frames)),
        bytes: Bytes::new(1),
        frames: Count::new(frames as u32),
        missed: Count::new(0),
    });
    let clip = teller.clip();
    teller.ready(ClipEnd::Done);
    clips.readable(Looks::Person, clip).expect("it is ready")
}

/// A film of 2 s in small grey frames.
fn greys(folder: &Path, shows: &[ShownStretch]) -> ClipRead {
    filmed(folder, [64, 32], 2 * RATE, shows, |number| {
        let level = grey(number);
        [level, level, level, 255].repeat(64 * 32)
    })
}

/// From `from` of the film on the playhead goes from `playhead` at the speed `times` in `over`.
fn stretch(from: u64, playhead: i64, (times, over): (i16, u16)) -> ShownStretch {
    ShownStretch {
        from: Nanos::new(from),
        playhead: Some(session(playhead)),
        speed: Speed { times, over },
    }
}

/// The pixels of a picture, three bytes each.
struct Seen {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl Seen {
    fn new(picture: &PictureOwned) -> Self {
        let decoder = png::Decoder::new(std::io::Cursor::new(picture.png.as_slice()));
        let mut reader = decoder.read_info().expect("a PNG");
        let mut rgb = vec![0; reader.output_buffer_size().expect("it fits")];
        let info = reader.next_frame(&mut rgb).expect("its pixels");
        assert_eq!((info.width, info.height), (picture.size.width, picture.size.height), "it says its size");
        assert_eq!(picture.size.length.get() as usize, picture.png.len());
        assert_eq!(info.color_type, png::ColorType::Rgb);
        Self { width: info.width as usize, height: info.height as usize, rgb }
    }

    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let start = (y * self.width + x) * 3;
        self.rgb[start..start + 3].try_into().expect("three")
    }

    /// Whether anything but the ground is in `rows` and `columns`.
    fn has_ink(&self, rows: std::ops::Range<usize>, columns: std::ops::Range<usize>) -> bool {
        let ground = self.pixel(self.width - 1, self.height - 1);
        rows.flat_map(|y| columns.clone().map(move |x| (x, y))).any(|(x, y)| self.pixel(x, y) != ground)
    }
}

/// Whether the middle of `rect` has the grey of frame `number`.
fn shows_frame(seen: &Seen, rect: PictureRect, number: u64) {
    let middle = (usize::from(rect.x + rect.width / 2), usize::from(rect.y + rect.height / 2));
    let [red, ..] = seen.pixel(middle.0, middle.1);
    assert!(red.abs_diff(grey(number)) <= GREY_OFF_MAX, "frame {number} is {} and not {red}", grey(number));
}

/// The number of the frame a picture of one frame shows.
fn frame_at(clip: &ClipRead, time: ClipTime, number: u64) -> (u64, Option<SessionTime>) {
    let frame = FileReader.frame(clip, time, Percent::new(100)).expect("a frame");
    let rect = PictureRect { x: 0, y: 0, width: 64, height: 32 };
    shows_frame(&Seen::new(&frame.picture), rect, number);
    (frame.at.get(), frame.playhead)
}

fn asked(times: Vec<ClipTime>) -> SheetTimesOwned {
    SheetTimesOwned::At(MaxLen::new(times).expect("few enough"))
}

fn is_within(sheet: &SheetOwned) {
    let size = sheet.picture.size;
    assert!(size.width as usize * size.height as usize <= PICTURE_PIXELS_MAX, "{size:?}");
    assert!(sheet.picture.png.len() <= PICTURE_BYTES_MAX, "{size:?}");
    let ends = |cell: &SheetCell| {
        let PictureRect { x, y, width, height } = cell.rect;
        (u32::from(x) + u32::from(width), u32::from(y) + u32::from(height))
    };
    assert!(sheet.cells.iter().map(ends).all(|(right, below)| right <= size.width && below < size.height));
}

#[test]
fn a_frame_is_the_one_that_shows_at_the_time_and_tells_when_it_begins() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = greys(folder.path(), &[]);
    assert_eq!(frame_at(&clip, clip_time(0), 0), (0, None));
    assert_eq!(frame_at(&clip, clip_time(at(7)), 7), (at(7), None), "its first moment");
    assert_eq!(frame_at(&clip, clip_time(at(6) + 20_000_000), 6), (at(6), None), "in the midst of it");
    let small = FileReader.frame(&clip, clip_time(at(7)), Percent::new(50)).expect("a frame").picture;
    assert_eq!((small.size.width, small.size.height, small.size.scale), (32, 16, Percent::new(50)));
    assert_eq!(small.about.title.as_str(), "Timeline: motor");
    assert!(small.about.widgets.is_empty() && small.about.timelines.is_empty());
    let past = FileReader.frame(&clip, clip_time(2 * SECOND), Percent::new(100));
    assert_eq!(past.err(), Some(VideoError::NoSuchTime));
}

#[test]
fn a_session_time_finds_its_frame_after_a_jump_and_in_a_slow_film() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (first, second) = (10_000_000_000, 50_000_000_000);
    let clip = greys(folder.path(), &[stretch(0, first, (1, 3)), stretch(at(31), second, (2, 1))]);
    for number in 0..31 {
        // the playhead a film at a third of the speed is drawn with: rounded down
        let playhead = first + (at(number) / 3) as i64;
        let (_, told) = frame_at(&clip, ClipTime::Session(session(playhead)), number);
        assert_eq!(told, Some(session(playhead)), "frame {number}");
    }
    for number in 31..2 * RATE {
        let playhead = second + 2 * (at(number) - at(31)) as i64;
        let found = frame_at(&clip, ClipTime::Session(session(playhead)), number);
        assert_eq!(found, (at(number), Some(session(playhead))), "frame {number}");
    }
    let between = FileReader.frame(&clip, ClipTime::Session(session(20_000_000_000)), Percent::new(100));
    assert_eq!(between.err(), Some(VideoError::NoSuchTime), "the playhead jumped over it");
}

#[test]
fn a_sheet_keeps_the_order_asked_and_each_cell_shows_its_frame() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = greys(folder.path(), &[stretch(0, -SECOND.cast_signed(), (1, 1))]);
    let numbers = [40, 3, 40, 0, 41, 59];
    let times = numbers.map(|number| clip_time(at(number) + 1_000_000)).to_vec();
    let sheet = FileReader.sheet(&clip, &asked(times), 800).expect("a sheet");
    is_within(&sheet);
    assert_eq!(sheet.picture.size.width, 800);
    assert_eq!(sheet.cells.len(), numbers.len());
    let seen = Seen::new(&sheet.picture);
    for (cell, number) in sheet.cells.iter().zip(numbers) {
        shows_frame(&seen, cell.rect, number);
        assert_eq!((cell.rect.width, cell.rect.height), (64, 32), "none is made larger");
        let off = cell.at.get().abs_diff(at(number));
        assert!(off < 12_000, "frame {number} begins there, to a tick of the film's clock: {off} ns");
        assert_eq!(cell.playhead, Some(session(cell.at.get() as i64 - SECOND as i64)));
        let (left, below) = (usize::from(cell.rect.x), usize::from(cell.rect.y + cell.rect.height));
        assert!(seen.has_ink(below + 2..below + 18, left..left + 64), "its time stands below it");
    }
    assert!(seen.has_ink(8..27, 8..200), "the title heads it");
}

#[test]
fn a_sheet_100_wide_has_a_frame_a_row_with_its_time() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = greys(folder.path(), &[]);
    let sheet = FileReader.sheet(&clip, &SheetTimesOwned::Even(Count::new(5)), 100).expect("a sheet");
    is_within(&sheet);
    let seen = Seen::new(&sheet.picture);
    assert_eq!(seen.width, 100);
    let mut last = 0;
    for cell in sheet.cells.iter() {
        assert!(cell.rect.y >= last, "one below the other");
        let below = usize::from(cell.rect.y + cell.rect.height);
        assert!(seen.has_ink(below + 1..below + 13, 8..92), "its time stands below it");
        last = cell.rect.y + cell.rect.height;
    }
    shows_frame(&seen, sheet.cells[4].rect, 59);
}

/// A frame whose pixels follow no pattern: its PNG is about as long as they are.
fn noise(number: u64) -> Vec<u8> {
    let mut state = number as u32 + 1;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state.to_be_bytes()[0]
    };
    (0..1920 * 1080).flat_map(|_| [next(), next(), next(), 255]).collect()
}

#[test]
fn pictures_of_a_large_film_stay_within_the_limits_of_a_picture() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = filmed(folder.path(), [1920, 1080], 3, &[], noise);
    let sheet = FileReader.sheet(&clip, &SheetTimesOwned::Even(Count::new(24)), 1600).expect("a sheet");
    is_within(&sheet);
    assert_eq!(sheet.cells.len(), 24);
    let frame = FileReader.frame(&clip, clip_time(0), Percent::new(100)).expect("a frame").picture;
    assert!(frame.png.len() <= PICTURE_BYTES_MAX);
    assert!(frame.size.width < 1920, "it was drawn smaller: {:?}", frame.size);
    assert_eq!(frame.size.width * 9, frame.size.height * 16, "its shape stays");
}

#[test]
fn a_file_that_is_gone_cut_off_or_lies_is_an_error() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = greys(folder.path(), &[]);
    let whole = std::fs::read(&clip.file).expect("the film");
    let is_refused = |what: &str| {
        let frame = FileReader.frame(&clip, clip_time(SECOND), Percent::new(100));
        assert_eq!(frame.err(), Some(VideoError::NotWritten), "{what}");
        let sheet = FileReader.sheet(&clip, &SheetTimesOwned::Even(Count::new(3)), 400);
        assert_eq!(sheet.err(), Some(VideoError::NotWritten), "{what}");
    };
    std::fs::write(&clip.file, &whole[..whole.len() / 2]).expect("written");
    is_refused("cut off");
    // the sides stand 24 bytes behind the head of the description of the pictures
    let mut large = whole.clone();
    let heads: Vec<usize> = (0..whole.len() - 32).filter(|at| whole[*at..].starts_with(b"avc1\0\0\0\0\0\0\0\x01")).collect();
    assert!(!heads.is_empty(), "the film describes its pictures");
    for head in heads {
        large[head + 28..head + 32].fill(0xff);
    }
    std::fs::write(&clip.file, large).expect("written");
    is_refused("a false size");
    std::fs::write(&clip.file, b"no film").expect("written");
    is_refused("no film");
    std::fs::remove_file(&clip.file).expect("removed");
    is_refused("gone");
}

#[test]
fn the_fake_and_the_film_answer_the_same_times() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let clip = greys(folder.path(), &[stretch(0, 0, (1, 1)), stretch(at(30), 9_000_000_000, (1, 1))]);
    let times = vec![
        clip_time(at(29)),
        clip_time(0),
        ClipTime::Session(session(9_000_000_000)),
        ClipTime::Session(session(at(10) as i64)),
        clip_time(at(45)),
    ];
    for time in &times {
        let [real, fake] = [
            FileReader.frame(&clip, *time, Percent::new(100)),
            FakeReader.frame(&clip, *time, Percent::new(100)),
        ]
        .map(|frame| frame.map(|frame| (frame.at, frame.playhead)));
        assert!(real.is_ok(), "{time:?}");
        assert_eq!(real, fake, "{time:?}");
    }
    let told = |sheet: Result<SheetOwned, VideoError>| {
        let cells = sheet.expect("a sheet").cells;
        cells.iter().map(|cell| (cell.at, cell.playhead)).collect::<Vec<_>>()
    };
    let times = asked(times);
    assert_eq!(told(FileReader.sheet(&clip, &times, 400)), told(FakeReader.sheet(&clip, &times, 400)));
    let past = asked(vec![clip_time(0), clip_time(2 * SECOND)]);
    assert_eq!(FileReader.sheet(&clip, &past, 400).err(), Some(VideoError::NoSuchTime));
    assert_eq!(FakeReader.sheet(&clip, &past, 400).err(), Some(VideoError::NoSuchTime));
}
