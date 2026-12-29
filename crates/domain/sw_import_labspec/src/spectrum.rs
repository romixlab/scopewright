//! The file as a whole: its head, the curve and the blocks behind it.

use exact_units::Bytes;

use crate::cursor::{Cursor, agrees, size};
use crate::{CodePage, Field, LabspecError, Letters, Settings, Step, Table, history, settings};

/// The largest file read. A curve takes 64 KiB at most; the rest is room for blocks nobody knows yet.
pub const FILE_MAX: Bytes<u64> = Bytes::new(4 << 20);

/// The most points a curve has. The file has the bytes of a curve in 16 bits; how it holds a longer one is not known.
pub const POINTS_MAX: usize = 16_383;

/// The most blocks behind the curve.
pub const BLOCKS_MAX: usize = 64;

/// What every file begins with.
const MAGIC: &[u8] = b"NGSNextGen";

/// The bytes of the number of children a block ends with.
const CHILDREN_LEN: usize = 4;

/// One axis with the values of all points along it.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// The axis: `Spectr`.
    pub name: String,
    /// The symbol of its unit as the file writes it: `1/cm`.
    pub unit: String,
    /// A value per point.
    pub values: Vec<f32>,
}

/// Bytes of the file whose meaning is not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unknown {
    /// The part they stand in.
    pub part: &'static str,
    /// Where they begin in the file.
    pub at: Bytes<u64>,
    /// The bytes.
    pub bytes: Vec<u8>,
}

/// A block of a class that is not known, as the file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Its class: `Baseline`.
    pub class: String,
    /// Its kind, which may be empty.
    pub kind: String,
    /// Its name.
    pub name: String,
    /// Where its body begins in the file.
    pub at: Bytes<u64>,
    /// Its body.
    pub bytes: Vec<u8>,
}

/// A spectrum with all its file says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Spectrum {
    /// Its name.
    pub name: String,
    /// The places of its points, evenly spaced: the file has the first and the last. A Raman shift for a Raman spectrum.
    pub x: Curve,
    /// The intensity at each.
    pub y: Curve,
    /// How it was measured.
    pub settings: Settings,
    /// What was done to it, from the measurement on.
    pub history: Vec<Step>,
    /// The tables that [Self::settings] and [Self::history] are read from, and any other, whole.
    pub tables: Vec<Table>,
    /// The blocks of classes that are not known.
    pub blocks: Vec<Block>,
    /// The numbers whose meaning is not known. Those that may say how to read on are not here: a file where they differ
    /// from the known ones is [LabspecError::Unseen].
    pub unknown: Vec<Unknown>,
    /// The bytes of all texts that are another character in another [CodePage]. With none, the choice does not matter.
    pub undecided: Bytes<u64>,
    /// The words of all texts in either [CodePage], which tell the page. They are the same whichever was read in.
    pub letters: Letters,
}

impl Spectrum {
    /// Every row of the tables that say how it was measured, in the order of the file: known ones and others.
    pub fn fields(&self) -> Vec<Field> {
        settings::fields(&self.tables)
    }
}

/// Reads the whole of an `.ngs` file, its texts in `page`.
///
/// ```
/// use sw_import_labspec::{CodePage, LabspecError, read};
///
/// assert_eq!(read(b"Raman shift\tIntensity", CodePage::default()), Err(LabspecError::NotLabspec));
/// ```
pub fn read(file: &[u8], page: CodePage) -> Result<Spectrum, LabspecError> {
    if !file.starts_with(MAGIC) {
        return Err(LabspecError::NotLabspec);
    }
    if size(file) > FILE_MAX {
        return Err(LabspecError::TooLarge { size: size(file) });
    }
    let mut from = Cursor::new(file, page);
    from.take(MAGIC.len(), "the head")?;
    from.known_u32("the first number of the version", 1, "1")?;
    from.known_u32("the second number of the version", 1, "1")?;
    let mut unknown = Vec::new();
    let (name, x, y, children) = curve(&mut from, &mut unknown)?;
    let (tables, blocks) = behind(&mut from, children)?;
    from.end("the last block")?;
    Ok(Spectrum {
        name,
        x,
        y,
        settings: Settings::of(&settings::fields(&tables)),
        history: history::steps(&tables),
        tables,
        blocks,
        unknown,
        undecided: from.undecided,
        letters: from.letters,
    })
}

/// The blocks behind the curve: the tables, and the others.
fn behind(from: &mut Cursor<'_>, blocks: usize) -> Result<(Vec<Table>, Vec<Block>), LabspecError> {
    let (mut tables, mut others) = (Vec::new(), Vec::new());
    for _ in 0..blocks {
        match child(from)? {
            Child::Table(table) => tables.push(table),
            Child::Other(block) => others.push(block),
        }
    }
    Ok((tables, others))
}

/// Class, kind and name of a block, and the length of the rest of it.
fn head(from: &mut Cursor<'_>) -> Result<([String; 3], usize), LabspecError> {
    let names = [
        from.text("a block's class")?,
        from.text("a block's kind")?,
        from.text("a block's name")?,
    ];
    Ok((names, from.len("the length of a block")?))
}

/// Refuses a class or a kind that is not the known one.
fn is_named(at: Bytes<u64>, what: &'static str, met: &str, name: &'static str) -> Result<(), LabspecError> {
    if met == name {
        Ok(())
    } else {
        Err(LabspecError::Unseen { at, what, met: format!("{met:?}"), known: name })
    }
}

/// The first block: the name of the spectrum, its axes and the number of blocks behind it.
fn curve(from: &mut Cursor<'_>, unknown: &mut Vec<Unknown>) -> Result<(String, Curve, Curve, usize), LabspecError> {
    let at = from.at();
    let ([class, kind, name], len) = head(from)?;
    is_named(at, "the class of the first block", &class, "DataMatrix")?;
    is_named(at, "the kind of the first block", &kind, "Spectrum")?;
    let behind = from.enter(len, "the first block")?;
    let values = start(from, unknown)?;
    let [x, y] = axes(from)?;
    let places = places(ends(from, unknown)?, values.len());
    let children = children(from)?;
    from.leave(behind, "the first block")?;
    let x = Curve { name: x.0, unit: x.1, values: places };
    let y = Curve { name: y.0, unit: y.1, values };
    Ok((name, x, y, children))
}

/// Keeps `len` bytes whose meaning is not known.
fn keep(from: &mut Cursor<'_>, unknown: &mut Vec<Unknown>, len: usize, part: &'static str) -> Result<(), LabspecError> {
    let at = from.at();
    let bytes = from.take(len, part)?.to_vec();
    unknown.push(Unknown { part, at, bytes });
    Ok(())
}

/// The start of the first block, up to the values of the points.
fn start(from: &mut Cursor<'_>, unknown: &mut Vec<Unknown>) -> Result<Vec<f32>, LabspecError> {
    keep(from, unknown, 4, "the start of the curve")?;
    from.known_u32("the kind of the curve's values", 8, "8")?;
    keep(from, unknown, 4, "the kind of the curve's values")?;
    values(from)
}

/// The number of blocks behind the curve.
fn children(from: &mut Cursor<'_>) -> Result<usize, LabspecError> {
    let (at, what) = (from.at(), "the number of blocks");
    let children = from.u32(what)? as usize;
    if children > BLOCKS_MAX {
        return Err(LabspecError::Unseen { at, what, met: children.to_string(), known: "64 at most" });
    }
    Ok(children)
}

/// The values of the points.
fn values(from: &mut Cursor<'_>) -> Result<Vec<f32>, LabspecError> {
    let at = from.at();
    let what = "the number of points";
    let points = from.u32(what)? as usize;
    if !(2..=POINTS_MAX).contains(&points) {
        return Err(LabspecError::Unseen { at, what, met: points.to_string(), known: "2 to 16383" });
    }
    from.known_u16("the number of curves", 1, "1")?;
    let (at, what) = (from.at(), "the number of points of the curve");
    let again = from.u32(what)? as usize;
    agrees(at, what, again, points)?;
    let (at, what) = (from.at(), "the bytes of the curve");
    let len = usize::from(from.u16(what)?);
    agrees(at, what, len, points * 4)?;
    let (values, _) = from.take(len, what)?.as_chunks::<4>();
    Ok(values.iter().map(|v| f32::from_le_bytes(*v)).collect())
}

/// A text for the x and one for the y axis.
fn pair(from: &mut Cursor<'_>, what: &'static str) -> Result<[String; 2], LabspecError> {
    let at = from.at();
    let mut texts = from.texts(what)?.into_iter();
    match (texts.len(), texts.next(), texts.next()) {
        (2, Some(x), Some(y)) => Ok([x, y]),
        (met, ..) => Err(LabspecError::Unseen { at, what, met: format!("a list of {met}"), known: "a list of 2" }),
    }
}

/// Name and unit of the x and the y axis.
fn axes(from: &mut Cursor<'_>) -> Result<[(String, String); 2], LabspecError> {
    let [x, y] = pair(from, "the names of the axes")?;
    let [x_unit, y_unit] = pair(from, "the units of the axes")?;
    from.known_u16("the number of axis kinds", 2, "2")?;
    from.known_u32("the kind of the x axis", 0x2_0000, "131072, evenly spaced")?;
    from.known_u32("the kind of the y axis", 0, "0")?;
    Ok([(x, x_unit), (y, y_unit)])
}

/// The first and the last place on the x axis, up to the end of the first block's body.
fn ends(from: &mut Cursor<'_>, unknown: &mut Vec<Unknown>) -> Result<[f32; 2], LabspecError> {
    from.known_u32("the number before the ends of the axes", 1, "1")?;
    from.known_u16("the number of ends of the axes", 4, "4")?;
    let at = from.at();
    let ends = [
        from.f32("the first place on the x axis")?,
        from.f32("the last place on the x axis")?,
    ];
    if ends.iter().any(|v| !v.is_finite()) {
        return Err(LabspecError::Axis { at });
    }
    keep(from, unknown, 8, "the ends of the y axis")?;
    from.known_u16("the last list of the axes", 2, "2")?;
    keep(from, unknown, 8, "the last list of the axes")?;
    Ok(ends)
}

/// `points` places evenly spaced from the first to the last, rounded as LabSpec does when it writes them as text.
fn places([first, last]: [f32; 2], points: usize) -> Vec<f32> {
    let (first, last) = (f64::from(first), f64::from(last));
    let steps = points.saturating_sub(1) as f64;
    (0..points).map(|at| (first + at as f64 * (last - first) / steps) as f32).collect()
}

enum Child {
    Table(Table),
    Other(Block),
}

/// A block behind the curve.
fn child(from: &mut Cursor<'_>) -> Result<Child, LabspecError> {
    let ([class, kind, name], len) = head(from)?;
    let behind = from.enter(len, "a block")?;
    let at = from.at();
    let child = if class == "Table" {
        Child::Table(Table::read(from, kind, name)?)
    } else {
        let body = from.rest().len().saturating_sub(CHILDREN_LEN);
        let bytes = from.take(body, "a block")?.to_vec();
        Child::Other(Block { class, kind, name, at, bytes })
    };
    from.known_u32("the number of blocks inside a block", 0, "0")?;
    from.leave(behind, "a block")?;
    Ok(child)
}
