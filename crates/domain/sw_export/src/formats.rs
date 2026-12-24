//! The formats files are written in, and the job that writes one.

use crate::Options;
use crate::preview::bounded;
use core::ops::ControlFlow;
use eventfull_export_host::api::{FormatInfoOwned, VerdictOwned};
use eventfull_export_host::{Done, ExportError, Exporter, Order, Output, Progress, Source};
use eventfull_export_module::Module;
use eventfull_export_module::settings::{CsvSettings, Group, OriginSettings, TextSettings, ValueSettings};
use eventfull_export_text::{Csv, Tsv};
use eventfull_export_xlsx::Xlsx;
use futures_lite::future::block_on;
use std::path::Path;
use sw_session_api::{EXPORT_FORMATS_MAX, ExportFormatOwned, ExportUses};
use wire_weaver::CallContext;

/// How many formats [module] has.
const FORMATS: usize = 3;

const _: () = assert!(FORMATS <= EXPORT_FORMATS_MAX, "every format fits in `session.exports.formats`");

/// What an export tells its progress to: it answers whether to go on.
pub type Pace<'a> = &'a dyn Fn(Progress) -> ControlFlow<()>;

/// Every format as a module that is part of the app, in the order a person is offered them. A new writer is one line here.
fn module() -> Module {
    Module::new("tech.vhrd.scopewright", "Scopewright", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_LICENSE"))
        .format(Csv)
        .format(Xlsx)
        .format(Tsv)
}

/// A format files are written in.
#[derive(Debug, Clone, PartialEq)]
pub struct Format(FormatInfoOwned);

/// The format called `id`.
pub fn format(id: &str) -> Option<Format> {
    all().find(|format| format.0.id == id)
}

/// Every format, in the order a person is offered them.
fn all() -> impl Iterator<Item = Format> {
    module().formats().formats.into_iter().map(Format)
}

/// Every format as `session.exports.formats` lists it.
pub fn formats() -> Vec<ExportFormatOwned> {
    all()
        .map(|format| {
            let (text, values) = (format.uses::<TextSettings>(), format.uses::<ValueSettings>());
            ExportFormatOwned {
                id: bounded(&format.0.id),
                label: bounded(&format.0.label),
                about: bounded(&format.0.about),
                extension: bounded(format.extension()),
                uses: ExportUses {
                    separator: format.uses::<CsvSettings>(),
                    decimal: text,
                    line_end: text,
                    units: values,
                    time: values,
                    digits: values,
                    provenance: format.uses::<OriginSettings>(),
                },
            }
        })
        .collect()
}

impl Format {
    /// The extension of its files, without the dot.
    pub fn extension(&self) -> &str {
        self.0.extensions.first().map_or("", String::as_str)
    }

    /// Whether it reads the settings of `G`.
    pub(crate) fn uses<G: Group>(&self) -> bool {
        self.0.settings.iter().any(|id| id == G::ID)
    }

    /// Asks the module to export `source` with `options`, called as the source's track is.
    fn ask<T>(
        &self,
        source: &mut dyn Source,
        options: &Options,
        call: impl AsyncFnOnce(Exporter<'_>, &Order, &mut [Box<dyn Source + '_>]) -> Result<T, ExportError>,
    ) -> Result<T, ExportError> {
        let order = Order {
            format: self.0.id.clone(),
            title: source.track().name.clone(),
            program: format!("Scopewright {}", env!("CARGO_PKG_VERSION")),
            facts: Vec::new(),
            settings: options.groups(self)?,
        };
        let (module, cx) = (module(), CallContext::local());
        block_on(call(Exporter::new(&module, &cx), &order, &mut [Box::new(source)]))
    }

    /// What it says to `source` with `options`: above all what it does not hold exactly.
    pub(crate) fn check(&self, source: &mut dyn Source, options: &Options) -> Result<VerdictOwned, ExportError> {
        self.ask(source, options, async |exporter, order, sources| exporter.check(order, sources).await)
    }

    /// Writes `source` to `output`.
    pub(crate) fn export_to(&self, source: &mut dyn Source, options: &Options, output: &mut dyn Output) -> Result<Done, ExportError> {
        let on = |_: Progress| ControlFlow::Continue(());
        self.ask(source, options, async |exporter, order, sources| {
            exporter.export_to(order, sources, vec![Box::new(output)], &on).await
        })
    }
}

/// Writes `source` as `format` with `options` to the file `path`, over one that is there. The file appears whole at the
/// end. `pace` is told the progress and stops the export with `Break`.
///
/// # Errors
///
/// [ExportError::Stopped] when `pace` stopped it; else what failed.
pub fn export(source: &mut dyn Source, format: &Format, options: &Options, path: &Path, pace: Pace<'_>) -> Result<Done, ExportError> {
    format.ask(source, options, async |exporter, order, sources| {
        exporter.export(order, sources, &[path.to_owned()], pace).await
    })
}
