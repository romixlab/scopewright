//! The one list of importers (FILE-26): the readers of Scopewright itself, its viewers of kept files, and the readers of the
//! modules in use and of those that wait for the person. File > Import, the file dialogs and `data.importers` are built from it.
//!
//! It is made of what a module says of itself in its shape: nothing of a module runs for it. A module's texts go through
//! [said], so each is one short line without characters that mislead, and every entry of one names it.

use crate::entries::{groups, module_info, reference};
use crate::options;
use crate::text::{Page, count, fits, is_id, page, said, short};
use eventfull_module_api::GroupValueOwned;
use eventfull_reader_api::ReaderInfoOwned;
use sw_data_api::{
    IMPORTERS_PER_MODULE_MAX, ImporterEntryOwned, ImporterError, ImporterMakes, ImporterPageOwned, ImporterState, READER_EXTENSION_MAX,
    READER_EXTENSIONS_MAX, StepModuleInfoOwned, StepRefOwned,
};
use sw_modules::{InUse, ReaderModule, VIEWERS, Viewer, WaitingReaders};
use sw_readers::{IMPORTERS, MODULE, Makes, OwnImporter};
use ww_api::prelude::MaxLen;
use ww_si::Index;
use ww_si::units::Item;

/// Whether this is a browser, which starts no program and opens no file by its path.
const IS_PAGE: bool = cfg!(target_arch = "wasm32");

/// Every importer of `modules`, for the app's own window: also what a module that waits calls its own.
#[must_use]
pub fn all_importers(modules: &InUse) -> Vec<ImporterEntryOwned> {
    entries(modules, IS_PAGE).0
}

/// One page of the importers of `modules`, for any caller: of a module that waits it tells the ids alone.
#[must_use]
pub fn importers(modules: &InUse, from: Option<Index<Item, u32>>) -> ImporterPageOwned {
    let (all, unfit) = entries(modules, IS_PAGE);
    let Page { items, left_out, next } = page(all.into_iter().map(told).collect(), from);
    ImporterPageOwned { importers: items, unfit: count(unfit), left_out, next }
}

/// `entry` as any caller may read it: nobody has looked yet at what a module that waits says.
fn told(entry: ImporterEntryOwned) -> ImporterEntryOwned {
    if entry.state != ImporterState::Waits {
        return entry;
    }
    let module = entry.module.map(|module| StepModuleInfoOwned {
        says_label: MaxLen::default(),
        says_version: MaxLen::default(),
        ..module
    });
    ImporterEntryOwned {
        module,
        says_label: MaxLen::default(),
        says_about: MaxLen::default(),
        says_extensions: MaxLen::default(),
        ..entry
    }
}

/// The importers that can be listed, and how many cannot.
fn entries(modules: &InUse, is_page: bool) -> (Vec<ImporterEntryOwned>, usize) {
    let (own, others): (Vec<_>, Vec<_>) = modules.readers.iter().partition(|module| is_own(module));
    let own = own.into_iter().flat_map(|module| {
        let entry = move |own: &OwnImporter| {
            let info = module.offers.iter().find(|info| info.id == own.reader)?;
            Some(own_entry(module, (own, info), is_page))
        };
        IMPORTERS.iter().filter_map(entry)
    });
    let used = others.into_iter().flat_map(|module| {
        let state = if module.has_network {
            ImporterState::WindowOnly
        } else {
            ImporterState::Ready
        };
        of_module(&module.id, &module.offers, (module_info(module), state))
    });
    let waiting = modules
        .waiting_readers
        .iter()
        .flat_map(|module| of_module(&module.id, &module.offers, (waiting_info(module), ImporterState::Waits)));
    let (mut listed, mut unfit) = (Vec::new(), 0);
    let kept = VIEWERS.iter().map(viewer_entry);
    for entry in own.chain(kept).chain(used).chain(waiting) {
        match entry.filter(fits) {
            Some(entry) => listed.push(entry),
            None => unfit += 1,
        }
    }
    (listed, unfit)
}

/// Whether `module` is the app's own, whose importers have names and help of their own.
fn is_own(module: &ReaderModule) -> bool {
    !module.is_program && module.id == MODULE
}

/// The importer `own`, whose reader is `info` of `module`.
fn own_entry(module: &ReaderModule, (own, info): (&OwnImporter, &ReaderInfoOwned), is_page: bool) -> Option<ImporterEntryOwned> {
    Some(ImporterEntryOwned {
        importer: reference(&module.id, own.reader)?,
        module: None,
        says_label: said(own.name),
        says_about: said(own.about),
        says_extensions: extensions(info),
        makes: match own.makes {
            Makes::Tracks => ImporterMakes::Tracks,
            Makes::Tables => ImporterMakes::Tables,
            Makes::Both => ImporterMakes::Both,
        },
        state: if is_page && !own.is_on_page {
            ImporterState::NotHere
        } else {
            ImporterState::Ready
        },
    })
}

/// The importer that keeps the files `viewer` shows.
fn viewer_entry(viewer: &Viewer) -> Option<ImporterEntryOwned> {
    let extensions = viewer.extensions.iter().map(|extension| short(extension)).collect();
    Some(ImporterEntryOwned {
        importer: reference(MODULE, viewer.id)?,
        module: None,
        says_label: said(viewer.name),
        says_about: said(viewer.about),
        says_extensions: MaxLen::new(extensions).ok()?,
        makes: ImporterMakes::File,
        state: ImporterState::Ready,
    })
}

/// The importers of the module `id`, each `None` where it cannot be listed: it has no plain id, or too many stand before it.
fn of_module(id: &str, offers: &[ReaderInfoOwned], of: (StepModuleInfoOwned, ImporterState)) -> Vec<Option<ImporterEntryOwned>> {
    let max = usize::try_from(IMPORTERS_PER_MODULE_MAX.get()).unwrap_or(usize::MAX);
    let entry = |(at, info): (usize, &ReaderInfoOwned)| {
        let (module, state) = &of;
        let importer = reference(id, &info.id).filter(|_| at < max)?;
        Some(ImporterEntryOwned {
            importer,
            module: Some(module.clone()),
            says_label: said(&info.label),
            says_about: said(&info.about),
            says_extensions: extensions(info),
            // so far the app takes tables alone from the reader of a module
            makes: ImporterMakes::Tables,
            state: *state,
        })
    };
    offers.iter().enumerate().map(entry).collect()
}

/// What is said of a module that waits. What it may do is not decided yet.
fn waiting_info(module: &WaitingReaders) -> StepModuleInfoOwned {
    StepModuleInfoOwned {
        says_label: said(&module.label),
        says_version: said(&module.version),
        is_program: true,
        has_network: false,
    }
}

/// The extensions of the files of `info` that are plain words, in lower case, each once. They go into the filters of a file
/// dialog, where `*` or a space would mean something else.
fn extensions(info: &ReaderInfoOwned) -> MaxLen<Vec<MaxLen<String, READER_EXTENSION_MAX>>, READER_EXTENSIONS_MAX> {
    let mut plain: Vec<String> = Vec::new();
    for extension in &info.extensions {
        let extension = extension.to_ascii_lowercase();
        let is_new = !plain.contains(&extension) && plain.len() < READER_EXTENSIONS_MAX;
        if is_new && extension.len() <= READER_EXTENSION_MAX && is_id(&extension) {
            plain.push(extension);
        }
    }
    MaxLen::new(plain.iter().map(|extension| short(extension)).collect()).expect("no more were taken")
}

/// An importer that a command named, ready to read a file.
#[derive(Debug, Clone, PartialEq)]
pub struct ChosenImporter {
    /// The id of its module.
    pub module: String,
    /// The id of its reader; of its viewer where it keeps the file.
    pub reader: String,
    /// What it makes.
    pub makes: ImporterMakes,
    /// The values of its settings groups.
    pub settings: Vec<GroupValueOwned>,
}

/// The importer `named` of `modules` for a command, with the `settings` it gives as a JSON object by group and field.
///
/// # Errors
///
/// No such importer is there, a command may not use it, or a setting does not count.
pub fn chosen_importer(modules: &InUse, named: &StepRefOwned, settings: &str) -> Result<ChosenImporter, ImporterError> {
    chosen(modules, named, (settings, IS_PAGE))
}

fn chosen(modules: &InUse, named: &StepRefOwned, (settings, is_page): (&str, bool)) -> Result<ChosenImporter, ImporterError> {
    let (all, _unfit) = entries(modules, is_page);
    let entry = all.into_iter().find(|entry| entry.importer == *named).ok_or(ImporterError::NoSuchImporter)?;
    match entry.state {
        ImporterState::Ready => {}
        ImporterState::WindowOnly => return Err(ImporterError::WindowOnly),
        ImporterState::Waits => return Err(ImporterError::Waits),
        ImporterState::NotHere | ImporterState::Unknown(_) => return Err(ImporterError::NotHere),
    }
    if entry.makes == ImporterMakes::File {
        let Ok(counted) = options::chosen(&[], settings) else {
            return Err(ImporterError::Settings);
        };
        return Ok(ChosenImporter {
            module: MODULE.to_owned(),
            reader: named.id.as_str().to_owned(),
            makes: entry.makes,
            settings: counted.values,
        });
    }
    let mut readers = modules.readers.iter().flat_map(|module| module.offers.iter().map(move |info| (module, info)));
    let found = readers.find(|(module, info)| module.id == *named.module && info.id == *named.id);
    let (module, info) = found.ok_or(ImporterError::NoSuchImporter)?;
    let counted = groups(module, &info.settings).and_then(|groups| options::chosen(&groups, settings));
    let Ok(counted) = counted else {
        return Err(ImporterError::Settings);
    };
    Ok(ChosenImporter {
        module: module.id.clone(),
        reader: info.id.clone(),
        makes: entry.makes,
        settings: counted.values,
    })
}

#[cfg(test)]
mod tests;
