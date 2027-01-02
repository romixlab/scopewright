//! Writes `.ngs` files of made-up spectra, whole ones and ones with a wrong number.

/// A column of a table.
pub enum Column {
    Texts(u32, Vec<&'static [u8]>),
    Times(Vec<u32>),
    /// A column of this kind without cells.
    Kind(u32),
}

/// What the file says of its curve. A test changes one number.
pub struct File {
    pub version: [u32; 2],
    pub class: &'static [u8],
    pub kind: &'static [u8],
    pub name: &'static [u8],
    pub value_kind: u32,
    pub points: u32,
    pub curves: u16,
    pub curve_len: u16,
    pub values: Vec<f32>,
    pub axes: Vec<&'static [u8]>,
    pub units: Vec<&'static [u8]>,
    pub axis_kinds: Vec<u32>,
    pub ends: Vec<f32>,
    pub children: u32,
    pub blocks: Vec<Vec<u8>>,
}

pub fn text(text: &[u8]) -> Vec<u8> {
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

/// A block with the number of its children.
pub fn block(names: [&[u8]; 3], body: &[u8], children: u32) -> Vec<u8> {
    let len = u32::try_from(body.len() + 4).expect("a short body");
    let head = names.map(text).concat();
    [&head, &len.to_le_bytes()[..], body, &children.to_le_bytes()].concat()
}

pub fn table(name: &[u8], rows: &[&[u8]], columns: &[(&[u8], Column)]) -> Vec<u8> {
    let names: Vec<_> = columns.iter().map(|(name, _)| *name).collect();
    let kinds = list(columns, |(_, column)| {
        let kind = match column {
            Column::Texts(kind, _) | Column::Kind(kind) => *kind,
            Column::Times(_) => 0x0203,
        };
        kind.to_le_bytes().to_vec()
    });
    let cells = columns.iter().flat_map(|(_, column)| match column {
        Column::Texts(_, cells) => texts(cells),
        Column::Times(times) => {
            let bytes: Vec<u8> = times.iter().flat_map(|t| t.to_le_bytes()).collect();
            list(&bytes, |byte| vec![*byte])
        }
        Column::Kind(_) => Vec::new(),
    });
    let body = [texts(rows), texts(&names), kinds, cells.collect()].concat();
    block([b"Table", name, name], &body, 0)
}

pub fn param() -> Vec<u8> {
    let rows: [&[u8]; 4] = [b"Name", b"Description", b"Power", b"Operator"];
    table(b"Param", &rows, &[(b"Value", Column::Texts(0, vec![b"Spectrum", b"a test at 20 \xb0C", b"1 mW"]))])
}

pub fn acq() -> Vec<u8> {
    let rows: [&[u8]; 16] = [
        b"Instrument",
        b"Exposition",
        b"Accumulation",
        b"Spectro",
        b"Hole",
        b"Laser",
        b"Grating",
        b"Objective",
        b"Filter",
        b"X",
        b"Y",
        b"Spec. width",
        b"Detector",
        b"Detector size",
        b"Autofocus",
        b"Humidity",
    ];
    let values: Vec<&[u8]> = vec![
        b"Bench", b"2.5", b"4", b"Multi", b"100", b"532", b"1200", b"x20", b"D 1", b"-10.5", b"20", b"5", b"Camera", b"512", b"Off", b"40",
    ];
    let units: Vec<&[u8]> = vec![
        b"", b"sec", b"", b"1/cm", b"\xb5m", b"nm", b"", b"", b"OD", b"\xb5m", b"\xb5m", b"1/cm", b"", b"", b"", b"%",
    ];
    table(b"Acq", &rows, &[(b"Value", Column::Texts(0x4000, values)), (b"Unit", Column::Texts(0, units))])
}

pub fn hist() -> Vec<u8> {
    let columns: [(&[u8], Column); 3] = [
        (b"Date", Column::Times(vec![1_600_000_000, 1_600_000_060])),
        (b"Operation", Column::Texts(0, vec![b"Acquired", b"Baseline:Auto"])),
        (b"Param", Column::Texts(0, vec![b"", b"Type=Polynom, Degree=2, fast"])),
    ];
    table(b"Hist", &[b"", b""], &columns)
}

impl File {
    /// A curve of five points with the blocks given.
    pub fn new(blocks: Vec<Vec<u8>>) -> Self {
        let values = vec![1.0, 2.5, 80.0, 3.0, -0.5];
        Self {
            version: [1, 1],
            class: b"DataMatrix",
            kind: b"Spectrum",
            name: b"demo",
            value_kind: 8,
            points: 5,
            curves: 1,
            curve_len: 20,
            values,
            axes: vec![b"Spectr", b"Intens"],
            units: vec![b"1/cm", b"Cnt"],
            axis_kinds: vec![0x2_0000, 0],
            ends: vec![100.0, 200.0, 0.0, 0.0],
            children: u32::try_from(blocks.len()).expect("few blocks"),
            blocks,
        }
    }

    /// One with all tables and a block of an unknown class.
    pub fn full() -> Self {
        Self::new(vec![param(), acq(), hist(), block([b"Baseline", b"", b"Baseline"], &[4, 0, 0, 0, 9], 0)])
    }

    pub fn bytes(&self) -> Vec<u8> {
        let float = |v: &f32| v.to_le_bytes().to_vec();
        let int = |v: &u32| v.to_le_bytes().to_vec();
        let body = [
            vec![0; 4],
            int(&self.value_kind),
            vec![0xff; 4],
            int(&self.points),
            self.curves.to_le_bytes().to_vec(),
            int(&self.points),
            self.curve_len.to_le_bytes().to_vec(),
            self.values.iter().flat_map(float).collect(),
            texts(&self.axes),
            texts(&self.units),
            list(&self.axis_kinds, int),
            int(&1),
            list(&self.ends, float),
            list(&[0, 0], int),
        ]
        .concat();
        let version = self.version.map(u32::to_le_bytes).concat();
        let first = block([self.class, self.kind, self.name], &body, self.children);
        [b"NGSNextGen".to_vec(), version, first, self.blocks.concat()].concat()
    }
}
