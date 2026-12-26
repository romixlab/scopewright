//! Files and pasted tables taken in.
//!
//! The other side of an import is [serve] on a thread over real pipes, or a stand-in that misbehaves. The program itself
//! is tested in `sw_worker`.

use core::ops::ControlFlow;
use eventfull_dataset::{Cell, Columns, Conditions, HeldTable, Role, TableSource, Values};
use std::io::{self, Cursor, Read, Write};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use sw_data::import::message::{AnswerOwned, CellsOwned, OutcomeOwned, PIECE_MAX, RequestOwned, VERSION};
use sw_data::import::{FileChange, ImportError, Imported, Importer, Report, SinkError, Step, TableSink, serve};
use sw_data_api::{CsvChoicesOwned, CsvKind, CsvSeparator, GuessOf};
use sw_import_csv::{BLOCK_CELLS_MAX, CsvError};
use sw_link::frame;
use ww_api::prelude::*;
use ww_si::{Bytes, Count, Index, Millis, Minutes};

const TEXT: &str = "load (A),loss (W)\n0.5,0.21\n1,0.34\n1.5,0.6\n";

/// The tables that are listed, and how many blocks came for any.
#[derive(Clone, Default)]
struct Shelf {
    listed: Arc<Mutex<Vec<HeldTable>>>,
    blocks: Arc<Mutex<usize>>,
}

impl Shelf {
    fn sink(&self) -> Keeps {
        Keeps {
            shelf: self.clone(),
            columns: Columns::default(),
            cells: Vec::new(),
            table: None,
        }
    }

    fn listed(&self) -> Vec<HeldTable> {
        self.listed.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn blocks(&self) -> usize {
        *self.blocks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps a table in memory until it is listed.
struct Keeps {
    shelf: Shelf,
    columns: Columns,
    cells: Vec<Values>,
    /// It, once it is whole.
    table: Option<HeldTable>,
}

impl TableSink for Keeps {
    type Kept = HeldTable;

    fn begin(&mut self, columns: &Columns) -> Result<(), SinkError> {
        self.columns = columns.clone();
        self.cells = columns.iter().map(|column| Values::of(&column.kind)).collect();
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        Ok(None)
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        *self.shelf.blocks.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        for (all, more) in self.cells.iter_mut().zip(&cells) {
            assert!(all.extend_from(more, 0..more.len()), "a block of the column's kind");
        }
        Ok(())
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        let cells = std::mem::take(&mut self.cells);
        self.table = Some(HeldTable::new(self.columns.clone(), Conditions::default(), cells)?);
        Ok(())
    }

    fn list(tables: &mut [Self]) -> Result<(), SinkError> {
        for Self { shelf, table, .. } in tables {
            shelf.listed.lock().unwrap_or_else(PoisonError::into_inner).extend(table.clone());
        }
        Ok(())
    }

    fn kept(self) -> HeldTable {
        self.table.expect("it is whole")
    }
}

/// Counts the cells and keeps none, on a disk with this much room.
#[derive(Default)]
struct Disk {
    room: Option<u64>,
    written: Arc<Mutex<u64>>,
}

impl TableSink for Disk {
    type Kept = ();

    fn begin(&mut self, _columns: &Columns) -> Result<(), SinkError> {
        Ok(())
    }

    fn room(&mut self) -> Result<Option<Bytes<u64>>, SinkError> {
        let written = *self.written.lock().unwrap();
        Ok(self.room.map(|room| Bytes::new(room.saturating_sub(written))))
    }

    fn append(&mut self, cells: Vec<Values>) -> Result<(), SinkError> {
        let all: usize = cells.iter().map(Values::len).sum();
        assert!(all <= BLOCK_CELLS_MAX, "a block of {all} cells");
        *self.written.lock().unwrap() += 8 * all as u64;
        Ok(())
    }

    fn whole(&mut self, _report: &Report) -> Result<(), SinkError> {
        Ok(())
    }

    fn list(_tables: &mut [Self]) -> Result<(), SinkError> {
        Ok(())
    }

    fn kept(self) {}
}

/// The real reader, on a thread instead of in a process.
fn serving() -> Importer {
    Importer::played_by(|mut hears, mut says| {
        serve(&mut hears, &mut says).ok();
    })
}

/// A process that answers each request with what `say` makes of it.
fn liar(say: impl Fn(&RequestOwned) -> Vec<AnswerOwned> + Send + Sync + 'static) -> Importer {
    Importer::played_by(move |mut hears, mut says| {
        while let Ok(Some(message)) = frame::read(&mut hears) {
            let request = RequestOwned::from_ww_bytes_owned(&message).expect("the app speaks well");
            for answer in say(&request) {
                let bytes = answer.to_ww_bytes_owned().expect("an answer to send");
                if frame::write(&mut says, &bytes).is_err() {
                    return;
                }
            }
        }
    })
}

fn guessed(text: &str) -> CsvChoicesOwned {
    Importer::in_place().preview(text.as_bytes(), true, None).expect("a table").choices
}

fn len_of(text: &str) -> Bytes<u64> {
    Bytes::new(text.len() as u64)
}

/// Takes `text` in as `choices` say.
fn take(importer: &Importer, text: &str, choices: CsvChoicesOwned) -> Result<Imported<HeldTable>, ImportError> {
    let import = importer.start(Cursor::new(text.to_owned()), len_of(text), choices, Shelf::default().sink())?;
    import.run(|_| ControlFlow::Continue(()))
}

/// The error of taking [TEXT] in with `importer`; nothing may be listed then.
fn fails(importer: &Importer) -> ImportError {
    let shelf = Shelf::default();
    let import = importer.start(Cursor::new(TEXT), len_of(TEXT), guessed(TEXT), shelf.sink()).expect("it starts");
    let error = import.run(|_| ControlFlow::Continue(())).expect_err("no table comes of it");
    assert!(shelf.listed().is_empty(), "half a table is listed");
    error
}

fn block(first: u64, rows: u32, numbers: Vec<f64>) -> AnswerOwned {
    AnswerOwned::Block {
        cells: CellsOwned {
            first: Index::new(first),
            rows: Count::new(rows),
            numbers: MaxLen::new(numbers).expect("a short block"),
            dates: MaxLen::default(),
            texts: MaxLen::default(),
        },
    }
}

fn outcome(rows: u64) -> OutcomeOwned {
    OutcomeOwned {
        rows: Count::new(rows),
        missing: Count::new(0),
        refused: Count::new(0),
        first_refused: MaxLen::default(),
        short: Count::new(0),
        long: Count::new(0),
        without_zone: Count::new(0),
        not_text: Bytes::new(0),
        first_not_text: None,
    }
}

/// What an honest process says to a request, but `cells` for the piece and `report` at the end.
fn answers(request: &RequestOwned, cells: Vec<AnswerOwned>, report: OutcomeOwned) -> Vec<AnswerOwned> {
    match request {
        RequestOwned::Start { .. } => vec![AnswerOwned::Ready],
        RequestOwned::Piece { bytes } => {
            let took = AnswerOwned::Took { total: Bytes::new(bytes.len() as u64) };
            cells.into_iter().chain([took]).collect()
        }
        _ => vec![AnswerOwned::Whole { report }],
    }
}

/// Lines of 16 bytes, `000000041,41.50`, as many as asked for, made as they are read; it counts what it gave.
struct Lines {
    at: u64,
    end: u64,
    given: Arc<Mutex<u64>>,
}

const LINE_LEN: u64 = 16;
const LINES_HEAD: &str = "step,power (W)\n";

impl Read for Lines {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let mut done = 0;
        while done < into.len() && self.at < self.end {
            let n = self.at / LINE_LEN;
            let line = format!("{n:09},{:02}.50\n", n % 100);
            let rest = &line.as_bytes()[(self.at % LINE_LEN) as usize..];
            let len = rest.len().min(into.len() - done);
            into[done..done + len].copy_from_slice(&rest[..len]);
            done += len;
            self.at += len as u64;
        }
        *self.given.lock().unwrap() += done as u64;
        Ok(done)
    }
}

/// A made-up file of `lines` lines, its length, and the count of bytes it gave.
fn made(lines: u64) -> (impl Read, Bytes<u64>, Arc<Mutex<u64>>) {
    let given = Arc::<Mutex<u64>>::default();
    let end = lines * LINE_LEN;
    let source = Cursor::new(LINES_HEAD).chain(Lines { at: 0, end, given: Arc::clone(&given) });
    (source, Bytes::new(LINES_HEAD.len() as u64 + end), given)
}

/// Takes a made-up file of `lines` lines in, with a cell for each number, and checks that the app never reads ahead.
fn take_made(lines: u64) {
    let (source, len, given) = made(lines);
    let written = Arc::default();
    let sink = Disk { room: None, written: Arc::clone(&written) };
    let choices = guessed(&format!("{LINES_HEAD}000000000,00.50\n000000001,01.50\n"));
    let mut last = 0;
    let import = serving().start(source, len, choices, sink).expect("it starts");
    let imported = import.run(|progress| {
        assert_eq!(progress.of, len, "the length does not change");
        assert!(progress.read.get() >= last, "progress goes back");
        last = progress.read.get();
        let ahead = given.lock().unwrap().saturating_sub(last);
        assert!(ahead <= PIECE_MAX as u64, "{ahead} bytes are read ahead");
        ControlFlow::Continue(())
    });
    assert_eq!(imported.expect("a table").report.rows.get(), lines);
    assert!(last > len.get() / 2, "progress stands still at {last}");
    assert_eq!(*written.lock().unwrap(), lines * 2 * 8, "every cell came once");
}

#[test]
fn a_file_of_many_pieces_comes_whole_with_progress() {
    take_made(200_000);
}

#[test]
#[ignore = "DATA-6: 1 GB, run by hand"]
fn a_file_of_1_gb_comes_whole_in_bounded_memory() {
    take_made(1_000_000_000 / LINE_LEN);
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").expect("the process status");
        let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:")).expect("the peak line");
        let peak: u64 = peak.trim().trim_end_matches(" kB").parse().expect("a number of kB");
        assert!(peak < 200_000, "{peak} kB for both sides");
    }
}

#[test]
fn a_stop_in_the_middle_lists_nothing() {
    let (source, len, _) = made(200_000);
    let shelf = Shelf::default();
    let choices = guessed(&format!("{LINES_HEAD}000000000,00.50\n000000001,01.50\n"));
    let import = serving().start(source, len, choices, shelf.sink()).expect("it starts");
    let stop = |progress: sw_data::import::Progress| {
        if progress.rows.get() > 0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let error = import.run(stop).expect_err("it was stopped");
    assert!(matches!(error, ImportError::Cancelled), "{error:?}");
    assert!(shelf.blocks() > 0, "it was stopped in the middle");
    assert!(shelf.listed().is_empty(), "half a table is listed");
}

#[test]
fn an_import_dropped_between_two_steps_lists_nothing() {
    let shelf = Shelf::default();
    let mut import = Importer::in_place()
        .start(Cursor::new(TEXT), len_of(TEXT), guessed(TEXT), shelf.sink())
        .expect("it starts");
    while shelf.blocks() == 0 {
        match import.step().expect("a good file") {
            Step::Goes(next) => import = next,
            Step::Whole(_) => panic!("rows come before the end"),
        }
    }
    drop(import);
    assert!(shelf.listed().is_empty(), "half a table is listed");
}

#[test]
fn a_table_has_the_columns_and_the_cells_of_its_text() {
    let text = "I (A),Vout (V),Vout_err,gain,note\n0.1,3.3,0.01,7,fine\n0.2,3.2,0.02,oops,\n0.3,3.1,0.03,8,\n";
    let mut choices = guessed(text);
    choices.columns[3].kind = CsvKind::Number;
    choices.columns[3].role = sw_data_api::ColumnRoleOwned::Measured;
    choices.columns[3].unit = MaxLen::new("blorp".to_owned()).unwrap();
    for importer in [serving(), Importer::in_place()] {
        let Imported { kept: table, report } = take(&importer, text, choices.clone()).expect("a table");
        let titles: Vec<_> = table.columns().iter().map(|column| column.title()).collect();
        assert_eq!(titles, ["I (A)", "Vout (V)", "Vout_err (V)", "gain (blorp)", "note"]);
        let roles: Vec<_> = table.columns().iter().map(|column| column.role.clone()).collect();
        let error = Role::ErrorOf("Vout".to_owned());
        assert_eq!(roles, [Role::Independent, Role::Measured, error, Role::Measured, Role::Label]);
        let places = table.columns().places();
        assert_eq!(table.cells(places[1]).unwrap().numbers().unwrap(), [3.3, 3.2, 3.1]);
        let gain = table.cells(places[3]).unwrap();
        assert_eq!((gain.get(0), gain.get(1)), (Some(Cell::Number(7.0)), Some(Cell::Missing)));
        let note = table.cells(places[4]).unwrap();
        assert_eq!((note.get(0), note.get(1)), (Some(Cell::Text("fine")), Some(Cell::Missing)));
        assert_eq!((report.rows.get(), report.refused.get(), report.missing.get()), (3, 1, 2));
        assert_eq!(report.first_refused[0].text, "oops");
        assert_eq!(report.first_refused[0].line.get(), 3, "a report counts lines from 1");
    }
}

#[test]
fn a_column_left_out_is_not_in_the_table() {
    let mut choices = guessed(TEXT);
    choices.columns[0].is_kept = false;
    let table = take(&serving(), TEXT, choices).expect("a table").kept;
    assert_eq!(table.columns().len(), 1);
    assert_eq!(table.cells(table.columns().find("loss").unwrap()).unwrap().numbers().unwrap(), [0.21, 0.34, 0.6]);
}

#[test]
fn lines_count_from_0_in_the_contract() {
    let preview = serving().preview(TEXT.as_bytes(), true, None).expect("a table");
    assert_eq!(preview.choices.head, Some(Index::new(0)));
    assert_eq!(preview.choices.first, Index::new(1));
    assert_eq!(preview.rows[0].line, Index::new(1));
    let choices = CsvChoicesOwned { first: Index::new(2), ..preview.choices };
    let corrected = serving().preview(TEXT.as_bytes(), true, Some(choices.clone())).expect("a table");
    assert_eq!(corrected.rows[0].line, Index::new(2));
    assert_eq!(corrected.rows[0].cells[0].text.as_str(), "1");
    let table = take(&serving(), TEXT, choices).expect("a table").kept;
    assert_eq!(table.row_count().get(), 2, "the import begins at the same line");
}

#[test]
fn a_guess_gives_its_reasons_and_given_choices_come_back_as_they_are() {
    let preview = serving().preview(TEXT.as_bytes(), true, None).expect("a table");
    let of: Vec<_> = preview.guesses.iter().map(|guess| guess.of).collect();
    for asked in [
        GuessOf::Separator,
        GuessOf::Head,
        GuessOf::Kind(Index::new(1)),
        GuessOf::Role(Index::new(1)),
    ] {
        assert!(of.contains(&asked), "no reason for {asked:?}");
    }
    assert!(preview.guesses.iter().all(|guess| !guess.why.is_empty()), "an empty reason: {:?}", preview.guesses);
    let mut choices = preview.choices;
    choices.utc_offset = Minutes::new(60);
    choices.columns[1].name = MaxLen::new("heat".to_owned()).unwrap();
    let again = serving().preview(TEXT.as_bytes(), true, Some(choices.clone())).expect("a table");
    assert_eq!(again.choices, choices);
    assert!(again.guesses.is_empty(), "nothing was guessed");
}

#[test]
fn choices_without_columns_have_these_guessed_under_the_rest() {
    let mut choices = guessed(TEXT);
    choices.first = Index::new(2);
    choices.utc_offset = Minutes::new(60);
    choices.columns = MaxLen::default();
    let preview = serving().preview(TEXT.as_bytes(), true, Some(choices.clone())).expect("a table");
    assert_eq!(preview.choices.columns.len(), 2);
    assert_eq!(CsvChoicesOwned { columns: MaxLen::default(), ..preview.choices.clone() }, choices);
    let is_of_a_column = |of: GuessOf| matches!(of, GuessOf::Kind(_) | GuessOf::Role(_));
    assert_eq!(preview.guesses.len(), 4);
    assert!(preview.guesses.iter().all(|guess| is_of_a_column(guess.of)), "{:?}", preview.guesses);
    let refused = Importer::in_place().start(Cursor::new(TEXT), len_of(TEXT), choices, Shelf::default().sink()).err();
    let refused = refused.expect("an import names its columns").to_string();
    assert!(refused.contains("no columns"), "{refused}");
}

#[test]
fn a_column_of_dates_is_the_column_of_times() {
    let text = "volts,when\n1.5,2026-12-25 14:00\n2.5,2026-12-25 15:00\n";
    let preview = serving().preview(text.as_bytes(), true, None).expect("a table");
    let times = preview.times.expect("a column of dates");
    assert_eq!(times.column, Index::new(1));
    assert_eq!(times.first.map(|at| at.raw()), Some(1_798_207_200_000_000_000));
    let choices = CsvChoicesOwned { utc_offset: Minutes::new(60), ..preview.choices };
    let ahead = serving()
        .preview(text.as_bytes(), true, Some(choices))
        .expect("a table")
        .times
        .expect("the same column");
    assert_eq!(ahead.first.map(|at| at.raw()), Some(1_798_203_600_000_000_000), "an hour ahead of UTC");
}

#[test]
fn seconds_since_1970_stay_dates_on_the_way() {
    let text = "time,volts\n1798207200,1.5\n1798207260,2.5\n";
    let choices = guessed(text);
    assert_eq!(choices.columns[0].kind, CsvKind::UnixSeconds);
    let table = take(&serving(), text, choices).expect("a table").kept;
    let first = table.cells(table.columns().places()[0]).unwrap().get(0);
    assert!(matches!(first, Some(Cell::Date(at)) if at.raw() == 1_798_207_200_000_000_000), "{first:?}");
}

#[test]
fn a_head_with_a_line_end_in_it_still_makes_a_table() {
    let text = "\"a\nb\",a\u{202e} b\n1,2\n3,4\n";
    let choices = guessed(text);
    let names: Vec<_> = choices.columns.iter().map(|column| column.name.as_str().to_owned()).collect();
    assert!(
        names.iter().all(|name| !name.contains(|c: char| c.is_control() || sw_api_types::is_hidden(c))),
        "{names:?}"
    );
    assert_ne!(names[0], names[1]);
    take(&serving(), text, choices).expect("a table");
}

#[test]
fn choices_the_reader_cannot_hold_are_refused_in_words() {
    let two = |mut choices: CsvChoicesOwned| {
        choices.grouping = Some(MaxLen::new("''".to_owned()).unwrap());
        choices
    };
    let later = |mut choices: CsvChoicesOwned| {
        choices.separator = CsvSeparator::Unknown(9);
        choices
    };
    let same = |mut choices: CsvChoicesOwned| {
        choices.columns[1].name = choices.columns[0].name.clone();
        choices
    };
    let cases = [
        (two(guessed(TEXT)), "digits are grouped by one character"),
        (later(guessed(TEXT)), "the separator is of a later version"),
        (same(guessed(TEXT)), "two columns are named"),
    ];
    for (choices, why) in cases {
        let error = take(&Importer::in_place(), TEXT, choices.clone()).expect_err("no table").to_string();
        assert!(error.contains(why), "{error}");
        let error = Importer::in_place()
            .preview(TEXT.as_bytes(), true, Some(choices))
            .expect_err("no preview")
            .to_string();
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn a_preview_refuses_the_columns_an_import_refuses() {
    let text = "x (V),y (V)\n1,2\n3,4\n";
    let error_of_x = |change: fn(&mut CsvChoicesOwned)| {
        let mut choices = guessed(text);
        choices.columns[1].role = sw_data_api::ColumnRoleOwned::ErrorOf(sw_data_api::ColumnNameOwned(choices.columns[0].name.clone()));
        change(&mut choices);
        choices
    };
    let good = error_of_x(|_| {});
    serving()
        .preview(text.as_bytes(), true, Some(good.clone()))
        .expect("an error of numbers in their unit");
    take(&serving(), text, good).expect("a table");
    let of_text = error_of_x(|choices| choices.columns[0].kind = CsvKind::Text);
    let other_unit = error_of_x(|choices| choices.columns[1].unit = MaxLen::new("A".to_owned()).unwrap());
    for choices in [of_text, other_unit] {
        let shown = serving().preview(text.as_bytes(), true, Some(choices.clone())).expect_err("no preview");
        let refused = take(&serving(), text, choices).expect_err("no table");
        assert!(matches!(shown, ImportError::Columns(_)), "{shown:?}");
        assert_eq!(shown.to_string(), refused.to_string());
    }
}

#[test]
fn a_guess_looks_at_the_first_65536_lines() {
    let text = "1,2\n".repeat((1 << 16) + 9);
    let preview = serving().preview(text.as_bytes(), true, None).expect("a table");
    let separator = preview.guesses.iter().find(|guess| guess.of == GuessOf::Separator).expect("a reason");
    assert!(separator.why.contains("65536 lines"), "{}", separator.why.as_str());
}

#[test]
fn a_text_that_cannot_be_read_says_why_across_the_process() {
    let empty = serving().preview(b"\n\n", true, None).expect_err("nothing in it");
    assert!(matches!(empty, ImportError::Csv(CsvError::Empty)), "{empty:?}");
    let text = "a,b\n1,2\n\"3,4\n";
    let error = take(&serving(), text, guessed("a,b\n1,2\n3,4\n")).expect_err("a quote is open");
    assert!(matches!(&error, ImportError::Csv(CsvError::OpenQuote { line }) if line.get() == 3), "{error:?}");
}

#[test]
fn a_file_that_changed_while_it_was_read_makes_no_table() {
    let start = |len: usize| {
        let shelf = Shelf::default();
        let len = Bytes::new(len as u64);
        let import = serving().start(Cursor::new(TEXT), len, guessed(TEXT), shelf.sink()).expect("it starts");
        let error = import.run(|_| ControlFlow::Continue(())).expect_err("the file changed");
        assert!(shelf.listed().is_empty(), "half a table is listed");
        error
    };
    let shorter = start(TEXT.len() + 3);
    assert!(
        matches!(shorter, ImportError::Changed(FileChange::Short { had, .. }) if had == len_of(TEXT)),
        "{shorter:?}"
    );
    let longer = start(TEXT.len() - 3);
    assert!(matches!(longer, ImportError::Changed(FileChange::Long { .. })), "{longer:?}");
}

/// Fails once all of it was read, as a source does that sees a newer date of its file.
struct Changed;

impl Read for Changed {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the file is newer"))
    }
}

#[test]
fn an_error_behind_the_last_byte_makes_no_table() {
    let shelf = Shelf::default();
    let source = Cursor::new(TEXT).chain(Changed);
    let import = serving().start(source, len_of(TEXT), guessed(TEXT), shelf.sink()).expect("it starts");
    let error = import.run(|_| ControlFlow::Continue(())).expect_err("the file changed");
    assert!(matches!(error, ImportError::Source(_)), "{error:?}");
    assert!(shelf.listed().is_empty(), "half a table is listed");
}

#[test]
fn short_rows_under_a_wide_head_stop_at_the_room_there_is() {
    let wide = |cell: &dyn Fn(usize) -> String| (0..4_096).map(cell).collect::<Vec<_>>().join(",");
    let head = wide(&|at| format!("c{at}"));
    let choices = guessed(&format!("{head}\n{0}\n{0}\n", wide(&|_| "1".to_owned())));
    // 40 KB of text that would be a table of 400 MB
    let text = format!("{head}\n{}", "1\n".repeat(12_000));
    let room = 5_000_000;
    for importer in [serving(), Importer::in_place()] {
        let written = Arc::default();
        let sink = Disk { room: Some(room), written: Arc::clone(&written) };
        let import = importer.start(Cursor::new(text.clone()), len_of(&text), choices.clone(), sink).expect("it starts");
        let error = import.run(|_| ControlFlow::Continue(())).expect_err("the disk is full");
        assert!(matches!(error, ImportError::Sink(SinkError::Full { .. })), "{error:?}");
        let written = *written.lock().unwrap();
        assert!(written > 0, "what fits is written");
        assert!(written <= room, "{written} bytes in a room of {room}");
    }
}

#[test]
fn a_step_in_place_gives_one_block_at_most() {
    let (source, len, _) = made(200_000);
    let shelf = Shelf::default();
    let choices = guessed(&format!("{LINES_HEAD}000000000,00.50\n000000001,01.50\n"));
    let mut import = Importer::in_place().start(source, len, choices, shelf.sink()).expect("it starts");
    let table = loop {
        let before = shelf.blocks();
        match import.step().expect("a good file") {
            Step::Goes(next) => import = next,
            Step::Whole(imported) => break imported.kept,
        }
        assert!(shelf.blocks() <= before + 1, "two blocks in one step");
    };
    assert_eq!(table.row_count().get(), 200_000);
}

#[test]
fn a_process_that_ends_in_the_middle_is_gone() {
    let gone = Importer::played_by(|mut hears, mut says| {
        frame::read(&mut hears).ok();
        // a message of 100 bytes that breaks off after 3
        says.write_all(&[100, 0, 0, 0, 1, 2, 3]).ok();
    });
    let error = fails(&gone);
    assert!(matches!(error, ImportError::Gone { .. }), "{error:?}");
    let error = gone.preview(TEXT.as_bytes(), true, None).expect_err("no preview");
    assert!(matches!(error, ImportError::Gone { .. }), "{error:?}");
}

#[test]
fn a_process_that_says_nonsense_is_ended() {
    let raw = |bytes: &'static [u8]| {
        Importer::played_by(move |mut hears, mut says| {
            frame::read(&mut hears).ok();
            says.write_all(bytes).ok();
            // it stays until the app ends it
            io::copy(&mut hears, &mut io::sink()).ok();
        })
    };
    let numbers = |rows: usize| vec![1.0; 2 * rows];
    let cases = [
        ("no message", raw(&[2, 0, 0, 0, 0xff, 0xff])),
        ("a message too long", raw(&[0xff; 4])),
        ("done before it began", liar(|_| vec![AnswerOwned::Whole { report: outcome(0) }])),
        ("a block too early", liar(|_| vec![block(0, 1, vec![1.0; 2])])),
        ("a block in the wrong place", liar(move |r| answers(r, vec![block(7, 1, numbers(1))], outcome(1)))),
        ("too few cells", liar(move |r| answers(r, vec![block(0, 2, numbers(1))], outcome(2)))),
        ("no rows", liar(move |r| answers(r, vec![block(0, 0, vec![])], outcome(0)))),
        ("far too many rows", liar(move |r| answers(r, vec![block(0, u32::MAX, numbers(1))], outcome(1)))),
        ("another count of rows", liar(move |r| answers(r, vec![block(0, 1, numbers(1))], outcome(2)))),
        (
            "more refused than there is",
            liar(move |r| {
                let report = OutcomeOwned { refused: Count::new(3), ..outcome(1) };
                answers(r, vec![block(0, 1, numbers(1))], report)
            }),
        ),
        (
            "bytes it did not get",
            liar(|r| match r {
                RequestOwned::Start { .. } => vec![AnswerOwned::Ready],
                _ => vec![AnswerOwned::Took { total: Bytes::new(1) }],
            }),
        ),
    ];
    for (what, importer) in cases {
        let error = fails(&importer);
        assert!(matches!(error, ImportError::Nonsense(_)), "{what}: {error:?}");
    }
}

#[test]
fn a_process_that_gives_more_rows_than_the_file_holds_is_ended() {
    let flood = liar(|request| {
        let rows = (0..1_000).map(|at| block(at, 1, vec![1.0; 2])).collect();
        answers(request, rows, outcome(1_000))
    });
    let error = fails(&flood);
    assert!(matches!(&error, ImportError::Nonsense(why) if why.contains("more rows")), "{error:?}");
}

#[test]
fn a_preview_that_does_not_answer_the_question_is_nonsense() {
    let other = Importer::in_place().preview(TEXT.as_bytes(), true, None).expect("a table");
    let mut outside = other.clone();
    outside.guesses[0].of = GuessOf::Kind(Index::new(2));
    let mut shorter = other.clone();
    shorter.rows[0].cells = MaxLen::default();
    let given = CsvChoicesOwned { utc_offset: Minutes::new(60), ..other.choices.clone() };
    for (preview, choices) in [(other, Some(given)), (outside, None), (shorter, None)] {
        let importer = liar(move |_| vec![AnswerOwned::Previewed { preview: preview.clone() }]);
        let error = importer.preview(TEXT.as_bytes(), true, choices).expect_err("no answer to this");
        assert!(matches!(error, ImportError::Nonsense(_)), "{error:?}");
    }
}

#[test]
fn a_silent_process_hangs_and_can_be_stopped_before() {
    let silent = liar(|_| Vec::new());
    let error = fails(&silent.clone().patience(Millis::new(40)));
    assert!(matches!(error, ImportError::Hangs { .. }), "{error:?}");
    let import = silent
        .start(Cursor::new(TEXT), len_of(TEXT), guessed(TEXT), Shelf::default().sink())
        .expect("it starts");
    let mut asked = 0;
    let stop = |_| {
        asked += 1;
        if asked > 2 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let error = import.run(stop).expect_err("it was stopped");
    assert!(matches!(error, ImportError::Cancelled), "{error:?}");
}

#[test]
fn a_process_that_does_not_read_blocks_nothing() {
    let (end, until) = mpsc::channel::<()>();
    let until = Mutex::new(until);
    let deaf = Importer::played_by(move |hears, says| {
        // both pipes stay open and unread until the test is over
        until.lock().unwrap().recv().ok();
        drop((hears, says));
    });
    // far more than a pipe holds
    let text = "1,2\n".repeat(200_000);
    let error = deaf.patience(Millis::new(40)).preview(text.as_bytes(), true, None).expect_err("it does not answer");
    assert!(matches!(error, ImportError::Hangs { .. }), "{error:?}");
    drop(end);
}

#[test]
fn an_app_of_another_version_is_refused() {
    let request = RequestOwned::Start { contract: VERSION + 1, choices: guessed(TEXT) };
    let (mut input, mut output) = (Vec::new(), Vec::new());
    frame::write(&mut input, &request.to_ww_bytes_owned().unwrap()).unwrap();
    serve(&mut input.as_slice(), &mut output).expect("the connection is good");
    let answer = frame::read(&mut output.as_slice()).unwrap().expect("an answer");
    let answer = AnswerOwned::from_ww_bytes_owned(&answer).unwrap();
    assert!(matches!(answer, AnswerOwned::Refused { .. }), "{answer:?}");
}
