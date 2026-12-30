//! For which contracts the person allowed a program, kept in the list of allowed programs itself.
//!
//! The list is a text that older versions of Scopewright read and write too, on the same PC and at the same time. They knew
//! programs of exports alone, so an entry without a word on contracts is an agreement to exports and to nothing else.
//!
//! What else the person agreed to is a line of the entry in a form those versions keep: a USB device that was asked for and
//! refused. Its vendor id is one that no vendor has, and its product id is that of the contract. So:
//!
//! - an older version that takes a permission back keeps the line, and the program stays allowed for what it was;
//! - one that forgets the program drops the line with the entry, and one that allows it again asks about exports only and
//!   writes none: the person is asked anew about the rest;
//! - no grant comes of it in any version, as the line says "refused".
//!
//! A program that asks for a device itself could name such an id. No contract gives devices, so it is never used, and its
//! lines say nothing here.

use crate::Work;
use eventfull_module_api::PermissionKindOwned;
use eventfull_module_host::{AllowList, ModuleFile, Standing};
use std::collections::BTreeMap;

/// What the lines below the first of an entry begin with.
const INDENT: &str = "  ";

/// The line of an entry that says the person agreed to `work`; `None` for exports, which each entry is about. An id is
/// never given to another contract.
const fn line(work: Work) -> Option<&'static str> {
    match work {
        Work::Export => None,
        Work::Read => Some("  usb ffff:0001 refused"),
        Work::Step => Some("  usb ffff:0002 refused"),
        Work::Pipeline => Some("  usb ffff:0003 refused"),
    }
}

/// The first line of the entry of `file`.
fn first_line(file: &ModuleFile) -> String {
    format!("{}  {}", file.hash, file.shape.module)
}

/// A list of allowed programs with the contracts each was allowed for.
#[derive(Default)]
pub(crate) struct Agreed {
    list: AllowList,
    /// By the first line of an entry, what the person agreed to beside exports.
    works: BTreeMap<String, Vec<Work>>,
}

impl Agreed {
    pub(crate) fn of(list: AllowList) -> Self {
        let mut works: BTreeMap<String, Vec<Work>> = BTreeMap::new();
        let mut entry = String::new();
        for text in list.to_text().lines() {
            if !text.starts_with(INDENT) {
                text.clone_into(&mut entry);
            } else if let Some(work) = Work::ALL.into_iter().find(|work| line(*work) == Some(text)) {
                works.entry(entry.clone()).or_default().push(work);
            }
        }
        Self { list, works }
    }

    pub(crate) const fn list(&self) -> &AllowList {
        &self.list
    }

    /// Whether the person was asked about `work` when they allowed `file`, if they did.
    pub(crate) fn is_asked(&self, file: &ModuleFile, work: Work) -> bool {
        let says = || self.works.get(&first_line(file)).is_some_and(|works| works.contains(&work));
        work == Work::Export || (!asks_for_device(file) && says())
    }

    /// Whether the person was asked about `work` when they allowed any files of `module`. An entry says nothing of exports, so
    /// those always count as asked about.
    pub(crate) fn is_known(&self, module: &str, work: Work) -> bool {
        let is_of = |first: &str| first.split_once(INDENT).is_some_and(|(_, id)| id == module);
        work == Work::Export || self.works.iter().any(|(first, works)| is_of(first) && works.contains(&work))
    }

    /// Whether the person allowed `file` or another version of it, and was never asked about `work`.
    pub(crate) fn is_new(&self, file: &ModuleFile, work: Work) -> bool {
        match self.list.standing(file) {
            Standing::Allowed(_) | Standing::Lacking { .. } => !self.is_asked(file, work),
            Standing::Changed { .. } => !self.is_known(&file.shape.module, work),
            Standing::New | Standing::Overlapping { .. } => false,
        }
    }

    /// How `file` stands for `work`: new where the person was never asked about that.
    pub(crate) fn standing(&self, file: &ModuleFile, work: Work) -> Standing {
        match self.list.standing(file) {
            Standing::Allowed(_) | Standing::Lacking { .. } if !self.is_asked(file, work) => Standing::New,
            standing => standing,
        }
    }
}

/// Whether the program of `file` asks for a device, which no contract gives.
pub(crate) fn asks_for_device(file: &ModuleFile) -> bool {
    file.shape
        .needs
        .permissions
        .iter()
        .any(|asked| matches!(asked.kind, PermissionKindOwned::Device(_)))
}

/// Notes in `list`, where the person just allowed `file`, that they did for `works`.
///
/// # Errors
///
/// The list does not take it, or `file` writes exports and they are not among `works`: each entry is an agreement to them, in
/// every version. The list must not be kept then.
pub(crate) fn agree(list: &mut AllowList, file: &ModuleFile, works: &[Work]) -> Result<(), String> {
    if Work::of(&file.shape).contains(&Work::Export) && !works.contains(&Work::Export) {
        return Err("the person was not asked about its exports".to_owned());
    }
    let first = first_line(file);
    let mut text = String::new();
    for kept in list.to_text().lines() {
        let own = if kept == first { works } else { &[] };
        for one in [kept].into_iter().chain(own.iter().filter_map(|work| line(*work))) {
            text.push_str(one);
            text.push('\n');
        }
    }
    let read = AllowList::parse(&text).map_err(|e| e.to_string())?.list;
    let agreed = Agreed::of(read);
    if works.iter().any(|work| agreed.standing(file, *work) != list.standing(file)) {
        return Err("the list of allowed programs does not take what it does".to_owned());
    }
    *list = agreed.list;
    Ok(())
}
