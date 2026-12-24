//! The modules that write files, and a format of one with the settings in force.

use crate::first::{bounded, first};
use crate::settings::{self, Layers};
use core::ops::ControlFlow;
use eventfull_export_host::api::{ExportModuleDyn, FormatInfoOwned, Formats, ShapeKind, VerdictOwned};
use eventfull_export_host::{ExportError, Exporter, Order, Output, Progress, Source};
use eventfull_export_module::Module;
use eventfull_export_module::settings::Group;
use eventfull_export_text::{Csv, Tsv};
use eventfull_export_xlsx::Xlsx;
use eventfull_module_api::{GroupValueOwned, ServedOwned, Shape, ShapeOwned};
use eventfull_module_host::{Dropped, GroupModel, ModelError};
use futures_lite::future::block_on;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_session_api::{EXPORT_FORMATS_MAX, EXPORT_MODULES_MAX, ExportFormatOwned, ExportGroupOwned, ExportModuleInfoOwned, ExportRefused};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrap as _, DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

/// The id of the module that is part of the app.
pub const BUILT_IN: &str = "tech.vhrd.scopewright";

/// The export modules this app has. Cloning shares them.
#[derive(Clone)]
pub struct Modules(Arc<[Known]>);

/// A module, with what it says about itself read.
struct Known {
    module: Box<dyn ExportModuleDyn + Send + Sync>,
    shape: ShapeOwned,
    formats: Vec<FormatInfoOwned>,
    groups: Vec<GroupModel>,
}

/// Why a module is not taken.
#[derive(Debug)]
pub enum ModuleError {
    /// What it says about itself is no wire value.
    Shape(ww_api::shrink_wrap::Error),
    /// It serves no export formats this version reads.
    Formats(String),
    /// The settings of a group do not read.
    Group {
        /// The group.
        id: String,
        /// Why.
        error: ModelError,
    },
}

impl core::fmt::Display for ModuleError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Shape(e) => write!(f, "the module's description is not read: {e:?}"),
            Self::Formats(why) => write!(f, "the module's formats are not read: {why}"),
            Self::Group { id, error } => write!(f, "the settings of {id} are not read: {error}"),
        }
    }
}

impl core::error::Error for ModuleError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Group { error, .. } => Some(error),
            Self::Shape(_) | Self::Formats(_) => None,
        }
    }
}

impl Modules {
    /// The formats that are part of the app: CSV, a workbook and tab-separated values.
    ///
    /// # Errors
    ///
    /// [ModuleError], a fault of this app.
    pub fn built_in() -> Result<Self, ModuleError> {
        let module = Module::new(BUILT_IN, "Scopewright", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_LICENSE"))
            .format(Csv)
            .format(Xlsx)
            .format(Tsv);
        let shape = module.shape().map_err(ModuleError::Shape)?;
        Ok(Self([Known::new(Box::new(module), shape)?].into()))
    }

    /// The modules, as the command lists them.
    pub fn list(&self) -> MaxLen<Vec<ExportModuleInfoOwned>, EXPORT_MODULES_MAX> {
        first(self.0.iter().map(|known| {
            ExportModuleInfoOwned {
                id: bounded(&known.shape.module),
                label: bounded(&known.shape.label),
                version: bounded(&known.shape.version),
                licence: bounded(&known.shape.licence),
                groups: first(
                    known
                        .shape
                        .groups
                        .iter()
                        .map(|group| ExportGroupOwned { id: bounded(&group.id), label: bounded(&group.label) }),
                ),
            }
        }))
    }

    /// The formats of every module, as the command lists them.
    pub fn formats(&self) -> MaxLen<Vec<ExportFormatOwned>, EXPORT_FORMATS_MAX> {
        first(self.all().map(|(known, info)| ExportFormatOwned {
            id: bounded(&name(known, info)),
            label: bounded(&info.label),
            about: bounded(&info.about),
            extension: bounded(extension(info)),
            groups: first(info.settings.iter().map(|group| bounded(group))),
        }))
    }

    /// Every format with its module.
    fn all(&self) -> impl Iterator<Item = (&Known, &FormatInfoOwned)> {
        self.0.iter().flat_map(|known| known.formats.iter().map(move |info| (known, info)))
    }

    /// The settings groups of every module, each once.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &GroupModel> {
        let all = self.0.iter().flat_map(|known| &known.groups).enumerate();
        let seen = |at: usize, id: &str| self.0.iter().flat_map(|known| &known.groups).take(at).any(|group| group.id() == id);
        all.filter(move |(at, group)| !seen(*at, group.id())).map(|(_, group)| group)
    }

    /// Every format, called as the commands call it, with its modules' own settings.
    pub(crate) fn every(&self) -> impl Iterator<Item = Result<Chosen, ExportRefused>> {
        self.all().map(|(known, info)| self.choose(&name(known, info), &Layers::default()))
    }

    /// The format a command calls `id`, with the settings of `layers` merged over its module's own.
    ///
    /// # Errors
    ///
    /// [ExportRefused::UnknownFormat], or [ExportRefused::Settings] for a layer that is no settings.
    pub fn choose(&self, id: &str, layers: &Layers<'_>) -> Result<Chosen, ExportRefused> {
        let place = |(at, known): (usize, &Known)| known.formats.iter().find(|info| name(known, info) == id).map(|info| (at, info.clone()));
        let (at, info) = self.0.iter().enumerate().find_map(place).ok_or(ExportRefused::UnknownFormat)?;
        let known = self.0.get(at).ok_or(ExportRefused::UnknownFormat)?;
        let (settings, dropped) = settings::merged(&known.groups, &info.settings, layers)?;
        Ok(Chosen {
            modules: self.clone(),
            at,
            id: id.to_owned(),
            info,
            settings,
            dropped,
        })
    }
}

impl Known {
    fn new(module: Box<dyn ExportModuleDyn + Send + Sync>, shape: ShapeOwned) -> Result<Self, ModuleError> {
        let served = |served: &&ServedOwned| served.contract.crate_id == eventfull_export_host::api::CONTRACT.id;
        let about = &shape
            .serves
            .iter()
            .find(served)
            .ok_or_else(|| ModuleError::Formats("it serves none".to_owned()))?
            .about;
        // Read as the contract checks them, then taken whole.
        let bytes = shape.to_ww_bytes_owned().map_err(ModuleError::Shape)?;
        let whole = Shape::from_ww_bytes(&bytes).map_err(ModuleError::Shape)?;
        Formats::of(&whole).map_err(|e| ModuleError::Formats(e.to_string()))?;
        let formats = eventfull_export_host::api::FormatsOwned::from_ww_bytes_owned(about)
            .map_err(ModuleError::Shape)?
            .formats;
        let read = |group| GroupModel::read(group).map_err(|error| ModuleError::Group { id: group.id.clone(), error });
        let groups = shape.groups.iter().map(read).collect::<Result<_, _>>()?;
        Ok(Self { module, shape, formats, groups })
    }
}

/// What the commands call the format of `info`: `module/format`.
fn name(known: &Known, info: &FormatInfoOwned) -> String {
    format!("{}/{}", known.shape.module, info.id)
}

/// The extension of the files of `info`.
fn extension(info: &FormatInfoOwned) -> &str {
    info.extensions.first().map_or("", String::as_str)
}

/// A format of a module with the settings in force.
pub struct Chosen {
    modules: Modules,
    /// The place of its module.
    at: usize,
    id: String,
    info: FormatInfoOwned,
    settings: Vec<GroupValueOwned>,
    dropped: Vec<(String, Dropped)>,
}

impl Chosen {
    /// What the commands call it.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The extension of its files, without the dot.
    pub fn extension(&self) -> &str {
        extension(&self.info)
    }

    /// Whether it takes data of `shape` as it is.
    pub(crate) fn takes(&self, shape: ShapeKind) -> bool {
        self.info.takes.iter().any(|takes| takes.shape == shape)
    }

    /// The settings of a layer it does not take, by group.
    pub(crate) fn dropped(&self) -> &[(String, Dropped)] {
        &self.dropped
    }

    /// The value of group `G`, its defaults where the format does not use it.
    pub(crate) fn group<G: Group>(&self) -> G {
        let value = self.settings.iter().find(|value| value.group == G::ID);
        value.and_then(|value| G::from_ww_bytes_owned(&value.value).ok()).unwrap_or_default()
    }

    /// The same format, without a word in its files on where the data comes from.
    pub(crate) fn plain(mut self) -> Self {
        use eventfull_export_module::settings::OriginSettings;
        let bytes = OriginSettings { facts: false }.to_ww_bytes_owned();
        if let (Some(value), Ok(bytes)) = (self.settings.iter_mut().find(|value| value.group == OriginSettings::ID), bytes) {
            value.value = bytes;
        }
        self
    }

    /// Calls the module about the data called `title`.
    fn ask<T>(&self, title: &str, call: impl AsyncFnOnce(Exporter<'_>, &Order) -> Result<T, ExportError>) -> Result<T, ExportError> {
        let Some(known) = self.modules.0.get(self.at) else {
            return Err(ExportError::Answer("it is gone".to_owned()));
        };
        let cx = CallContext::local();
        let order = Order {
            format: self.info.id.clone(),
            title: title.to_owned(),
            program: format!("Scopewright {}", env!("CARGO_PKG_VERSION")),
            facts: Vec::new(),
            settings: self.settings.clone(),
        };
        block_on(call(Exporter::new(&*known.module, &cx), &order))
    }

    /// What the format says to `sources`: its files, and what it does not hold exactly.
    pub(crate) fn check(&self, title: &str, sources: &[Box<dyn Source>]) -> Result<VerdictOwned, ExportError> {
        self.ask(title, async |exporter, order| exporter.check(order, sources).await)
    }

    /// Writes `sources` to `targets`.
    pub(crate) fn export(
        &self,
        title: &str,
        sources: &mut [Box<dyn Source>],
        targets: &[PathBuf],
        pace: Pace<'_>,
    ) -> Result<(), ExportError> {
        self.ask(title, async |exporter, order| exporter.export(order, sources, targets, pace).await)
            .map(|_| ())
    }

    /// Writes `sources` to `output`, the only file.
    pub(crate) fn export_to(&self, title: &str, sources: &mut [Box<dyn Source>], output: &mut dyn Output) -> Result<(), ExportError> {
        let on = |_: Progress| ControlFlow::Continue(());
        self.ask(title, async |exporter, order| exporter.export_to(order, sources, vec![Box::new(output)], &on).await)
            .map(|_| ())
    }
}

/// What an export tells its progress to: it answers whether to go on.
pub type Pace<'a> = &'a dyn Fn(Progress) -> ControlFlow<()>;

/// The files `verdict` names for `path`.
pub(crate) fn targets(path: &Path, verdict: &VerdictOwned) -> Vec<PathBuf> {
    eventfull_export_host::targets(path, verdict)
}
