//! Whether a result can be made again with the modules in use. One that cannot stays as it is, with all that is known of how
//! it was made.

use crate::saved::{recipe_of, result_of};
use core::fmt;
use eventfull_store::Store;
use sw_items::recipe::RecipeStepOwned;
use sw_modules::{InUse, StepModule};
use sw_step_tries::said;
use ww_api::prelude::MaxLen;

/// What a step lacks to run as it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lack {
    /// No module of its id is in use.
    Module {
        /// The id of the module.
        module: String,
    },
    /// Its module has no step of its id.
    Step {
        /// The id of the module.
        module: String,
        /// The id of the step.
        step: String,
    },
    /// Its module is of another version.
    Version {
        /// The id of the module.
        module: String,
        /// The version it had.
        then: String,
        /// The version in use.
        now: String,
        /// It is one of the app's own, whose version is that of the app.
        is_own: bool,
    },
}

impl Lack {
    /// What `step` lacks among `modules` to run as with the version `then` of its module; an empty one is any.
    #[must_use]
    pub fn of(modules: &[StepModule], step: &RecipeStepOwned, then: &str) -> Option<Self> {
        let id = step.module.as_str();
        let Some(module) = modules.iter().find(|module| module.id == id) else {
            return Some(Self::Module { module: id.to_owned() });
        };
        if !module.offers.iter().any(|offered| offered.id == step.step.as_str()) {
            return Some(Self::Step { module: id.to_owned(), step: step.step.as_str().to_owned() });
        }
        (!then.is_empty() && then != module.version).then(|| Self::Version {
            module: id.to_owned(),
            then: then.to_owned(),
            now: module.version.clone(),
            is_own: !module.is_program,
        })
    }

    /// What it is, in words of the app alone, after `the module of its step 2`.
    const fn told(&self) -> &'static str {
        match self {
            Self::Module { .. } => "is not in use",
            Self::Step { .. } => "has no such step now",
            Self::Version { .. } => "is of another version than the one that made it",
        }
    }

    /// Whether the step cannot run at all.
    #[must_use]
    pub const fn is_gone(&self) -> bool {
        matches!(self, Self::Module { .. } | Self::Step { .. })
    }
}

/// For a window: it holds the ids and versions as the module or the project file has them, so it goes into no field that an
/// agent reads as words of the app.
impl fmt::Display for Lack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Module { module } => write!(f, "the module {module} is not in use"),
            Self::Step { module, step } => write!(f, "the module {module} in use has no step {step}"),
            Self::Version { module, then, now, .. } => write!(f, "the module {module} is of version {now} now, and was of {then}"),
        }
    }
}

/// Why the table at `path` of `store` cannot be made again with the modules in use, `modules`, in a sentence of the app;
/// `None` where it can, or no recipe made it. The sentence names the step by its number and repeats nothing that a module or
/// the project file says: the steps in the record do. A step that is gone comes before one of another version.
///
/// Another version of the app is none: its own steps are always of the version of the app.
#[must_use]
pub fn cannot_be_made_again(store: &Store, modules: &InUse, path: &str) -> Option<String> {
    let value = store.path_value(path).filter(|value| recipe_of(value).is_none())?;
    let result = result_of(store, &value).ok()?;
    let lacks = result.done.iter().filter_map(|done| {
        let at = done.step.get();
        let step = result.recipe.steps.get(usize::from(at))?;
        Some((at, Lack::of(&modules.steps, step, &done.says_version)?))
    });
    let mut lacks: Vec<(u16, Lack)> = lacks.filter(|(_, lack)| !matches!(lack, Lack::Version { is_own: true, .. })).collect();
    lacks.sort_by_key(|(_, lack)| !lack.is_gone());
    let (at, lack) = lacks.first()?;
    let number = u32::from(*at) + 1;
    Some(format!("it cannot be made again: the module of its step {number}, 1 the first, {}", lack.told()))
}

/// Adds to `stale`, why the table at `path` may come out different, that it [cannot be made again](cannot_be_made_again).
pub fn add_lack<const MAX: usize>(stale: &mut Option<MaxLen<String, MAX>>, store: &Store, modules: &InUse, path: &str) {
    let Some(lack) = cannot_be_made_again(store, modules, path) else {
        return;
    };
    let all = match stale {
        Some(stale) => format!("{lack}; {}", stale.as_str()),
        None => lack,
    };
    *stale = Some(said(&all));
}
