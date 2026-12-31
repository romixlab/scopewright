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
//!
//! A program signed by Scopewright is allowed without an entry (DATA-23), for all it does and asks for. The list is not written
//! for it. Where the person refused its module something, or turned it off, their word counts and not the signature.
//!
//! A program that Scopewright withdrew is allowed by no signature, and an entry of it counts only where the person made it after
//! they read of that ([Barred]). The entry stays in the list, as older versions know no withdrawn programs.

use crate::Work;
use crate::known::{Barred, Withdrawn};
use crate::signed::{BySignature, SignedFiles};
use crate::switched::Switched;
use eventfull_module_api::PermissionKindOwned;
use eventfull_module_host::{AllowList, Grants, ModuleFile, Standing};
use std::collections::{BTreeMap, BTreeSet};

/// What the lines below the first of an entry begin with.
const INDENT: &str = "  ";

/// What the line of an entry ends with that says the person refused something, or took it back.
const REFUSED: &str = " refused";
/// What the lines of the permissions a person may refuse begin with. A device is always refused, so its line says nothing.
const REFUSABLE: [&str; 5] = ["  memory ", "  temporary-files ", "  gpu ", "  network ", "  opener "];
/// The line of an entry whose program must not run where the system can't keep it out of the person's files.
const NOT_UNPROTECTED: &str = "  unprotected refused";
/// What the line of a module begins with whose old answers do not read.
const VOID: &str = "void  ";

/// The line of an entry that says the person agreed to `work`; `None` for exports, which each entry is about. An id is
/// never given to another contract.
const fn line(work: Work) -> Option<&'static str> {
    match work {
        Work::Export => None,
        Work::Read => Some("  usb ffff:0001 refused"),
        Work::Step => Some("  usb ffff:0002 refused"),
        Work::Pipeline => Some("  usb ffff:0003 refused"),
        Work::Call => Some("  usb ffff:0004 refused"),
    }
}

/// The first line of the entry of `file`.
fn first_line(file: &ModuleFile) -> String {
    format!("{}  {}", file.hash, file.shape.module)
}

/// The id in `first`, the first line of an entry.
fn id_in(first: &str) -> Option<&str> {
    first.split_once(INDENT).map(|(_, id)| id)
}

/// The programs whose signature fits, and what counts beside that.
#[derive(Default)]
pub(crate) struct Signed {
    pub(crate) files: SignedFiles,
    /// What the person said of signed modules; `None` where it is not read, and no signature allows anything.
    pub(crate) switched: Option<Switched>,
    /// Whether this system keeps a program out of the person's files.
    pub(crate) is_closed: bool,
}

/// A list of allowed programs with the contracts each was allowed for, and what signatures allow beside it.
#[derive(Default)]
pub(crate) struct Agreed {
    list: AllowList,
    /// By the first line of an entry, what the person agreed to beside exports.
    works: BTreeMap<String, Vec<Work>>,
    /// The modules the person refused something they asked for, in any version, and those whose old answers do not read.
    refused: BTreeSet<String>,
    /// Those that must not run unprotected. Where the system protects, nobody was asked about that.
    not_unprotected: BTreeSet<String>,
    signed: Signed,
    barred: Barred,
}

impl Agreed {
    pub(crate) fn of(list: AllowList) -> Self {
        let mut works: BTreeMap<String, Vec<Work>> = BTreeMap::new();
        let (mut refused, mut not_unprotected) = (BTreeSet::new(), BTreeSet::new());
        let mut entry = String::new();
        for text in list.to_text().lines() {
            if !text.starts_with(INDENT) {
                text.clone_into(&mut entry);
                refused.extend(text.strip_prefix(VOID).map(str::to_owned));
            } else if text == NOT_UNPROTECTED {
                not_unprotected.extend(id_in(&entry).map(str::to_owned));
            } else if text.ends_with(REFUSED) && REFUSABLE.iter().any(|asked| text.starts_with(asked)) {
                refused.extend(id_in(&entry).map(str::to_owned));
            } else if let Some(work) = Work::ALL.into_iter().find(|work| line(*work) == Some(text)) {
                works.entry(entry.clone()).or_default().push(work);
            }
        }
        Self {
            list,
            works,
            refused,
            not_unprotected,
            signed: Signed::default(),
            barred: Barred::default(),
        }
    }

    /// The same list beside what the signatures of `signed` allow.
    pub(crate) fn with(self, signed: Signed) -> Self {
        Self { signed, ..self }
    }

    /// The same, without what `barred` says was withdrawn.
    pub(crate) fn with_barred(self, barred: Barred) -> Self {
        Self { barred, ..self }
    }

    /// How `file` stands, where Scopewright withdrew it: allowed only where the list still has the entry too.
    pub(crate) fn withdrawn(&self, file: &ModuleFile) -> Option<Withdrawn> {
        let Withdrawn { what, is_allowed } = self.barred.of(&file.hash)?;
        let is_listed = matches!(self.list.standing(file), Standing::Allowed(_) | Standing::Lacking { .. });
        Some(Withdrawn { what, is_allowed: is_allowed && is_listed })
    }

    pub(crate) const fn list(&self) -> &AllowList {
        &self.list
    }

    /// What a list says that allows `file` alone, for all it asks for, with the grants that gives; or why the signature of
    /// `file` does not do that. The list is made for one judgement or one start and never written.
    fn by_signature(&self, file: &ModuleFile) -> Result<(AllowList, Grants), BySignature> {
        if self.barred.of(&file.hash).is_some() {
            return Err(BySignature::Withdrawn);
        }
        let module = &file.shape.module;
        let switched = self.signed.switched.as_ref().ok_or(BySignature::Unread)?;
        if switched.is_off(module) {
            return Err(BySignature::Off);
        }
        if self.refused.contains(module) || (!self.signed.is_closed && self.not_unprotected.contains(module)) {
            return Err(BySignature::Refused);
        }
        if asks_for_device(file) {
            return Err(BySignature::TooMuch);
        }
        // an entry that does not read allows nothing: the program asks for something in a way this version does not know
        let list = AllowList::parse(&entry_of_all(file, !self.signed.is_closed)).unwrap_or_default().list;
        match list.standing(file) {
            Standing::Allowed(grants) => Ok((list, grants)),
            _ => Err(BySignature::TooMuch),
        }
    }

    /// Whether the signature of `file`, which fits, allows it.
    pub(crate) fn signature(&self, file: &ModuleFile) -> BySignature {
        self.by_signature(file).map_or_else(|why| why, |_list| BySignature::Used)
    }

    /// The list and the grants of `file` where its signature allows it.
    fn signed(&self, file: &ModuleFile) -> Option<(AllowList, Grants)> {
        self.signed.files.contains(file).then(|| self.by_signature(file).ok()).flatten()
    }

    /// Whether `file` is allowed by its signature.
    pub(crate) fn is_signed(&self, file: &ModuleFile) -> bool {
        self.signed(file).is_some()
    }

    /// How `file` stands with the person, or by its signature. What they allowed before it was withdrawn does not count: it is
    /// new, and they are asked again.
    pub(crate) fn stands(&self, file: &ModuleFile) -> Standing {
        match self.answered(file) {
            Standing::Allowed(_) | Standing::Lacking { .. } if self.barred.bars(&file.hash) => Standing::New,
            standing => standing,
        }
    }

    /// How `file` stands by its signature or by what the person answered, whether it was withdrawn since or not.
    fn answered(&self, file: &ModuleFile) -> Standing {
        self.signed(file).map_or_else(|| self.list.standing(file), |(_, grants)| Standing::Allowed(grants))
    }

    /// The list to start `file` by: that of its signature, or the person's.
    pub(crate) fn into_list_for(self, file: &ModuleFile) -> AllowList {
        self.signed(file).map_or(self.list, |(list, _)| list)
    }

    /// Whether the person was asked about `work` when they allowed `file`, if they did. A signature answers for all of it.
    pub(crate) fn is_asked(&self, file: &ModuleFile, work: Work) -> bool {
        let says = || self.works.get(&first_line(file)).is_some_and(|works| works.contains(&work));
        work == Work::Export || (!asks_for_device(file) && says()) || self.is_signed(file)
    }

    /// Whether the person was asked about `work` when they allowed any files of `module`. An entry says nothing of exports, so
    /// those always count as asked about.
    pub(crate) fn is_known(&self, module: &str, work: Work) -> bool {
        let is_of = |first: &str| id_in(first) == Some(module);
        work == Work::Export || self.works.iter().any(|(first, works)| is_of(first) && works.contains(&work))
    }

    /// Whether the person allowed `file` or another version of it, and was never asked about `work`.
    pub(crate) fn is_new(&self, file: &ModuleFile, work: Work) -> bool {
        match self.answered(file) {
            Standing::Allowed(_) | Standing::Lacking { .. } => !self.is_asked(file, work),
            Standing::Changed { .. } => !self.is_known(&file.shape.module, work),
            Standing::New | Standing::Overlapping { .. } => false,
        }
    }

    /// How `file` stands for `work`: new where the person was never asked about that.
    pub(crate) fn standing(&self, file: &ModuleFile, work: Work) -> Standing {
        match self.stands(file) {
            Standing::Allowed(_) | Standing::Lacking { .. } if !self.is_asked(file, work) => Standing::New,
            standing => standing,
        }
    }
}

/// The entry of a list that grants `file` all it asks for, but what this version does not know. It runs unprotected where
/// `is_unprotected`.
fn entry_of_all(file: &ModuleFile, is_unprotected: bool) -> String {
    let mut lines = vec![first_line(file)];
    lines.extend(file.shape.needs.permissions.iter().filter_map(|asked| match &asked.kind {
        PermissionKindOwned::Memory(most) => Some(format!("{INDENT}memory asked {0} granted {0}", most.get())),
        PermissionKindOwned::TemporaryFiles(most) => Some(format!("{INDENT}temporary-files asked {0} granted {0}", most.get())),
        PermissionKindOwned::Gpu => Some(format!("{INDENT}gpu granted")),
        PermissionKindOwned::Network => Some(format!("{INDENT}network granted")),
        // what the app opens shows what other people and programs send: the person says so, no signature does
        PermissionKindOwned::Opener(_) | PermissionKindOwned::Device(_) | PermissionKindOwned::Newer(_) => None,
    }));
    lines.push(format!("{INDENT}unprotected {}\n", if is_unprotected { "granted" } else { "refused" }));
    lines.join("\n")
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
