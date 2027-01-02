//! Spectra from the `.ngs` files of LabSpec, the software of Raman spectrometers (DATA-13).
//!
//! [read] takes the bytes of a file and gives a [Spectrum]: the curve with its two axes, the [Settings] it was measured
//! with and its history, a [Step] each. It opens no file and starts no thread, so it can run in a process without files.
//!
//! No description of the format is public. What is known of it was worked out from a few files, each with one curve, so
//! nothing is guessed: a version, a kind or a number of axes that was not among them is [LabspecError::Unseen], which
//! says what it met. Numbers whose meaning is not known are in [Spectrum::unknown], blocks in [Spectrum::blocks].
//!
//! # As a table
//!
//! [Spectrum::table] gives the curve as a table of two columns, the x axis set and the y axis measured, and
//! [Spectrum::conditions] each [Field] that is filled in as a condition: `Laser = 532 nm`.
//!
//! # The code page
//!
//! The file does not name the [CodePage] of its texts. [Spectrum::letters] has what their letters make in either page, and
//! [Letters::page] the page that speaks for.
//!
//! # The format
//!
//! All numbers are little-endian. A text is its length in one byte and its characters; a list is its length in a `u16`
//! and its items.
//!
//! | Part | Holds |
//! |---|---|
//! | Head | `NGSNextGen`, two `u32`, both 1 |
//! | Block | the texts class, kind and name; the length of the rest in a `u32`; the body; a `u32`, the number of blocks that follow as its children |
//! | Body of `DataMatrix`, `Spectrum` | the points, their `f32` values, names and units of the axes, the first and last place on the x axis |
//! | Body of `Table` | lists of row names, column names and column kinds, then each column's cells |

mod code_page;
mod cursor;
mod dataset;
mod error;
mod history;
mod letters;
mod settings;
mod spectrum;
mod table;

pub use code_page::CodePage;
pub use cursor::{LIST_LEN_MAX, ListItem, TEXT_MAX};
pub use error::LabspecError;
pub use history::{Date, Parameter, Step};
pub use letters::{Letters, Word, Words};
pub use settings::{Accumulations, Field, Quantity, Settings};
pub use spectrum::{BLOCKS_MAX, Block, Curve, FILE_MAX, POINTS_MAX, Spectrum, Unknown, read};
pub use table::{Cells, Table, TableColumn};
