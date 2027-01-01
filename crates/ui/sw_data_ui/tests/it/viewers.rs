//! Files shown: what a person reads, clicks and types in each viewer, over files made here.

use crate::tiles::{at, shown};
use egui::{Key, OutputCommand};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_image::encode_jpeg;
use eventfull_picture::{Picture, PixelFormat, Plane, YuvColour};
use std::sync::{Arc, Mutex};
use sw_data_ui::{FileSource, FileView, OpenFile};
use sw_plot_ui::Reader;
use sw_session_host::{HeldTasks, Tasks, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_si::Bytes;

const GIB: u64 = 1 << 30;

/// What a file of the tests holds.
enum Content {
    Is(Vec<u8>),
    /// 2 GiB, each byte the number of its 64 KiB, cut to 8 bits.
    TwoGib,
    /// No read of it works.
    Broken,
}

/// A file that keeps what was asked of it.
struct Fake {
    content: Content,
    /// Files beside it, by path.
    beside: Vec<(String, OpenFile)>,
    reads: Mutex<Vec<(u64, u32)>>,
    looked_up: Mutex<Vec<String>>,
}

impl Fake {
    fn new(content: Content) -> Self {
        Self {
            content,
            beside: Vec::new(),
            reads: Mutex::default(),
            looked_up: Mutex::default(),
        }
    }

    fn of(content: impl Into<Vec<u8>>) -> Self {
        Self::new(Content::Is(content.into()))
    }

    fn beside(mut self, path: &str, file: OpenFile) -> Self {
        self.beside.push((path.to_owned(), file));
        self
    }

    /// It open as `data/<name>`, and itself.
    fn open(self, name: &str, media_type: &str) -> (OpenFile, Arc<Self>) {
        let size = match &self.content {
            Content::Is(bytes) => bytes.len() as u64,
            Content::TwoGib => 2 * GIB,
            Content::Broken => 100,
        };
        let source = Arc::new(self);
        let file = OpenFile {
            at: at(&format!("data/{name}")),
            media_type: media_type.to_owned(),
            size: Bytes::new(size),
            source: Arc::clone(&source) as Arc<dyn FileSource>,
        };
        (file, source)
    }

    fn reads(&self) -> Vec<(u64, u32)> {
        self.reads.lock().expect("no test panicked with it").clone()
    }

    fn looked_up(&self) -> Vec<String> {
        self.looked_up.lock().expect("no test panicked with it").clone()
    }
}

impl FileSource for Fake {
    fn read(&self, from: Bytes<u64>, most: Bytes<u32>) -> Result<Vec<u8>, String> {
        self.reads.lock().expect("no test panicked with it").push((from.get(), most.get()));
        let end = from.get() + u64::from(most.get());
        match &self.content {
            Content::Is(bytes) => {
                let end = bytes.len().min(end as usize);
                Ok(bytes.get(from.get() as usize..end).unwrap_or_default().to_vec())
            }
            Content::TwoGib => Ok((from.get()..end.min(2 * GIB)).map(|at| (at >> 16) as u8).collect()),
            Content::Broken => Err("sector 7 can't be read".to_owned()),
        }
    }

    fn beside(&self, path: &str) -> Option<OpenFile> {
        self.looked_up.lock().expect("no test panicked with it").push(path.to_owned());
        self.beside.iter().find(|(name, _)| name == path).map(|(_, file)| file.clone())
    }
}

/// `file` in a window.
fn open(file: OpenFile) -> Harness<'static, FileView> {
    shown(|reader| FileView::new(reader, file), |view, ui| view.ui(ui))
}

/// The text `text` as a file of `media_type`, in a window.
fn open_text(text: impl Into<Vec<u8>>, media_type: &str) -> Harness<'static, FileView> {
    open(Fake::of(text).open("file", media_type).0)
}

/// Presses `key` with the pointer on the view called `name`.
fn press(h: &mut Harness<'static, FileView>, name: &str, key: Key) {
    let on = h.get_by_label(name).rect().center();
    h.hover_at(on);
    h.run_steps(1);
    h.key_press(key);
    h.run_steps(6);
}

fn has(h: &Harness<'static, FileView>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The whole text of the label that holds `text`.
fn text_with(h: &Harness<'static, FileView>, text: &str) -> String {
    h.get_by_label_contains(text).accesskit_node().value().unwrap_or_default()
}

/// A gray JPEG of `width` by `height`.
fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let data = vec![90; width as usize * height as usize];
    let plane = Plane { data, stride: width };
    let picture = Picture::new(width, height, PixelFormat::Gray, YuvColour::default(), vec![plane]).expect("a picture");
    encode_jpeg(&picture, 60).expect("it encodes")
}

/// The head of a PNG that says `width` by `height`, and no pixels.
fn png_head(width: u32, height: u32) -> Vec<u8> {
    let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    head
}

#[test]
fn the_viewer_goes_by_the_media_type_and_never_by_the_name() {
    let h = open(Fake::of("only text").open("plot.png", "text/plain").0);
    assert!(has(&h, "only text"));
    let h = open(Fake::of(jpeg(40, 30)).open("notes.md", "image/jpeg").0);
    h.get_by_label("notes.md");
    assert!(!has(&h, "Offset"));
}

#[test]
fn a_kind_without_a_viewer_says_so_and_shows_its_bytes() {
    let h = open_text("%PDF-1.7", "application/pdf");
    h.get_by_label_contains("No viewer shows application/pdf");
    h.get_by_label_contains("%PDF-1.7");
}

#[test]
fn an_odd_media_type_and_an_empty_file_are_sentences() {
    let h = open_text("", "a\u{202e}b");
    h.get_by_label_contains(r"a\u{202e}b");
    h.get_by_label("This file is empty.");
}

#[test]
fn a_file_with_a_viewer_shows_its_bytes_on_a_click_and_its_content_again() {
    let mut h = open_text("hello", "text/plain");
    h.get_by_label("Show the bytes").click();
    h.run_steps(4);
    h.get_by_label_contains("68 65 6c 6c 6f");
    h.get_by_label("Show the content").click();
    h.run_steps(4);
    assert!(!has(&h, "68 65 6c 6c 6f"));
    h.get_by_label_contains("hello");
}

#[test]
fn a_file_that_cannot_be_read_is_a_sentence_in_every_viewer() {
    for media_type in ["image/png", "text/plain", "text/markdown", "application/zip"] {
        let (file, source) = Fake::new(Content::Broken).open("file", media_type);
        let mut h = open(file);
        h.get_by_label_contains("sector 7 can't be read");
        let before = source.reads().len();
        h.run_steps(5);
        assert_eq!(source.reads().len(), before, "{media_type}: no frame tries again by itself");
        h.get_by_label("Read again").click();
        h.run_steps(4);
        assert!(source.reads().len() > before, "{media_type}: the click does");
        h.get_by_label_contains("sector 7 can't be read");
    }
}

#[test]
fn a_small_picture_opens_by_itself() {
    let h = open(Fake::of(jpeg(64, 48)).open("plot.jpg", "image/jpeg").0);
    let size = h.get_by_label("plot.jpg").rect().size();
    assert!((size.x - 64.0).abs() < 1.0, "never larger than it is: {size:?}");
}

#[test]
fn a_picture_past_16_mib_of_pixels_waits_for_a_click() {
    let (file, source) = Fake::of(jpeg(2_200, 2_000)).open("large.jpg", "image/jpeg");
    let mut h = open(file);
    h.input_mut().max_texture_side = Some(8_192);
    h.run_steps(3);
    h.get_by_label_contains("large.jpg has 2200 × 2000 px, which take 16.8 MiB of memory");
    assert_eq!(source.reads().len(), 1, "its head alone was read: {:?}", source.reads());
    h.get_by_label("Show it").click();
    h.run_steps(4);
    assert!(h.query_by_label("Show it").is_none());
    let size = h.get_by_label("large.jpg").rect().size();
    assert!(size.x > 100.0, "it is there: {size:?}");
    assert!(size.x <= 900.0, "made to fit: {size:?}");
}

#[test]
fn a_picture_past_8192_px_a_side_never_opens_and_says_why() {
    let (file, source) = Fake::of(png_head(9_000, 10)).open("wide.png", "image/png");
    let mut h = open(file);
    h.get_by_label_contains("wide.png has 9000 × 10 px");
    h.get_by_label("Show it").click();
    h.run_steps(3);
    assert_eq!(source.reads().len(), 1, "a button that is off reads nothing");
    h.get_by_label("Show it").hover();
    h.run_steps(60);
    assert!(has(&h, "a side has more than 8192 px"), "its card says why");
}

#[test]
fn a_photo_that_is_to_be_turned_says_so() {
    let mut photo = jpeg(40, 30);
    let notes = b"\xff\xe1\0\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    photo.splice(2..2, notes.iter().copied());
    let h = open(Fake::of(photo).open("setup.jpg", "image/jpeg").0);
    h.get_by_label("setup.jpg");
    h.get_by_label_contains("The camera noted that this picture is to be turned.");
    let h = open(Fake::of(jpeg(40, 30)).open("setup.jpg", "image/jpeg").0);
    assert!(!has(&h, "to be turned"));
}

#[test]
fn a_picture_that_is_damaged_is_a_sentence() {
    let h = open(Fake::of(png_head(20, 10)).open("cut.png", "image/png").0);
    h.get_by_label_contains("cut.png can't be shown");
}

#[test]
fn no_frame_reads_or_decodes_a_picture() {
    let held = Arc::new(HeldTasks::new("sw-data-read", Arc::new(Threads)));
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let (file, source) = Fake::of(jpeg(64, 48)).open("plot.jpg", "image/jpeg");
    let reader = Reader::new(runtime, Arc::clone(&held) as Arc<dyn Tasks>);
    let mut h = shown(|_| FileView::new(reader, file), |view, ui| view.ui(ui));
    manual.settle();
    h.run_steps(5);
    h.get_by_label("Reading the picture");
    assert!(source.reads().is_empty(), "the frames read nothing while the thread is held");
    futures_lite::future::block_on(held.take().expect("a read runs"));
    manual.settle();
    h.run_steps(2);
    h.get_by_label("plot.jpg");
    assert!(!held.has_held(), "the thread decoded it too: nothing is left to do");
}

#[test]
fn bytes_show_their_offset_their_numbers_and_their_letters() {
    let h = open_text(b"0123456789abcdefA\x00z".to_vec(), "application/octet-stream");
    h.get_by_label_contains("Offset");
    let row = text_with(&h, "00000010");
    assert!(row.contains("41 00 7a"), "{row}");
    assert!(row.ends_with("A.z"), "{row}");
}

#[test]
fn two_gib_of_bytes_are_read_by_the_page_and_drawn_by_the_row() {
    let (file, source) = Fake::new(Content::TwoGib).open("dump.bin", "application/octet-stream");
    let mut h = open(file);
    assert_eq!(source.reads(), [(0, 65_536)], "one page, whatever the length");
    assert!(h.query_all_by_label_contains("00 00 00 00").count() < 60, "the rows in view alone");
    press(&mut h, "Bytes of dump.bin", Key::End);
    let row = text_with(&h, "7ffffff0");
    assert!(row.contains("ff ff ff ff"), "the last page: {row}");
    let last_at = |h: &Harness<'static, FileView>| h.get_by_label_contains("7fffffe0").rect().top();
    let before = last_at(&h);
    press(&mut h, "Bytes of dump.bin", Key::ArrowUp);
    let moved = last_at(&h) - before;
    let height = h.get_by_label_contains("7fffffd0").rect().top() - before;
    assert!((moved - 16.0).abs() < 8.0 && height.abs() < 1.0, "one row at the very end: {moved}, {height}");
    press(&mut h, "Bytes of dump.bin", Key::Home);
    h.get_by_label_contains("00000000  00");
    assert!(source.reads().len() <= 4, "{:?}", source.reads());
    assert!(source.reads().iter().all(|(_, most)| *most == 65_536));
}

#[test]
fn the_keys_move_the_bytes_by_the_row_and_by_the_page() {
    let mut h = open(Fake::new(Content::TwoGib).open("dump.bin", "application/octet-stream").0);
    press(&mut h, "Bytes of dump.bin", Key::ArrowDown);
    assert!(!has(&h, "00000000  "));
    h.get_by_label_contains("00000010  ");
    press(&mut h, "Bytes of dump.bin", Key::PageDown);
    assert!(!has(&h, "00000010  "));
    press(&mut h, "Bytes of dump.bin", Key::PageUp);
    h.get_by_label_contains("00000010  ");
    press(&mut h, "Bytes of dump.bin", Key::ArrowUp);
    h.get_by_label_contains("00000000  ");
}

#[test]
fn odd_and_direction_characters_of_a_text_are_marked() {
    let h = open_text("safe\u{202e}exe\nzero\u{200b}width\n", "text/plain");
    h.get_by_label_contains(r"safe\u{202e}exe");
    h.get_by_label_contains(r"zero\u{200b}width");
}

#[test]
fn a_long_line_is_cut_with_a_mark() {
    let h = open_text(format!("{}\nshort\n", "x".repeat(200_000)), "text/plain");
    let line = text_with(&h, "xxxx");
    assert!(line.ends_with('…'));
    assert!(line.len() < 1_000, "laid out as far as a tile shows it: {}", line.len());
    h.get_by_label_contains("short");
}

#[test]
fn a_text_that_is_no_utf_8_says_so() {
    let h = open_text(b"caf\xe9\n".to_vec(), "text/plain");
    h.get_by_label_contains("This text is not all UTF-8");
    h.get_by_label_contains(r"caf\x{e9}");
    let h = open_text(b"\xff\xfea\0b\0".to_vec(), "text/plain");
    h.get_by_label_contains("This text is UTF-16, not UTF-8");
    h.get_by_label_contains("ff fe 61 00 62 00");
}

#[test]
fn a_long_text_is_read_part_by_part_and_its_keys_reach_both_ends() {
    let text: String = (0..60_000).map(|number| format!("line {number};\n")).collect();
    let (file, source) = Fake::of(text).open("log.txt", "text/plain");
    let mut h = open(file);
    h.get_by_label_contains("line 0;");
    h.get_by_label_contains("Part 1 of 2");
    assert_eq!(source.reads().len(), 1);
    press(&mut h, "Text of log.txt", Key::End);
    h.get_by_label_contains("line 59999;");
    h.get_by_label_contains("Part 2 of 2");
    press(&mut h, "Text of log.txt", Key::Home);
    h.get_by_label_contains("line 0;");
    press(&mut h, "Text of log.txt", Key::PageDown);
    assert!(!has(&h, "line 0;"));
    press(&mut h, "Text of log.txt", Key::PageUp);
    press(&mut h, "Text of log.txt", Key::ArrowDown);
    assert!(!has(&h, "line 0;"));
    h.get_by_label_contains("line 1;");
    press(&mut h, "Text of log.txt", Key::ArrowUp);
    h.get_by_label("Later").click();
    h.run_steps(4);
    h.get_by_label_contains("Part 2 of 2");
    press(&mut h, "Text of log.txt", Key::ArrowUp);
    h.get_by_label_contains("Part 1 of 2");
}

#[test]
fn the_end_of_a_text_is_never_an_empty_page() {
    let text = format!("{}{}\n", format!("{}\n", "a".repeat(99)).repeat(5_242), "b".repeat(200));
    let mut h = open(Fake::of(text).open("log.txt", "text/plain").0);
    press(&mut h, "Text of log.txt", Key::End);
    h.get_by_label_contains("Part 2 of 2");
    h.get_by_label_contains("bbbb");
    h.get_by_label_contains("No line begins in this part.");
}

/// A note with one of each thing it can hold.
const NOTE: &str = "# Sweep\n\nTaken *twice*, **checked** once, see [the sheet](https://example.com/sheet?a=1).\n\n\
    - first\n  1. inner\n- [x] done\n\n> a quote\n\n```\nlet a = 1;\n```\n\n| gain | phase |\n|---|---|\n| 3 dB | 45° |\n\n\
    ---\n\n<b>raw</b>\n";

#[test]
fn a_note_is_drawn_and_its_html_is_text() {
    let mut h = open_text(NOTE, "text/markdown");
    for text in ["Sweep", "first", "1.", "inner", "[x]", "a quote", "let a = 1;", "gain", "45°"] {
        h.get_by_label(text);
    }
    h.get_by_label_contains("<b>raw</b>");
    h.snapshot_options("data_note", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_link_shows_its_address_opens_nothing_and_is_given_to_the_caller() {
    let mut h = open_text(NOTE, "text/markdown");
    assert_eq!(h.state_mut().take_link(), None);
    h.get_by_label("the sheet").hover();
    h.run_steps(60);
    h.get_by_label_contains("https://example.com/sheet?a=1");
    h.get_by_label("the sheet").click();
    for _ in 0..3 {
        h.run_steps(1);
        let commands = &h.output().platform_output.commands;
        assert!(!commands.iter().any(|command| matches!(command, OutputCommand::OpenUrl(_))));
    }
    assert_eq!(h.state_mut().take_link().as_deref(), Some("https://example.com/sheet?a=1"));
    assert_eq!(h.state_mut().take_link(), None, "each click once");
}

#[test]
fn a_picture_of_a_note_comes_from_beside_it() {
    let picture = Fake::of(jpeg(64, 48)).open("my plot.jpg", "image/jpeg").0;
    let (file, source) = Fake::of("![the plot](my%20plot.jpg)")
        .beside("my plot.jpg", picture)
        .open("note.md", "text/markdown");
    let h = open(file);
    h.get_by_label("the plot");
    assert_eq!(source.looked_up(), ["my%20plot.jpg", "my plot.jpg"]);
}

#[test]
fn a_picture_from_the_web_is_not_loaded_nor_looked_up() {
    let note = "![a](https://example.com/a.png)\n\n![b](//example.com/b.png)\n\n![c](file:///c.png)\n\n\
        ![d](%5C%5Chost%5Cd.png)\n\n![e](%2F%2Fhost/e.png)\n\n![f](https%3A//host/f.png)\n";
    let (file, source) = Fake::of(note).open("note.md", "text/markdown");
    let h = open(file);
    h.get_by_label_contains("https://example.com/a.png");
    h.get_by_label_contains("//example.com/b.png");
    h.get_by_label_contains("file:///c.png");
    h.get_by_label_contains("https%3A//host/f.png");
    assert!(source.looked_up().is_empty());
}

#[test]
fn a_picture_that_is_not_there_is_a_sentence() {
    let h = open_text("![a](gone.png)", "text/markdown");
    h.get_by_label_contains("The picture gone.png is not beside this note in the project.");
}

#[test]
fn a_chain_of_notes_ends_at_the_first() {
    let (last, last_source) = Fake::of("![again](first.md)").open("second.md", "text/markdown");
    let (file, source) = Fake::of("![next](second.md)").beside("second.md", last).open("first.md", "text/markdown");
    let mut h = open(file);
    h.run_steps(10);
    h.get_by_label_contains("second.md is no PNG or JPEG picture but text/markdown");
    assert_eq!(source.reads().len(), 1);
    assert!(last_source.reads().is_empty(), "the note it names is not even read");
}

#[test]
fn a_note_that_is_too_long_shows_as_text_and_says_so() {
    let h = open_text("# head\n\n".repeat(40_000), "text/markdown");
    h.get_by_label_contains("It is shown as text.");
    h.get_by_label("Text of file");
}

#[test]
fn the_end_of_a_note_stays_in_view_when_a_picture_near_it_comes_in() {
    let lines: String = (0..200).map(|number| format!("paragraph {number}.\n\n")).collect();
    let picture = Fake::of(jpeg(300, 200)).open("plot.jpg", "image/jpeg").0;
    let note = format!("{lines}![the plot](plot.jpg)\n\nlast words\n");
    let mut h = open(Fake::of(note).beside("plot.jpg", picture).open("file", "text/markdown").0);
    press(&mut h, "Note file", Key::End);
    let words = h.get_by_label("last words").rect();
    let picture = h.get_by_label("the plot").rect();
    assert!(picture.height() > 100.0, "the picture is there: {picture:?}");
    assert!(words.bottom() <= 600.0, "the end is still in view: {words:?}");
}

#[test]
fn a_picture_is_as_large_far_down_in_a_note_as_at_its_top() {
    let lines: String = (0..200).map(|number| format!("paragraph {number}.\n\n")).collect();
    let size_in = |note: String, key: Key| {
        let picture = Fake::of(jpeg(300, 200)).open("plot.jpg", "image/jpeg").0;
        let mut h = open(Fake::of(note).beside("plot.jpg", picture).open("file", "text/markdown").0);
        press(&mut h, "Note file", key);
        h.get_by_label("the plot").rect().size()
    };
    let at_top = size_in(format!("![the plot](plot.jpg)\n\n{lines}"), Key::Home);
    let far_down = size_in(format!("{lines}![the plot](plot.jpg)\n"), Key::End);
    assert!(at_top.y > 100.0, "{at_top:?}");
    assert!((at_top - far_down).length() < 1.0, "{at_top:?} at the top, {far_down:?} far down");
}

/// Each frame lays out what is in view and a few blocks more, never all of a long note.
#[test]
fn no_frame_lays_out_a_whole_note() {
    let note: String = (0..2_000).map(|number| format!("paragraph {number}.\n\n")).collect();
    let file = Fake::of(note).open("file", "text/markdown").0;
    let most = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = std::rc::Rc::clone(&most);
    let mut h = shown(
        |reader| FileView::new(reader, file),
        move |view, ui| {
            let before = ui.ctx().fonts(|fonts| fonts.num_galleys_in_cache());
            view.ui(ui);
            let after = ui.ctx().fonts(|fonts| fonts.num_galleys_in_cache());
            seen.set(seen.get().max(after.saturating_sub(before)));
        },
    );
    h.run_steps(30);
    assert!((1..400).contains(&most.get()), "{} texts laid out in one frame", most.get());
}

#[test]
fn the_end_of_a_note_is_reached_after_its_text_grew() {
    let note: String = (0..300).map(|number| format!("paragraph {number}.\n\n")).collect();
    let mut h = open_text(note, "text/markdown");
    h.set_pixels_per_point(1.5);
    h.ctx.all_styles_mut(|style| style.spacing.interact_size.y += 12.0);
    h.run_steps(2);
    press(&mut h, "Note file", Key::End);
    let words = h.get_by_label("paragraph 299.").rect();
    assert!(words.bottom() <= 600.0, "{words:?}");
}

#[test]
fn the_keys_reach_both_ends_of_a_note_and_only_what_is_in_view_is_drawn() {
    let note: String = (0..300).map(|number| format!("paragraph {number}.\n\n")).collect();
    let mut h = open_text(note, "text/markdown");
    h.run_steps(10);
    h.get_by_label("paragraph 0.");
    assert!(!has(&h, "paragraph 299."));
    press(&mut h, "Note file", Key::End);
    h.get_by_label("paragraph 299.");
    assert!(!has(&h, "paragraph 0."));
    press(&mut h, "Note file", Key::PageUp);
    assert!(!has(&h, "paragraph 299."));
    press(&mut h, "Note file", Key::Home);
    h.get_by_label("paragraph 0.");
    press(&mut h, "Note file", Key::PageDown);
    assert!(!has(&h, "paragraph 0."));
}
