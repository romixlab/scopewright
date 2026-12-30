//! The modules that write files, and a format of one with the settings in force.
//!
//! One module is part of the app. The others are programs of their own, found in folders: [Modules::with_programs] takes
//! what was found, and only those the person allowed give formats and settings. A program is started by [Chosen::start],
//! once for each export, through the [Starts] the caller gives.

use crate::first::{bounded, first};
use crate::listed::{Entry, for_others, info, unread};
use crate::opened::Given;
use crate::raw::Raw;
use crate::settings::{self, Layers};
use crate::starts::{Program, StartFailed, StartedBy, Starts, Stopping};
use core::ops::ControlFlow;
use eventfull_export_arrow::Arrow;
use eventfull_export_can::{Asc, Candump, Pcapng};
use eventfull_export_host::api::{FormatInfoOwned, Formats, Preview, ShapeKind, VerdictOwned};
use eventfull_export_host::{BlockModule, ExportError, Exporter, Order, Output, Progress, Source};
use eventfull_export_iq::Iq;
use eventfull_export_json::Json;
use eventfull_export_module::Module;
use eventfull_export_module::settings::Group;
use eventfull_export_npy::Npy;
use eventfull_export_sound::{Flac, Wav};
use eventfull_export_text::{Csv, Tsv};
use eventfull_export_vcd::Vcd;
use eventfull_export_xlsx::Xlsx;
use eventfull_module_api::{GroupValueOwned, ServedOwned, Shape, ShapeOwned, is_own_group};
#[cfg(not(target_arch = "wasm32"))]
use eventfull_module_host::{Confinement, OpenPart, stays_open};
use eventfull_module_host::{Dropped, Grants, GroupModel, ModelError, ModuleFile, Standing};
use futures_lite::future::{block_on, or};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_exports_api::{
    EXPORT_FORMATS_MAX, EXPORT_MODEL_MAX, EXPORT_MODULES_MAX, ExportFormatOwned, ExportModuleInfoOwned, ExportModuleState, ExportRefused,
};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrap as _, DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
#[cfg(not(target_arch = "wasm32"))]
use ww_si::Bytes;

/// The id of the module that is part of the app.
pub const BUILT_IN: &str = "tech.vhrd.scopewright";

/// The formats of that module that write more than one file: the extensions of those beside the first.
const BESIDE: [(&str, &[&str]); 1] = [("sigmf", &["sigmf-meta"])];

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

/// Where the calls of a module go.
enum Served {
    /// To the module in this process.
    Here(Box<Module>),
    /// To a program of its own, once it is started.
    Program {
        file: Box<ModuleFile>,
        starts: Arc<dyn Starts>,
        /// What the person allowed it, as the look that found it read it.
        grants: Grants,
        /// Whether it can open connections with them.
        has_network: bool,
    },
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
    /// The formats that are part of the app: tables, arrays, sounds, frames, levels and recorded samples.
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
            .format(Pcapng)
            .format(Arrow)
            .block_format(Iq)
            .block_format(Raw);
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
            let grants = if let Standing::Allowed(grants) = &standing {
                *grants
            } else {
                Grants::default()
            };
            let served = Served::Program {
                file: Box::new(file.clone()),
                starts: Arc::clone(starts),
                grants,
                has_network: matches!(standing, Standing::Allowed(_)) && connects(&file, &grants),
            };
            let read = Known::new(served, file.shape.clone());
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

    /// The same for an agent, a tool or a script: of a program the person has not allowed only its id and its state.
    pub fn list_for_others(&self) -> MaxLen<Vec<ExportModuleInfoOwned>, EXPORT_MODULES_MAX> {
        first(self.listed.iter().map(for_others))
    }

    /// Whether the format a command calls `id` is of a program that can open connections, so that what it is told may leave
    /// this PC. Without an `id`: whether any is.
    pub fn has_network(&self, id: Option<&str>) -> bool {
        let is_asked = |known: &Known| id.is_none_or(|id| known.formats.iter().any(|info| name(known, info) == id));
        let mut asked = self.known.iter().filter(|known| is_asked(known));
        asked.any(|known| matches!(known.served, Served::Program { has_network: true, .. }))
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
            says_label: bounded(&info.label),
            says_about: bounded(&info.about),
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
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            id: id.to_owned(),
            info,
            settings,
            dropped,
        })
    }
}

/// Whether the program of `file` can open connections with `grants`. A system that does not keep a program from it leaves
/// that to every one.
#[cfg(not(target_arch = "wasm32"))]
fn connects(file: &ModuleFile, grants: &Grants) -> bool {
    // the memory it has says nothing of its connections
    let confinement = Confinement::of(file, grants, PathBuf::new(), Bytes::new(0));
    let is_network = |part: &OpenPart| matches!(part, OpenPart::Tcp | OpenPart::Udp | OpenPart::OtherNetwork);
    stays_open(&confinement).iter().any(is_network)
}

/// Whether the program of a module can open connections with `grants`: none starts in a browser.
#[cfg(target_arch = "wasm32")]
const fn connects(_file: &ModuleFile, grants: &Grants) -> bool {
    grants.network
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
    /// The version of the app its files name as their writer.
    app_version: String,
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

    /// The extension of its files that `file` ends in, else that of its first: the files beside the first one have others.
    pub fn extension_of(&self, file: &Path) -> &str {
        let beside: &[&str] = match self.known.served {
            Served::Here(_) => BESIDE.iter().find(|(id, _)| *id == self.info.id).map_or(&[][..], |(_, beside)| *beside),
            Served::Program { .. } => &[],
        };
        let is_of = |extension: &&&str| file.extension().is_some_and(|found| found.eq_ignore_ascii_case(**extension));
        beside.iter().find(is_of).copied().unwrap_or(self.extension())
    }

    /// Whether it goes back in its file once the data is written, as a sound does to its head: such a file cannot go to a
    /// pipe as it is made.
    pub fn goes_back(&self) -> bool {
        self.preview() == Preview::Sound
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

    /// Starts the program of its module, one of its own for this use, for `by`, and waits until it serves. Without a program
    /// it does nothing. It blocks: never call it on the thread of a window.
    ///
    /// # Errors
    ///
    /// [StartFailed]; `stopping` said to stop, among others.
    pub fn start(&mut self, by: StartedBy, stopping: Stopping) -> Result<(), StartFailed> {
        if let Served::Program { file, starts, grants, .. } = &self.known.served {
            self.started = Some(starts.start((file, grants), by, stopping)?);
        }
        Ok(())
    }

    /// How it is shown before the export.
    pub(crate) fn preview(&self) -> Preview {
        self.info.preview
    }

    /// Whether its program can open connections, so that what it is told may leave this PC.
    #[must_use]
    pub fn has_network(&self) -> bool {
        matches!(self.known.served, Served::Program { has_network: true, .. })
    }

    /// The start of the file it would write of `sources`, with their first `rows_max` rows.
    pub(crate) fn start_of(&self, title: &str, sources: &mut [Box<dyn Source>], rows_max: usize) -> Result<Vec<u8>, ExportError> {
        let on = |_: Progress| ControlFlow::Continue(());
        self.ask(title, async |exporter, _, order| exporter.preview(order, sources, rows_max, &on).await)
    }

    /// Whether it reads samples as the store holds them, so that those of a run still written have to be sealed first.
    pub fn takes_blocks(&self) -> bool {
        self.takes(ShapeKind::SampleBlocks)
    }

    /// Whether it takes data of `shape` as it is.
    pub(crate) fn takes(&self, shape: ShapeKind) -> bool {
        self.info.takes.iter().any(|takes| takes.shape == shape)
    }

    /// Whether its files hold the runs of a lane of `shape` apart, each a track of its own. A program is given one track.
    pub(crate) fn takes_runs(&self, shape: ShapeKind) -> bool {
        let is_own = matches!(self.known.served, Served::Here(_));
        is_own && self.info.takes.iter().any(|takes| takes.shape == shape && takes.tracks_max > 1)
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

    /// The same format, whose files name version `version` of the app as their writer.
    #[must_use]
    pub fn written_by(self, version: &str) -> Self {
        Self { app_version: version.to_owned(), ..self }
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

    /// Calls the module about the data called `title`: `call` gets what exports through it, and the module itself.
    fn ask<T>(
        &self,
        title: &str,
        call: impl AsyncFnOnce(Exporter<'_>, &dyn BlockModule, &Order) -> Result<T, ExportError>,
    ) -> Result<T, ExportError> {
        let cx = CallContext::local();
        let order = Order {
            format: self.info.id.clone(),
            title: title.to_owned(),
            program: format!("Scopewright {}", self.app_version),
            facts: Vec::new(),
            settings: self.settings.clone(),
        };
        match (&self.known.served, &self.started) {
            (Served::Here(module), _) => block_on(call(Exporter::new(&**module, &cx), &**module, &order)),
            (Served::Program { .. }, Some(program)) => {
                let stopped = async {
                    program.stopped().await;
                    Err(ExportError::Stopped)
                };
                // a call that hangs is given up at once: the program ends with the last hold on it
                let module = program.module();
                block_on(or(call(Exporter::new(module.calls(), &cx), module, &order), stopped))
            }
            (Served::Program { .. }, None) => Err(ExportError::Answer("its program is not started".to_owned())),
        }
    }

    /// What the format says to what is `given`: its files, and what it does not hold exactly. A program is asked without the
    /// title and the facts.
    pub(crate) fn check(&self, title: &str, given: &Given) -> Result<VerdictOwned, ExportError> {
        if self.only_asked && matches!(self.known.served, Served::Program { .. }) {
            return Ok(VerdictOwned { losses: Vec::new(), files: Vec::new(), about: Vec::new() });
        }
        let is_program = self.program().is_some();
        self.ask(title, async |exporter, module, order| {
            let exporter = if is_program { exporter.keeping_origin_back() } else { exporter };
            match given {
                Given::Columns(sources) => exporter.check(order, sources).await,
                Given::Blocks(sources) => exporter.over_blocks(module).check(order, sources).await,
            }
        })
    }

    /// Writes what is `given` to `targets`, over those of them that `replace` names. Files of a program are marked as ones from
    /// outside where the system has such a mark.
    pub(crate) fn export(
        &self,
        title: &str,
        given: &mut Given,
        (targets, replace): (&[PathBuf], &[PathBuf]),
        pace: Pace<'_>,
    ) -> Result<(), ExportError> {
        let is_program = self.program().is_some();
        self.ask(title, async |exporter, module, order| {
            let exporter = if is_program { exporter.from_outside() } else { exporter };
            let exporter = exporter.replacing(replace);
            match given {
                Given::Columns(sources) => exporter.export(order, sources, targets, pace).await,
                Given::Blocks(sources) => exporter.over_blocks(module).export(order, sources, targets, pace).await,
            }
        })
        .map(|_| ())
    }

    /// Writes what is `given` to `output`, the only file, telling `pace` the progress.
    pub(crate) fn export_to(&self, title: &str, given: &mut Given, output: &mut dyn Output, pace: Pace<'_>) -> Result<(), ExportError> {
        self.ask(title, async |exporter, module, order| {
            let outputs: Vec<Box<dyn Output + '_>> = vec![Box::new(output)];
            match given {
                Given::Columns(sources) => exporter.export_to(order, sources, outputs, pace).await,
                Given::Blocks(sources) => exporter.over_blocks(module).export_to(order, sources, outputs, pace).await,
            }
        })
        .map(|_| ())
    }
}

/// What an export tells its progress to: it answers whether to go on.
pub type Pace<'a> = &'a dyn Fn(Progress) -> ControlFlow<()>;

/// The files `verdict` names for `path`.
pub(crate) fn targets(path: &Path, verdict: &VerdictOwned) -> Vec<PathBuf> {
    eventfull_export_host::targets(path, verdict)
}
