//! The formats files are written in.

use crate::preview::bounded;
use eventfull_export_base::{Csv, Format, FormatInfo, SampleFormat, Tsv};
use eventfull_export_xlsx::Xlsx;
use sw_can::log::FrameFormat;
use sw_gpio::levels::LevelFormat;
use sw_session_api::{EXPORT_FORMATS_MAX, ExportFormatOwned, ExportKind, ExportUses};

/// What a format's id leads to: a writer of one shape of data.
#[derive(Clone, Copy)]
pub enum Writer {
    /// Of tables, and of samples as a table.
    Table(&'static dyn Format),
    /// Of samples at a rate.
    Samples(&'static dyn SampleFormat),
    /// Of the frames of CAN buses.
    Frames(&'static dyn FrameFormat),
    /// Of the levels of pins.
    Levels(&'static dyn LevelFormat),
}

impl Writer {
    /// What the format is called and good for.
    pub fn info(self) -> &'static FormatInfo {
        match self {
            Self::Table(format) => format.info(),
            Self::Samples(format) => format.info(),
            Self::Frames(format) => format.info(),
            Self::Levels(format) => format.info(),
        }
    }

    /// Whether it writes exports of `kind`; whether a track fits is told by [offers](crate::offers).
    pub fn takes(self, kind: ExportKind) -> bool {
        match self {
            Self::Table(_) => matches!(kind, ExportKind::Spectrum | ExportKind::Series | ExportKind::Items),
            Self::Samples(_) => kind == ExportKind::Series,
            Self::Frames(_) => kind == ExportKind::Frames,
            Self::Levels(_) => kind == ExportKind::Levels,
        }
    }
}

impl core::fmt::Debug for Writer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Writer({})", self.info().id)
    }
}

/// Every format, in the order a person is offered them. A new writer is one line here.
static FORMATS: [Writer; 3] = [Writer::Table(&Csv), Writer::Table(&Xlsx), Writer::Table(&Tsv)];

const _: () = assert!(FORMATS.len() <= EXPORT_FORMATS_MAX, "every format fits in `session.exports.formats`");

/// The format called `id`.
pub fn format(id: &str) -> Option<Writer> {
    all().find(|writer| writer.info().id == id)
}

/// Every format, in the order a person is offered them.
pub(crate) fn all() -> impl Iterator<Item = Writer> {
    FORMATS.iter().copied()
}

/// Every format as `session.exports.formats` lists it.
pub fn formats() -> Vec<ExportFormatOwned> {
    all()
        .map(|writer| {
            let info = writer.info();
            ExportFormatOwned {
                id: bounded(info.id),
                label: bounded(info.label),
                about: bounded(info.about),
                extension: bounded(info.extension),
                uses: ExportUses {
                    separator: info.uses.separator,
                    decimal: info.uses.decimal,
                    line_end: info.uses.line_end,
                    units: info.uses.units,
                    time: info.uses.time,
                    digits: info.uses.decimals,
                    provenance: info.uses.provenance,
                },
            }
        })
        .collect()
}
