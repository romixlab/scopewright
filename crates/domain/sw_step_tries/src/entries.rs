//! The steps and readers in use as the commands list them, and those a command names.

use crate::options;
use crate::text::{Page, count, fits, is_id, page, said, short};
use eventfull_module_api::SettingsGroupOwned;
use eventfull_reader_api::ReaderInfoOwned;
use eventfull_step_api::{InputInfoOwned, KindNeeded, NeedOwned, RoleNeeded, StepInfoOwned};
use sw_data_api::{
    READER_EXTENSIONS_MAX, ReaderEntryOwned, ReaderPageOwned, STEP_GROUPS_MAX, STEP_ID_MAX, STEP_INPUTS_MAX, STEP_NEEDS_MAX,
    StepEntryOwned, StepInputOwned, StepKind, StepModuleInfoOwned, StepNeedOwned, StepPageOwned, StepRefOwned, StepRole,
    StepSettingPageOwned, StepsErrorOwned,
};
use sw_modules::{InUse, Listed, StepModule};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// One page of the steps of `modules`.
#[must_use]
pub fn steps(modules: &InUse, from: Option<Index<Item, u32>>) -> StepPageOwned {
    let all = modules
        .steps
        .iter()
        .flat_map(|module| module.offers.iter().map(move |info| step_entry(module, info)));
    let (Page { items, left_out, next }, unfit) = listed(all, from);
    StepPageOwned { steps: items, waiting: modules.waiting, unfit, left_out, next }
}

/// One page of the readers of `modules`.
#[must_use]
pub fn readers(modules: &InUse, from: Option<Index<Item, u32>>) -> ReaderPageOwned {
    let all = modules
        .readers
        .iter()
        .flat_map(|module| module.offers.iter().map(move |info| reader_entry(module, info)));
    let (Page { items, left_out, next }, unfit) = listed(all, from);
    ReaderPageOwned { readers: items, waiting: modules.waiting, unfit, left_out, next }
}

/// The page from `from` on of the entries of `all` that can be listed, and how many cannot.
fn listed<T: core::fmt::Debug, const MAX: usize>(
    all: impl Iterator<Item = Option<T>>,
    from: Option<Index<Item, u32>>,
) -> (Page<T, MAX>, Count<Item, u32>) {
    let mut unfit = 0;
    let mut entries = Vec::new();
    for entry in all {
        match entry.filter(fits) {
            Some(entry) => entries.push(entry),
            None => unfit += 1,
        }
    }
    (page(entries, from), count(unfit))
}

/// The step `info` of `module`; `None` where a command cannot name it.
fn step_entry(module: &StepModule, info: &StepInfoOwned) -> Option<StepEntryOwned> {
    Some(StepEntryOwned {
        step: reference(&module.id, &info.id)?,
        module: module_info(module),
        says_label: said(&info.label),
        says_about: said(&info.about),
        groups: groups_named(&info.settings)?,
        inputs: all_of::<_, _, STEP_INPUTS_MAX>(&info.inputs, input)?,
    })
}

/// The reader `info` of `module`; `None` where a command cannot name it.
fn reader_entry<M: ?Sized>(module: &Listed<M, ReaderInfoOwned>, info: &ReaderInfoOwned) -> Option<ReaderEntryOwned> {
    Some(ReaderEntryOwned {
        reader: reference(&module.id, &info.id)?,
        module: module_info(module),
        says_label: said(&info.label),
        says_about: said(&info.about),
        says_extensions: all_of::<_, _, READER_EXTENSIONS_MAX>(&info.extensions, |extension| Some(said(extension)))?,
        groups: groups_named(&info.settings)?,
    })
}

/// What an answer says of `module`, its words cleaned.
#[must_use]
pub fn module_info<M: ?Sized, I>(module: &Listed<M, I>) -> StepModuleInfoOwned {
    StepModuleInfoOwned {
        says_label: said(&module.label),
        says_version: said(&module.version),
        is_program: module.is_program,
        has_network: module.has_network,
    }
}

/// What a command names `id` of `module` by; `None` for ids that are no plain words.
#[must_use]
pub fn reference(module: &str, id: &str) -> Option<StepRefOwned> {
    (is_id(module) && is_id(id)).then(|| StepRefOwned { module: short(module), id: short(id) })
}

/// The ids of settings groups; `None` where one is no plain word.
fn groups_named(ids: &[String]) -> Option<MaxLen<Vec<MaxLen<String, STEP_ID_MAX>>, STEP_GROUPS_MAX>> {
    all_of(ids, |id| is_id(id).then(|| short(id)))
}

/// Each of `items` as `each` makes it; `None` where one is none, or there are more than `MAX`.
fn all_of<T, U, const MAX: usize>(items: &[T], each: impl Fn(&T) -> Option<U>) -> Option<MaxLen<Vec<U>, MAX>> {
    MaxLen::new(items.iter().map(each).collect::<Option<Vec<U>>>()?).ok()
}

fn input(info: &InputInfoOwned) -> Option<StepInputOwned> {
    Some(StepInputOwned {
        says_label: said(&info.label),
        least: Count::new(info.tables_min),
        most: Count::new(info.tables_max),
        needs: all_of::<_, _, STEP_NEEDS_MAX>(&info.needs, |need| Some(self::need(need)))?,
    })
}

fn need(need: &NeedOwned) -> StepNeedOwned {
    StepNeedOwned {
        says_label: said(&need.label),
        kind: match need.kind {
            KindNeeded::Number => StepKind::Number,
            KindNeeded::Date => StepKind::Date,
            KindNeeded::Text => StepKind::Text,
            KindNeeded::Unknown(_) => StepKind::Other,
        },
        role: match need.role {
            RoleNeeded::Independent => StepRole::Independent,
            RoleNeeded::Measured => StepRole::Measured,
            RoleNeeded::ErrorOf => StepRole::ErrorOf,
            RoleNeeded::Label => StepRole::Label,
            RoleNeeded::Any | RoleNeeded::Unknown(_) => StepRole::Any,
        },
        least: Count::new(need.columns_min),
        most: Count::new(need.columns_max),
    }
}

/// The step `named` and its module.
pub(crate) fn step<'m>(modules: &'m InUse, named: &StepRefOwned) -> Result<(&'m StepModule, &'m StepInfoOwned), StepsErrorOwned> {
    let mut all = modules.steps.iter().flat_map(|module| module.offers.iter().map(move |info| (module, info)));
    let found = all.find(|(module, info)| module.id == *named.module && info.id == *named.id);
    found.ok_or(StepsErrorOwned::NoSuchStep)
}

/// The settings of the step or reader `named` from `from` on.
///
/// # Errors
///
/// It is not in use, or its settings cannot be read.
pub fn settings(modules: &InUse, named: &StepRefOwned, from: Option<Index<Item, u32>>) -> Result<StepSettingPageOwned, StepsErrorOwned> {
    let rows = options::rows(&groups_of(modules, named)?)?;
    let page = page(rows, from);
    Ok(StepSettingPageOwned { settings: page.items, left_out: page.left_out, next: page.next })
}

/// The settings groups of the step or the reader `named`.
fn groups_of<'m>(modules: &'m InUse, named: &StepRefOwned) -> Result<Vec<&'m SettingsGroupOwned>, StepsErrorOwned> {
    if let Ok((module, info)) = step(modules, named) {
        return groups(module, &info.settings);
    }
    let mut all = modules.readers.iter().flat_map(|module| module.offers.iter().map(move |info| (module, info)));
    let found = all.find(|(module, info)| module.id == *named.module && info.id == *named.id);
    let (module, info) = found.ok_or(StepsErrorOwned::NoSuchStep)?;
    groups(module, &info.settings)
}

/// The groups `ids` of `module`.
pub(crate) fn groups<'m, M: ?Sized, I>(module: &'m Listed<M, I>, ids: &[String]) -> Result<Vec<&'m SettingsGroupOwned>, StepsErrorOwned> {
    let group = |id: &String| {
        let group = module.groups.iter().find(|group| group.id == *id && is_id(id));
        group.ok_or_else(|| StepsErrorOwned::Setting {
            group: said(id),
            field: MaxLen::default(),
            says_reason: said("its module does not describe this settings group"),
        })
    };
    ids.iter().map(group).collect()
}
