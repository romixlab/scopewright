//! Made-up `.ngs` files and the reader's settings, for the tests of the reader built in and as a program.

use eventfull_reader_module::module_api::GroupValueOwned;
use shrink_wrap::prelude::*;

/// The cells of a column of a table.
pub enum Cells<'a> {
    /// Texts, with the kind the file gives the column.
    Texts(u32, &'a [&'a [u8]]),
    /// Seconds since 1970.
    Times(&'a [u32]),
}

/// What a made file says. A test changes one field.
pub struct Made {
    pub version: [u32; 2],
    pub name: &'static [u8],
    pub axes: Vec<&'static [u8]>,
    pub units: Vec<&'static [u8]>,
    pub values: Vec<f32>,
    /// What the file says the number of points is.
    pub points: u32,
    pub blocks: Vec<Vec<u8>>,
}

fn text(text: &[u8]) -> Vec<u8> {
    let len = u8::try_from(text.len()).expect("a short text");
    [&[len], text].concat()
}

/// A list: its length in 16 bits, and its items.
fn list<T>(items: &[T], bytes: impl Fn(&T) -> Vec<u8>) -> Vec<u8> {
    let mut all = u16::try_from(items.len()).expect("a short list").to_le_bytes().to_vec();
    all.extend(items.iter().flat_map(bytes));
    all
}

fn texts(items: &[&[u8]]) -> Vec<u8> {
    list(items, |item| text(item))
}

fn block(names: [&[u8]; 3], body: &[u8], children: u32) -> Vec<u8> {
    let len = u32::try_from(body.len() + 4).expect("a short body");
    let head = names.map(text).concat();
    [&head, &len.to_le_bytes()[..], body, &children.to_le_bytes()].concat()
}

/// A block of class `Table`.
pub fn table(name: &[u8], rows: &[&[u8]], columns: &[(&[u8], Cells<'_>)]) -> Vec<u8> {
    let names: Vec<_> = columns.iter().map(|(name, _)| *name).collect();
    let kinds = list(columns, |(_, cells)| {
        let kind: u32 = match cells {
            Cells::Texts(kind, _) => *kind,
            Cells::Times(_) => 0x0203,
        };
        kind.to_le_bytes().to_vec()
    });
    let cells = columns.iter().flat_map(|(_, cells)| match cells {
        Cells::Texts(_, cells) => texts(cells),
        Cells::Times(times) => {
            let bytes: Vec<u8> = times.iter().flat_map(|t| t.to_le_bytes()).collect();
            list(&bytes, |byte| vec![*byte])
        }
    });
    let body = [texts(rows), texts(&names), kinds, cells.collect()].concat();
    block([b"Table", name, name], &body, 0)
}

fn param() -> Vec<u8> {
    let rows: [&[u8]; 4] = [b"Name", b"Description", b"Power", b"Operator"];
    let values: [&[u8]; 3] = [b"Spectrum", b"a test at 20 \xb0C", b"1 mW"];
    table(b"Param", &rows, &[(b"Value", Cells::Texts(0, &values))])
}

fn acq() -> Vec<u8> {
    let rows: [&[u8]; 4] = [b"Exposition", b"Laser", b"Filter", b"Humidity"];
    let values: [&[u8]; 4] = [b"2.5", b"532", b"D 1", b"40"];
    let units: [&[u8]; 4] = [b"sec", b"nm", b"OD", b"%"];
    table(b"Acq", &rows, &[(b"Value", Cells::Texts(0x4000, &values)), (b"Unit", Cells::Texts(0, &units))])
}

fn hist() -> Vec<u8> {
    let operations: [&[u8]; 2] = [b"Acquired", b"Baseline:Auto"];
    let parameters: [&[u8]; 2] = [b"", b"Type=Polynom, Degree=2"];
    let columns: [(&[u8], Cells<'_>); 3] = [
        (b"Date", Cells::Times(&[1_600_000_000, 1_600_000_060])),
        (b"Operation", Cells::Texts(0, &operations)),
        (b"Param", Cells::Texts(0, &parameters)),
    ];
    table(b"Hist", &[b"", b""], &columns)
}

/// A table nobody knows, with a text and a time.
fn extra() -> Vec<u8> {
    let remarks: [&[u8]; 1] = [b"hello"];
    let columns: [(&[u8], Cells<'_>); 2] = [(b"Remark", Cells::Texts(0, &remarks)), (b"When", Cells::Times(&[60]))];
    table(b"Extra", &[b"a"], &columns)
}

/// The body of the block of an unknown class that [Made::full] has.
pub const UNKNOWN_BODY: [u8; 5] = [4, 0, 0, 0, 9];

impl Made {
    /// A curve of five points with the blocks given.
    pub fn new(blocks: Vec<Vec<u8>>) -> Self {
        Self {
            version: [1, 1],
            name: b"demo",
            axes: vec![b"Spectr", b"Intens"],
            units: vec![b"1/cm", b"Cnt"],
            values: vec![1.0, 2.5, f32::NAN, 3.0, -0.5],
            points: 5,
            blocks,
        }
    }

    /// One with all the tables, a table nobody knows and a block of an unknown class.
    pub fn full() -> Self {
        let unknown = block([b"Baseline", b"", b"Baseline"], &UNKNOWN_BODY, 0);
        Self::new(vec![param(), acq(), hist(), extra(), unknown])
    }

    pub fn bytes(&self) -> Vec<u8> {
        let float = |v: &f32| v.to_le_bytes().to_vec();
        let int = |v: &u32| v.to_le_bytes().to_vec();
        let curve_len = u16::try_from(self.values.len() * 4).expect("a short curve");
        let body = [
            vec![0; 4],
            int(&8),
            vec![0xff; 4],
            int(&self.points),
            1_u16.to_le_bytes().to_vec(),
            int(&self.points),
            curve_len.to_le_bytes().to_vec(),
            self.values.iter().flat_map(float).collect(),
            texts(&self.axes),
            texts(&self.units),
            list(&[0x2_0000, 0], int),
            int(&1),
            list(&[100.0, 200.0, 0.0, 0.0], float),
            list(&[0, 0], int),
        ]
        .concat();
        let children = u32::try_from(self.blocks.len()).expect("few blocks");
        let version = self.version.map(u32::to_le_bytes).concat();
        let first = block([b"DataMatrix", b"Spectrum", self.name], &body, children);
        [b"NGSNextGen".to_vec(), version, first, self.blocks.concat()].concat()
    }
}

// The reader's settings as they travel, written here again: the test is then also one of their wire form.

#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy))]
struct Settings {
    code_page: Page,
}

#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy), ww_repr = unib32)]
enum Page {
    Windows1252,
    Windows1251,
    Automatic,
}

/// The settings of a request: the texts read as Windows-1251 where `cyrillic`, and the code page left to the reader where
/// that is not said.
pub fn settings(cyrillic: Option<bool>) -> Vec<GroupValueOwned> {
    let code_page = match cyrillic {
        Some(true) => Page::Windows1251,
        Some(false) => Page::Windows1252,
        None => Page::Automatic,
    };
    let value = Settings { code_page }.to_ww_bytes_owned().expect("settings as bytes");
    vec![GroupValueOwned { group: "tech.vhrd.scopewright-readers.labspec".to_owned(), value }]
}
