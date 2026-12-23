//! The formats files are written in.

use crate::preview::bounded;
use eventfull_export_base::{Csv, Format, Tsv};
use eventfull_export_xlsx::Xlsx;
use sw_session_api::{EXPORT_FORMATS_MAX, ExportFormatOwned, ExportUses};

/// Every format, in the order a person is offered them. A new writer is one line here.
static FORMATS: [&dyn Format; 3] = [&Csv, &Xlsx, &Tsv];

const _: () = assert!(FORMATS.len() <= EXPORT_FORMATS_MAX, "every format fits in `session.exports.formats`");

/// The format called `id`.
pub fn format(id: &str) -> Option<&'static dyn Format> {
    all().find(|format| format.info().id == id)
}

/// Every format, in the order a person is offered them.
pub(crate) fn all() -> impl Iterator<Item = &'static dyn Format> {
    FORMATS.iter().copied()
}

/// Every format as `session.exports.formats` lists it.
pub fn formats() -> Vec<ExportFormatOwned> {
    all()
        .map(|format| {
            let info = format.info();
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
