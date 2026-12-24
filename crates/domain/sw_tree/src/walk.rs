//! Where a device's API reaches traits that have a dedicated view: the walk behind "open all known traits".
//!
//! A known trait is not walked into, so a bank's pins open with their bank and not each in a view of its own; a known
//! root, such as a sound card's `AudioInputApi`, opens as the whole device. An
//! array is walked once its valid indices are known; until then the walk names it, and is done again with them.

use crate::hole::hole_of;
use crate::path::{Path, PathError};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned};

/// Most places one walk lists: views to open and arrays to read.
pub(crate) const WALK_MAX: usize = 256;

/// A trait by the name of its crate and its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TraitRef {
    /// Its crate: "ww_gpio".
    pub krate: String,
    /// The trait: "Bank".
    pub name: String,
}

/// What a walk found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    /// Each place of a known trait, an array's element for each valid index, with the trait.
    pub open: Vec<(Path, TraitRef)>,
    /// The arrays of traits whose valid indices are not known yet: the walk goes on once they are.
    pub unread: Vec<Path>,
}

/// The trait of the level of `item`'s kind.
///
/// # Errors
///
/// [PathError::Model] when the model has no such trait or crate.
pub fn trait_of(level: &ApiLevelOwned, model: &ApiBundleOwned) -> Result<TraitRef, PathError> {
    let krate = model.crate_name(level.crate_idx.0).map_err(|error| PathError::Model(error.to_string()))?;
    Ok(TraitRef { krate: krate.to_owned(), name: level.trait_name.clone() })
}

/// Whether the trait `named` of `model` has values of its own that change by themselves: a stream, or a property sampled in batches,
/// as a measurement is.
pub fn has_live_values(model: &ApiBundleOwned, named: &TraitRef) -> bool {
    let traits = u32::try_from(model.traits.len()).unwrap_or(u32::MAX);
    (0..traits)
        .filter_map(|at| model.get_trait(at).ok())
        .filter(|level| trait_of(level, model).is_ok_and(|reached| reached == *named))
        .any(|level| level.items.iter().any(|item| is_live(&item.kind)))
}

fn is_live(item: &ApiItemKindOwned) -> bool {
    match item {
        ApiItemKindOwned::Stream { is_up, .. } => *is_up,
        ApiItemKindOwned::StreamFn { .. } => true,
        ApiItemKindOwned::Property { batched, .. } => batched.is_some(),
        _ => false,
    }
}

/// Walks the API of `model` for traits `known` is true for. `indices` gives the valid indices of an array where they
/// are known. A [hole](crate::Hole) is passed over: nothing in it can be known.
///
/// # Errors
///
/// [PathError::Model] when the model names a trait or a crate it does not list.
pub fn walk<'a>(
    model: &ApiBundleOwned,
    known: &dyn Fn(&TraitRef) -> bool,
    indices: &dyn Fn(&Path) -> Option<&'a [u32]>,
) -> Result<Walk, PathError> {
    let mut found = Walk::default();
    let mut walker = Walker { model, known, indices, found: &mut found };
    walker.place(&model.root, Path::root())?;
    Ok(found)
}

struct Walker<'w, 'a> {
    model: &'w ApiBundleOwned,
    known: &'w dyn Fn(&TraitRef) -> bool,
    indices: &'w dyn Fn(&Path) -> Option<&'a [u32]>,
    found: &'w mut Walk,
}

impl Walker<'_, '_> {
    fn level(&mut self, level: &ApiLevelOwned, at: &Path) -> Result<(), PathError> {
        for item in &level.items {
            if self.found.open.len() + self.found.unread.len() >= WALK_MAX {
                return Ok(());
            }
            let ApiItemKindOwned::Trait { .. } = item.kind else {
                continue;
            };
            if hole_of(item, self.model).is_some() {
                continue;
            }
            let inner = item.get_as_level(self.model).map_err(|error| PathError::Model(error.to_string()))?;
            let path = at.item(item.id.0);
            if !item.is_array() {
                self.place(inner, path)?;
                continue;
            }
            match (self.indices)(&path) {
                Some(valid) => {
                    for index in valid {
                        self.place(inner, path.index(*index))?;
                    }
                }
                None => self.found.unread.push(path),
            }
        }
        Ok(())
    }

    /// The trait of `level` at `path`: opened when known, walked into otherwise.
    fn place(&mut self, level: &ApiLevelOwned, path: Path) -> Result<(), PathError> {
        let reached = trait_of(level, self.model)?;
        if (self.known)(&reached) {
            self.found.open.push((path, reached));
            return Ok(());
        }
        self.level(level, &path)
    }
}
