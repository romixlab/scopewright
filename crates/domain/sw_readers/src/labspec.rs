//! The reader of LabSpec files (DATA-13).
//!
//! `sw_import_labspec` reads the bytes; this says what a file holds: the curve as a table of two columns with the settings it
//! was measured with as conditions, its history and further texts as notes, and what nobody knows the meaning of as left out.

mod notes;

use std::collections::BTreeSet;
use std::fmt::Display;

use eventfull_dataset::{Conditions, DatasetError, TableSource as _};
use eventfull_dataset_blocks::{sent_columns, sent_conditions};
use eventfull_reader_module::api::{
    FileHeadOwned, FoundOwned, LeftOutOwned, PartOwned, PartShapeOwned, ReaderInfoOwned, RequestOwned, RestOwned, SignatureOwned, Sure,
};
use eventfull_reader_module::tables::{
    CellsOwned, ColumnOwned, ConditionOwned, ConditionValueOwned, JobErrorOwned, Place, ValuesOwned, name, sentence,
};
use eventfull_reader_module::{Desk, Group, Module, Reader, Result as ReadResult, Work, settings, too_large, unfit};
use shrink_wrap::prelude::*;
use sw_import_labspec::{CodePage, FILE_MAX, LabspecError, Letters, Spectrum, read};

/// What every `.ngs` file begins with.
const MAGIC: &[u8] = b"NGSNextGen";
/// The part's name where the file has none that can be shown.
const NAMELESS: &str = "Spectrum";
/// The most bytes of text the conditions have together. With the notes and what is left out they stay within what one
/// answer holds.
const CONDITION_TEXTS_MAX: usize = 1 << 20;

/// `module` with this reader and its settings.
pub(crate) fn add(module: Module) -> Module {
    module.reader(Labspec).group::<LabspecSettings>()
}

// spirit-level: allow(dead-pub) the module gives it by its group; a caller fills it from the model
/// Settings of the reader of LabSpec files.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct LabspecSettings {
    /// The code page of the texts. The file does not name it: it is that of the PC which wrote it.
    pub code_page: TextCodePage,
}

// spirit-level: allow(dead-pub) the module gives it by its group; a caller fills it from the model
/// The code page of the texts: found by their letters, or a Windows code page by its name.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum TextCodePage {
    /// Windows-1252, Western European.
    Windows1252,
    /// Windows-1251, Cyrillic.
    Windows1251,
    /// The one in which the letters of the texts and of the file's name make words; Windows-1252 where too few do.
    #[default]
    Automatic,
}

impl Group for LabspecSettings {
    const ID: &'static str = "tech.vhrd.scopewright-readers.labspec";
    const LABEL: &'static str = "LabSpec";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::LabspecSettings);

    fn check(&self) -> core::result::Result<(), (&'static str, String)> {
        match self.code_page {
            TextCodePage::Automatic | TextCodePage::Windows1251 | TextCodePage::Windows1252 => Ok(()),
            TextCodePage::Unknown(_) => Err(("code_page", "This version does not know the choice.".to_owned())),
        }
    }
}

/// Reads `.ngs` files.
struct Labspec;

impl Reader for Labspec {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: "labspec-ngs".to_owned(),
            label: "LabSpec spectrum".to_owned(),
            about: "Reads a spectrum from an .ngs file of LabSpec, with its settings as conditions and its history as notes. \
                    Maps, series and curves of more than 16383 points are not read."
                .to_owned(),
            extensions: vec!["ngs".to_owned()],
            signatures: vec![SignatureOwned { at: 0, bytes: MAGIC.to_vec() }],
            settings: vec![LabspecSettings::ID.to_owned()],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let rest = file.head.strip_prefix(MAGIC)?;
        let Some((&[a, b, c, d, e, f, g, h], _)) = rest.split_first_chunk::<8>() else {
            return Some((Sure::No, "The file starts as LabSpec files do, and is cut short before its version.".to_owned()));
        };
        let version = [u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h])];
        Some(if version == [1, 1] {
            (Sure::Sure, "The file starts as the .ngs files of LabSpec do, version 1.1.".to_owned())
        } else {
            let [major, minor] = version;
            (
                Sure::No,
                format!("The file is a LabSpec file of version {major}.{minor}, and this reader reads version 1.1 only."),
            )
        })
    }

    fn read(&self, request: RequestOwned, mut desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(async move {
            let chosen = settings::<LabspecSettings>(&request.settings)?.code_page;
            let file = desk.all(FILE_MAX.get()).await?;
            let (spectrum, texts) = opened(&file, &request.file.name, chosen).map_err(refused)?;
            let found = found(&spectrum, &texts)?;
            if desk.choose(found).await.contains(&0) {
                let cells = |values: Vec<f32>| CellsOwned { missing: Vec::new(), values: ValuesOwned::F32(values) };
                desk.give(0, vec![cells(spectrum.x.values), cells(spectrum.y.values)]).await;
            }
            Ok(RestOwned::default())
        })
    }
}

/// How the texts of a file were read.
struct Texts {
    page: CodePage,
    /// What their letters and those of the file's name speak for.
    letters: Letters,
}

/// Reads `file`, called `name`, in the code page `chosen`, or in the one its letters speak for.
fn opened(file: &[u8], name: &str, chosen: TextCodePage) -> Result<(Spectrum, Texts), LabspecError> {
    let given = match chosen {
        TextCodePage::Windows1251 => Some(CodePage::Windows1251),
        TextCodePage::Windows1252 => Some(CodePage::Windows1252),
        TextCodePage::Automatic | TextCodePage::Unknown(_) => None,
    };
    let first = given.unwrap_or_default();
    let spectrum = read(file, first)?;
    let letters = spectrum.letters.clone().with_name(name);
    let page = given.or_else(|| letters.page()).unwrap_or_default();
    let spectrum = if page == first { spectrum } else { read(file, page)? };
    Ok((spectrum, Texts { page, letters }))
}

/// An error of the file, with the words of its cause.
fn refused(error: impl Display) -> JobErrorOwned {
    unfit(Place::All, error.to_string())
}

/// What the file holds.
fn found(spectrum: &Spectrum, texts: &Texts) -> ReadResult<FoundOwned> {
    let (columns, conditions, blank) = table(spectrum)?;
    let (notes, left_out) = notes::said(spectrum, texts, blank);
    let title = name(&spectrum.name);
    let title = if title.trim().is_empty() { NAMELESS.to_owned() } else { title };
    let rows = Some(spectrum.y.values.len() as u64);
    let part = PartOwned {
        name: title,
        conditions,
        shape: PartShapeOwned::Table { columns, rows },
    };
    Ok(FoundOwned { parts: vec![part], notes, left_out })
}

/// The columns and conditions of the spectrum's table, their texts fit to be shown, and the fields left out for having none.
fn table(spectrum: &Spectrum) -> ReadResult<(Vec<ColumnOwned>, Vec<ConditionOwned>, Vec<LeftOutOwned>)> {
    let held = spectrum.table().map_err(refused)?;
    let mut columns = sent_columns(held.columns()).map_err(refused)?;
    for column in &mut columns {
        column.name = name(&column.name);
        column.unit = unit(&column.unit);
    }
    unique(columns.iter().map(|column| column.name.as_str()))?;
    let (conditions, blank) = conditions(held.conditions())?;
    Ok((columns, conditions, blank))
}

/// The conditions `held` with their texts fit to be shown, and the fields left out for having none.
fn conditions(held: &Conditions) -> ReadResult<(Vec<ConditionOwned>, Vec<LeftOutOwned>)> {
    let mut blank = Vec::new();
    let mut conditions = sent_conditions(held);
    for condition in &mut conditions {
        condition.name = name(&condition.name);
        match &mut condition.value {
            ConditionValueOwned::Number { unit: symbol, .. } => *symbol = unit(symbol),
            ConditionValueOwned::Text(text) => *text = sentence(text),
            ConditionValueOwned::Unknown(_) => {}
        }
    }
    unique(conditions.iter().map(|condition| condition.name.as_str()))?;
    conditions.retain(|condition| {
        let empty = matches!(&condition.value, ConditionValueOwned::Text(text) if text.trim().is_empty());
        if empty {
            let text = sentence(&format!("The field {} holds nothing that can be shown.", condition.name));
            blank.push(LeftOutOwned { text, at: None });
        }
        !empty
    });
    if conditions.iter().map(text_len).sum::<usize>() > CONDITION_TEXTS_MAX {
        let mebibytes = CONDITION_TEXTS_MAX >> 20;
        return Err(too_large(format!("The settings in the file have more than {mebibytes} MiB of text.")));
    }
    Ok((conditions, blank))
}

/// The bytes of all texts of a condition.
fn text_len(condition: &ConditionOwned) -> usize {
    let value = match &condition.value {
        ConditionValueOwned::Number { unit, .. } => unit.len(),
        ConditionValueOwned::Text(text) => text.len(),
        ConditionValueOwned::Unknown(_) => 0,
    };
    condition.name.len() + value
}

/// A unit fit to be shown; empty for none.
fn unit(symbol: &str) -> String {
    name(symbol).trim().to_owned()
}

/// Refuses names that no table may have once cleaned: a blank one, or one that is there twice. The words are those of the
/// table's own refusal.
fn unique<'a>(names: impl Iterator<Item = &'a str>) -> ReadResult<()> {
    let mut seen = BTreeSet::new();
    for one in names {
        if one.trim().is_empty() {
            return Err(refused(DatasetError::Text { text: one.to_owned(), why: "it is empty" }));
        }
        if !seen.insert(one) {
            return Err(refused(DatasetError::Twice(one.to_owned())));
        }
    }
    Ok(())
}
