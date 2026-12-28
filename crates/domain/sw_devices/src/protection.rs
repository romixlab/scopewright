//! What the API of a device says of its outputs without a host: whether it brings them to safe values by itself
//! (DEV-38).

use crate::levels::{ARM_STATE, PROTECTED_MAX, ProtectedLevel, SafeOutput, Way};
use sw_tree::Path;
use sw_tree::walk::{TraitRef, trait_of, walk};
use wire_weaver::ww_api::prelude::UNib32;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned, Effects, LifecycleDeclOwned, PropertyAccess};
use ww_si::Count;
use ww_si::units::Item;

/// The first format of an API's model that has these declarations: major and minor.
const DECLARES_SINCE: (u32, u32) = (0, 18);
/// Most items of an API looked at; what follows is not told.
const ITEMS_MAX: Count<Item, u32> = Count::new(4_096);
/// The deepest level looked at, for a model whose traits hold each other.
const DEPTH_MAX: usize = 16;

/// What the API of a device says of its outputs when the program that drives them is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Protection {
    /// It drives nothing, or its author says why nothing is needed.
    NotNeeded,
    /// Each output has a safe value or a level that can be held.
    Declared,
    /// Some have: these items drive something and have none.
    Partly(Vec<String>),
    /// None has: the items that drive something.
    Nothing(Vec<String>),
    /// The firmware is older than the declarations, so nobody can tell.
    TooOld,
}

/// What `model` says of the outputs of its device.
pub fn protection(model: &ApiBundleOwned) -> Protection {
    let found = Found::of(model);
    let version = &model.ww_self_version;
    if (version.major.0, version.minor.0) < DECLARES_SINCE {
        return if found.drives { Protection::TooOld } else { Protection::NotNeeded };
    }
    match (found.open.is_empty(), found.declares) {
        (true, true) => Protection::Declared,
        (true, false) => Protection::NotNeeded,
        (false, true) => Protection::Partly(found.open),
        (false, false) => Protection::Nothing(found.open),
    }
}

/// The levels of `model` that a program can hold, or arm through `ww_arming::Arming`, with what the device does once the
/// program is gone; the first [PROTECTED_MAX].
pub fn protected_levels(model: &ApiBundleOwned) -> Vec<ProtectedLevel> {
    Found::of(model).levels
}

/// The path by name of the level that tells what `model`'s device did to protect itself: `lifecycle`. `None` for a
/// device without `ww_lifecycle::LifecycleInfo`.
pub fn lifecycle_path(model: &ApiBundleOwned) -> Option<String> {
    let is_info = |of: &TraitRef| of.krate == "ww_lifecycle" && of.name == "LifecycleInfo";
    let found = walk(model, &is_info, &|_| None).ok()?;
    let (path, _) = found.open.first()?;
    path.named(model).ok()
}

/// A level on the way.
struct At<'a> {
    level: &'a ApiLevelOwned,
    /// The items the firmware leaves out.
    omitted: &'a [UNib32],
    /// Its path by name, empty for the root.
    path: &'a str,
    /// The same path by ids.
    ids: Path,
    /// Which of [Found::levels] its safe values belong to.
    protected: Option<usize>,
    /// It says what happens to it, so its items need not.
    declares: bool,
    depth: usize,
}

/// What a walk over the API found.
#[derive(Default)]
struct Found {
    /// Something is brought to a safe state.
    declares: bool,
    /// Something is driven, or may be: old firmware does not say what a call does.
    drives: bool,
    /// The items that drive something of which nothing is said.
    open: Vec<String>,
    /// The levels a program can hold or arm.
    levels: Vec<ProtectedLevel>,
    looked_at: Count<Item, u32>,
}

impl Found {
    /// What a walk over the whole API of `model` finds.
    fn of(model: &ApiBundleOwned) -> Self {
        let mut found = Self::default();
        let declared = model.root.meta.as_ref().and_then(|meta| meta.lifecycle.as_ref());
        found.declares = declared.is_some_and(|declared| declared.none.is_none());
        let root = At {
            level: &model.root,
            omitted: model.root_omitted.as_deref().unwrap_or_default(),
            path: "",
            ids: Path::root(),
            protected: declared.and_then(|declared| found.protects("", &Path::root(), declared)),
            declares: declared.is_some(),
            depth: 0,
        };
        found.level(model, &root);
        found
    }

    /// Adds the level at `path` when `declared` says that a program can hold it; its place in the list.
    fn protects(&mut self, path: &str, ids: &Path, declared: &LifecycleDeclOwned) -> Option<usize> {
        let hold = declared.hold.filter(|_| self.levels.len() < PROTECTED_MAX)?;
        self.levels.push(ProtectedLevel::new(path, ids.clone(), hold));
        Some(self.levels.len() - 1)
    }

    fn level(&mut self, model: &ApiBundleOwned, at: &At<'_>) {
        for item in &at.level.items {
            if at.omitted.contains(&item.id) {
                continue;
            }
            if self.looked_at >= ITEMS_MAX {
                return;
            }
            self.looked_at = self.looked_at.saturating_add(Count::new(1));
            let name = named(at.path, item);
            if let ApiItemKindOwned::Trait { omitted, .. } = &item.kind {
                self.below(model, (item, &name), (omitted.as_deref().unwrap_or_default(), at));
                continue;
            }
            if let (Some(safe), Some(level)) = (item.safe(), at.protected.and_then(|of| self.levels.get_mut(of))) {
                level.safe.push(SafeOutput::new(&level.pattern, &name, safe.clone()));
            }
            self.drives |= may_drive(item);
            if drives(item) {
                if item.safe().is_some() {
                    self.declares = true;
                } else if !at.declares {
                    self.open.push(name);
                }
            }
        }
    }

    /// The level of the trait item `item`, by `name`, in the level `above`; the firmware leaves its items `omitted` out.
    fn below(&mut self, model: &ApiBundleOwned, (item, name): (&ApiItemOwned, &str), (omitted, above): (&[UNib32], &At<'_>)) {
        // a trait whose definition is unknown says nothing
        let Ok(level) = item.get_as_level(model) else { return };
        if above.depth >= DEPTH_MAX {
            return;
        }
        let ids = above.ids.item(item.id.0);
        if is_arming(level, model) {
            if let Some(armed) = above.protected.and_then(|of| self.levels.get_mut(of)) {
                armed.way = Way::Arming {
                    mount: ids,
                    named: name.to_owned(),
                    tells: level.items.iter().any(|item| item.ident == ARM_STATE && !omitted.contains(&item.id)),
                };
            }
            return;
        }
        let declared = item.lifecycle(model);
        self.declares |= declared.is_some_and(|declared| declared.none.is_none());
        let protected = match declared {
            Some(declared) => self.protects(name, &ids, declared),
            None => above.protected,
        };
        let at = At {
            level,
            omitted,
            path: name,
            ids,
            protected,
            declares: declared.is_some(),
            depth: above.depth + 1,
        };
        self.level(model, &at);
    }
}

/// Whether `level` is the trait a program arms the level around it through.
fn is_arming(level: &ApiLevelOwned, model: &ApiBundleOwned) -> bool {
    trait_of(level, model).is_ok_and(|of| of.krate == "ww_arming" && of.name == "Arming")
}

/// The path of `item` in the level at `path`: `supply[].voltage`.
fn named(path: &str, item: &ApiItemOwned) -> String {
    let dot = if path.is_empty() { "" } else { "." };
    let array = if item.is_array() { "[]" } else { "" };
    format!("{path}{dot}{}{array}", item.ident)
}

/// Whether `item` is a call, a write or a sink that moves an output.
fn drives(item: &ApiItemOwned) -> bool {
    !only_reads(item) && item.effects().contains(Effects::ACTUATE)
}

/// Whether `item` moves an output, or is a call of which nothing is said.
fn may_drive(item: &ApiItemOwned) -> bool {
    drives(item) || (!only_reads(item) && item.effects().is_empty())
}

fn only_reads(item: &ApiItemOwned) -> bool {
    matches!(
        item.kind,
        ApiItemKindOwned::Property {
            access: PropertyAccess::Const | PropertyAccess::ReadOnly { .. },
            ..
        } | ApiItemKindOwned::Stream { is_up: true, .. }
            | ApiItemKindOwned::StreamFn { .. }
            | ApiItemKindOwned::Keys { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_fake_device::{FakeBench, FakeMeter, FakePortwright};
    use wire_weaver::by_path::ByPath as _;

    /// The model of the bench as `edit` leaves it.
    fn bench(edit: impl FnOnce(&mut ApiBundleOwned)) -> ApiBundleOwned {
        let model = FakeBench::with_model(edit).api().expect("the fake describes itself");
        ApiBundleOwned::clone(&model)
    }

    /// Takes the declaration off the root item `name` and the safe values off all.
    fn undeclare(model: &mut ApiBundleOwned, name: &str) {
        let item = model.root.items.iter_mut().find(|item| item.ident == name).expect("an item of the bench");
        if let Some(meta) = &mut item.meta {
            meta.lifecycle = None;
        }
        for level in &mut model.traits {
            if let ww_self::ApiLevelLocationOwned::InLine { level, .. } = level {
                level.items.iter_mut().filter_map(|item| item.meta.as_mut()).for_each(|meta| meta.safe = None);
            }
        }
    }

    #[test]
    fn a_bench_whose_levels_can_be_held_is_declared() {
        assert_eq!(protection(&bench(|_| ())), Protection::Declared);
    }

    #[test]
    fn a_level_left_open_is_named() {
        let partly = bench(|model| undeclare(model, "motor"));
        assert_eq!(protection(&partly), Protection::Partly(vec!["motor.enabled".to_owned()]));
        let nothing = bench(|model| {
            undeclare(model, "motor");
            undeclare(model, "supply");
        });
        let open = vec!["supply[].enabled".to_owned(), "motor.enabled".to_owned()];
        assert_eq!(protection(&nothing), Protection::Nothing(open));
    }

    #[test]
    fn older_firmware_cannot_say() {
        let old = bench(|model| {
            undeclare(model, "motor");
            undeclare(model, "supply");
            model.ww_self_version.minor = UNib32(17);
        });
        assert_eq!(protection(&old), Protection::TooOld);
    }

    #[test]
    fn a_device_that_drives_nothing_needs_nothing() {
        let meter = FakeMeter::new().api().expect("the fake describes itself");
        assert_eq!(protection(&meter), Protection::NotNeeded);
    }

    #[test]
    fn an_author_who_says_why_nothing_is_needed_is_believed() {
        let model = bench(|model| {
            undeclare(model, "motor");
            undeclare(model, "supply");
            for item in &mut model.root.items {
                if let Some(meta) = &mut item.meta {
                    meta.lifecycle = Some(ww_self::LifecycleDeclOwned { hold: None, steps: None, none: Some("a toy".to_owned()) });
                }
            }
        });
        assert_eq!(protection(&model), Protection::NotNeeded);
    }

    #[test]
    fn the_lifecycle_level_is_found_by_its_trait() {
        assert_eq!(lifecycle_path(&bench(|_| ())).as_deref(), Some("lifecycle"));
        let portwright = FakePortwright::new().api().expect("the fake describes itself");
        assert_eq!(lifecycle_path(&portwright), None);
    }
}
