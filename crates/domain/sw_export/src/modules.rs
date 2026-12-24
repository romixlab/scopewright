//! The modules that write files, and a format of one with the settings in force.
//!
//! One module is part of the app. The others are programs of their own, found in folders: [Modules::with_programs] takes
//! what was found, and only those the person allowed give formats and settings. A program is started by [Chosen::start],
//! once for each export, through the [Starts] the caller gives.

use crate::first::{bounded, first};
use crate::settings::{self, Layers};
use core::ops::ControlFlow;
use eventfull_export_can::{Asc, Candump, Pcapng};
use eventfull_export_host::api::{ExportModuleDyn, FormatInfoOwned, Formats, ShapeKind, VerdictOwned};
use eventfull_export_host::{ExportError, Exporter, Order, Output, Progress, Source};
use eventfull_export_json::Json;
use eventfull_export_module::Module;
use eventfull_export_module::settings::Group;
use eventfull_export_npy::Npy;
use eventfull_export_sound::{Flac, Wav};
use eventfull_export_text::{Csv, Tsv};
use eventfull_export_vcd::Vcd;
use eventfull_export_xlsx::Xlsx;
use eventfull_module_api::{
    GroupValueOwned, PermissionKindOwned, PermissionOwned, ServedOwned, SettingsGroupOwned, Shape, ShapeOwned, is_own_group,
};
use eventfull_module_host::{Dropped, Grants, GroupModel, ModelError, ModuleFile, Standing};
use futures_lite::future::{block_on, or};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_session_api::{
    EXPORT_FORMATS_MAX, EXPORT_MODEL_MAX, EXPORT_MODULES_MAX, ExportFormatOwned, ExportGroupOwned, ExportModuleInfoOwned,
    ExportModuleState, ExportPermissionKind, ExportPermissionOwned, ExportRefused,
};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrap as _, DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

/// The id of the module that is part of the app.
pub const BUILT_IN: &str = "tech.vhrd.scopewright";

/// Why a program the person never allowed is not used.
const NOT_ALLOWED: &str = "New, not started: you allow it in the Settings window, page Export programs.";
/// Why a program that changed is not used.
const CHANGED: &str = "Its files are not those you allowed. It is not started until you allow them in the Settings window.";
/// Why a program that lacks a permission is not used.
const LACKING: &str = "It cannot work without a permission you took back. The Settings window grants it again.";
/// Why a program that takes the name of the app's own module is not used.
const TAKES_OWN: &str = "Its id, or that of one of its settings, is one of Scopewright's own.";
/// Why the second program of an id is not used.
const TWICE: &str = "Another program with the same id is in use.";
/// Why a program that claims a setting of another module is not used.
const TAKES_OTHERS: &str = "One of its settings belongs to another program you allowed.";

/// The export modules this app has. Cloning shares them.
#[derive(Clone)]
pub struct Modules {
    /// Those in use: the app's own first, then the programs the person allowed.
    known: Arc<[Arc<Known>]>,
    /// All of them, those not in use too, as the command lists them.
    listed: Arc<[ExportModuleInfoOwned]>,
}

/// A program found in a module folder.
#[derive(Debug)]
pub struct Installed {
    /// Its file name, as a person may see it.
    pub program: String,
    /// What its files say and how it stands with the person, or why its files do not read.
    pub module: Result<(ModuleFile, Standing), String>,
}

/// Tells whether what waits is to stop.
pub type Stopping = Arc<dyn Fn() -> bool + Send + Sync>;

/// Starts the programs of modules.
pub trait Starts: Send + Sync {
    /// Starts the program of `file` and waits until it serves, as long as `stopping` does not say to stop. The person's
    /// permission is asked for again here.
    ///
    /// # Errors
    ///
    /// [StartFailed]. Nothing is left running.
    fn start(&self, file: &ModuleFile, stopping: Stopping) -> Result<Arc<dyn Program>, StartFailed>;
}

/// A started program of a module. It ends when the last hold on it is dropped.
pub trait Program: Send + Sync {
    /// The module it serves.
    fn module(&self) -> &dyn ExportModuleDyn;

    /// Ready once the export it was started for is to stop.
    fn stopped(&self) -> BoxFuture<'_, ()>;

    /// What it wrote to standard error so far, the last of it.
    fn said(&self) -> String;
}

/// Why a program did not start.
#[derive(Debug)]
pub enum StartFailed {
    /// It was to stop before it served.
    Stopped,
    /// It was refused or did not come up.
    Failed(Box<dyn core::error::Error + Send + Sync>),
}

impl core::fmt::Display for StartFailed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stopped => f.write_str("the export was stopped while its program started"),
            Self::Failed(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for StartFailed {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Stopped => None,
            Self::Failed(e) => e.source(),
        }
    }
}

/// Where the calls of a module go.
enum Served {
    /// To the module in this process.
    Here(Box<dyn ExportModuleDyn + Send + Sync>),
    /// To a program of its own, once it is started.
    Program { file: Box<ModuleFile>, starts: Arc<dyn Starts> },
}

/// A module, with what it says about itself read.
struct Known {
    served: Served,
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
            .format(Tsv)
            .format(Json)
            .format(Npy)
            .format(Wav)
            .format(Flac)
            .format(Vcd)
            .format(Candump)
            .format(Asc)
            .format(Pcapng);
        let shape = module.shape().map_err(ModuleError::Shape)?;
        let known = Known::new(Served::Here(Box::new(module)), shape)?;
        let listed = info(&known.shape, &known.formats, &Entry::built_in());
        Ok(Self { known: [Arc::new(known)].into(), listed: [listed].into() })
    }

    /// The app's own modules of these, and those of `installed`. A program that `starts` can start gives formats and
    /// settings where the person allowed it; every other one is only listed, with why. Of two programs of one id the
    /// first counts.
    #[must_use]
    pub fn with_programs(&self, installed: Vec<Installed>, starts: &Arc<dyn Starts>) -> Self {
        let own = self.known.iter().filter(|known| matches!(known.served, Served::Here(_)));
        let mut known: Vec<Arc<Known>> = own.cloned().collect();
        let own = self.listed.iter().filter(|info| info.state == ExportModuleState::BuiltIn);
        let mut listed: Vec<ExportModuleInfoOwned> = own.cloned().collect();
        let allowed: Vec<String> = installed.iter().filter_map(allowed_id).collect();
        for Installed { program, module } in installed {
            let (file, standing) = match module {
                Ok(module) => module,
                Err(why) => {
                    listed.push(unread(&program, &why));
                    continue;
                }
            };
            let read = Known::new(Served::Program { file: Box::new(file.clone()), starts: Arc::clone(starts) }, file.shape.clone());
            let formats = read.as_ref().map_or(&[][..], |module| module.formats.as_slice());
            let mut entry = Entry::of(&program, &standing);
            let refused = eventfull_export_host::api::CONTRACT.check(&file.shape).map_err(|e| e.to_string());
            let refused = refused.and_then(|()| read.as_ref().map_or_else(|e| Err(e.to_string()), |_| Ok(())));
            if let Err(why) = refused.and_then(|()| clash(&file.shape, &standing, (&known, &allowed))) {
                entry.state = ExportModuleState::Unusable;
                entry.why = Some(why);
            }
            listed.push(info(&file.shape, formats, &entry));
            if entry.state == ExportModuleState::Allowed {
                known.extend(read.ok().map(Arc::new));
            }
        }
        Self { known: known.into(), listed: listed.into() }
    }

    /// The modules, as the command lists them.
    pub fn list(&self) -> MaxLen<Vec<ExportModuleInfoOwned>, EXPORT_MODULES_MAX> {
        first(self.listed.iter().cloned())
    }

    /// Why the program at `at` of those given to [Self::with_programs] cannot be used, whatever the person allows.
    pub fn refusal(&self, at: usize) -> Option<&str> {
        let own = self.listed.iter().filter(|info| info.state == ExportModuleState::BuiltIn).count();
        let info = self.listed.get(own.checked_add(at)?)?;
        info.why.as_ref().filter(|_| info.state == ExportModuleState::Unusable).map(|why| why.as_str())
    }

    /// The model of settings group `id`, as its module gives it.
    ///
    /// # Errors
    ///
    /// [ExportRefused::Settings] for a group of no module in use.
    pub fn group_model(&self, id: &str) -> Result<MaxLen<Vec<u8>, EXPORT_MODEL_MAX>, ExportRefused> {
        let mut groups = self.known.iter().flat_map(|known| &known.shape.groups);
        let group = groups.find(|group| group.id == id).ok_or(ExportRefused::Settings)?;
        MaxLen::new(group.model.clone()).map_err(|_long| ExportRefused::Settings)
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
        self.known.iter().flat_map(|known| known.formats.iter().map(move |info| (&**known, info)))
    }

    /// The settings groups of every module, each once.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &GroupModel> {
        let all = self.known.iter().flat_map(|known| &known.groups).enumerate();
        let seen = |at: usize, id: &str| self.known.iter().flat_map(|known| &known.groups).take(at).any(|group| group.id() == id);
        all.filter(move |(at, group)| !seen(*at, group.id())).map(|(_, group)| group)
    }

    /// Every format, called as the commands call it, with its modules' own settings, only to ask what it takes. No program
    /// is started for that: a format of one answers what its description says, and refuses the rest at the export.
    pub(crate) fn every(&self) -> impl Iterator<Item = Result<Chosen, ExportRefused>> {
        self.all().map(|(known, info)| {
            let chosen = self.choose(&name(known, info), &Layers::default())?;
            Ok(Chosen { only_asked: true, ..chosen })
        })
    }

    /// The format a command calls `id`, with the settings of `layers` merged over its module's own.
    ///
    /// # Errors
    ///
    /// [ExportRefused::UnknownFormat], or [ExportRefused::Settings] for a layer that is no settings.
    pub fn choose(&self, id: &str, layers: &Layers<'_>) -> Result<Chosen, ExportRefused> {
        let place = |known: &Arc<Known>| {
            let info = known.formats.iter().find(|info| name(known, info) == id)?;
            Some((Arc::clone(known), info.clone()))
        };
        let (known, info) = self.known.iter().find_map(place).ok_or(ExportRefused::UnknownFormat)?;
        let (settings, dropped) = settings::merged(&known.groups, &info.settings, layers)?;
        Ok(Chosen {
            known,
            started: None,
            only_asked: false,
            id: id.to_owned(),
            info,
            settings,
            dropped,
        })
    }
}

/// How a module is listed.
struct Entry<'a> {
    program: &'a str,
    state: ExportModuleState,
    why: Option<String>,
    grants: Grants,
}

impl<'a> Entry<'a> {
    /// The module that is part of the app.
    fn built_in() -> Self {
        Self {
            program: "",
            state: ExportModuleState::BuiltIn,
            why: None,
            grants: Grants::default(),
        }
    }

    /// The program called `program`, which stands so.
    fn of(program: &'a str, standing: &Standing) -> Self {
        let (state, why, grants) = match standing {
            Standing::Allowed(grants) => (ExportModuleState::Allowed, None, *grants),
            Standing::New | Standing::Overlapping { .. } => (ExportModuleState::New, Some(NOT_ALLOWED), Grants::default()),
            Standing::Changed { .. } => (ExportModuleState::Changed, Some(CHANGED), Grants::default()),
            Standing::Lacking { .. } => (ExportModuleState::Lacking, Some(LACKING), Grants::default()),
        };
        Self { program, state, why: why.map(str::to_owned), grants }
    }
}

/// The module of `shape` with `formats` as the command lists it.
fn info(shape: &ShapeOwned, formats: &[FormatInfoOwned], entry: &Entry<'_>) -> ExportModuleInfoOwned {
    let group = |group: &SettingsGroupOwned| ExportGroupOwned { id: bounded(&group.id), label: bounded(&group.label) };
    ExportModuleInfoOwned {
        id: bounded(&shape.module),
        label: bounded(&shape.label),
        version: bounded(&shape.version),
        licence: bounded(&shape.licence),
        groups: first(shape.groups.iter().map(group)),
        formats: first(formats.iter().map(|info| bounded(&info.label))),
        program: bounded(entry.program),
        state: entry.state,
        why: entry.why.as_deref().map(bounded),
        permissions: first(shape.needs.permissions.iter().map(|asked| permission(asked, &entry.grants))),
    }
}

/// The program called `program` whose files do not read, for `why`.
fn unread(program: &str, why: &str) -> ExportModuleInfoOwned {
    ExportModuleInfoOwned {
        id: bounded(""),
        label: bounded(program),
        version: bounded(""),
        licence: bounded(""),
        groups: MaxLen::default(),
        formats: MaxLen::default(),
        program: bounded(program),
        state: ExportModuleState::Unusable,
        why: Some(bounded(why)),
        permissions: MaxLen::default(),
    }
}

/// `asked` with whether `grants` has it.
fn permission(asked: &PermissionOwned, grants: &Grants) -> ExportPermissionOwned {
    let (kind, size, device) = match &asked.kind {
        PermissionKindOwned::Memory(most) => (ExportPermissionKind::Memory, Some(*most), ""),
        PermissionKindOwned::TemporaryFiles(most) => (ExportPermissionKind::TemporaryFiles, Some(*most), ""),
        PermissionKindOwned::Gpu => (ExportPermissionKind::Gpu, None, ""),
        PermissionKindOwned::Network => (ExportPermissionKind::Network, None, ""),
        PermissionKindOwned::Device(device) => (ExportPermissionKind::Device, None, device.label.as_str()),
        PermissionKindOwned::Newer(_) => (ExportPermissionKind::Other, None, ""),
    };
    ExportPermissionOwned {
        kind,
        size,
        device: bounded(device),
        required: asked.required,
        granted: grants.covers(&asked.kind),
        reason: bounded(&asked.reason),
    }
}

/// The module's id, where the person allowed it.
fn allowed_id(installed: &Installed) -> Option<String> {
    let (file, standing) = installed.module.as_ref().ok()?;
    matches!(standing, Standing::Allowed(_)).then(|| file.shape.module.clone())
}

/// Refuses the module of `shape` where it takes a name of the app's own, or, once allowed, the id of a module of `known`
/// or a setting of another one of `allowed`, the ids of all that are.
fn clash(shape: &ShapeOwned, standing: &Standing, (known, allowed): (&[Arc<Known>], &[String])) -> Result<(), String> {
    let mut names = shape.groups.iter().map(|group| &group.id).chain([&shape.module]);
    if names.any(|name| is_own_group(BUILT_IN, name) || is_own_group(name, BUILT_IN)) {
        return Err(TAKES_OWN.to_owned());
    }
    if !matches!(standing, Standing::Allowed(_)) {
        return Ok(());
    }
    if known.iter().any(|other| other.shape.module == shape.module) {
        return Err(TWICE.to_owned());
    }
    // the longest id a setting continues owns it
    let own = |group: &str| {
        if is_own_group(&shape.module, group) {
            shape.module.len()
        } else {
            0
        }
    };
    let others = |group: &str| {
        allowed
            .iter()
            .any(|other| *other != shape.module && other.len() > own(group) && is_own_group(other, group))
    };
    if shape.groups.iter().any(|group| others(&group.id)) {
        return Err(TAKES_OTHERS.to_owned());
    }
    Ok(())
}

impl Known {
    fn new(served: Served, shape: ShapeOwned) -> Result<Self, ModuleError> {
        let is_export = |served: &&ServedOwned| served.contract.crate_id == eventfull_export_host::api::CONTRACT.id;
        let about = &shape
            .serves
            .iter()
            .find(is_export)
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
        Ok(Self { served, shape, formats, groups })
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
    /// Its module.
    known: Arc<Known>,
    /// The program of its module, once started.
    started: Option<Arc<dyn Program>>,
    /// Whether it is only asked what it takes, which starts nothing.
    only_asked: bool,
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

    /// What a person calls its module where that is a program of its own; `None` for the app's own.
    pub fn program(&self) -> Option<&str> {
        match self.known.served {
            Served::Here(_) => None,
            Served::Program { .. } => Some(&self.known.shape.label),
        }
    }

    /// Its module's program, once started: what it said is there also after the format is used up.
    pub fn started(&self) -> Option<Arc<dyn Program>> {
        self.started.clone()
    }

    /// Starts the program of its module, one of its own for this use, and waits until it serves. Without a program it does
    /// nothing. It blocks: never call it on the thread of a window.
    ///
    /// # Errors
    ///
    /// [StartFailed]; `stopping` said to stop, among others.
    pub fn start(&mut self, stopping: Stopping) -> Result<(), StartFailed> {
        if let Served::Program { file, starts } = &self.known.served {
            self.started = Some(starts.start(file, stopping)?);
        }
        Ok(())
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
        let cx = CallContext::local();
        let order = Order {
            format: self.info.id.clone(),
            title: title.to_owned(),
            program: format!("Scopewright {}", env!("CARGO_PKG_VERSION")),
            facts: Vec::new(),
            settings: self.settings.clone(),
        };
        match (&self.known.served, &self.started) {
            (Served::Here(module), _) => block_on(call(Exporter::new(&**module, &cx), &order)),
            (Served::Program { .. }, Some(program)) => {
                let stopped = async {
                    program.stopped().await;
                    Err(ExportError::Stopped)
                };
                // a call that hangs is given up at once: the program ends with the last hold on it
                block_on(or(call(Exporter::new(program.module(), &cx), &order), stopped))
            }
            (Served::Program { .. }, None) => Err(ExportError::Answer("its program is not started".to_owned())),
        }
    }

    /// What the format says to `sources`: its files, and what it does not hold exactly.
    pub(crate) fn check(&self, title: &str, sources: &[Box<dyn Source>]) -> Result<VerdictOwned, ExportError> {
        if self.only_asked && matches!(self.known.served, Served::Program { .. }) {
            return Ok(VerdictOwned { losses: Vec::new(), files: Vec::new() });
        }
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
