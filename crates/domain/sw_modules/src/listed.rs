//! A module in use, of any contract: what it offers and how one is started.

use core::error::Error;
use eventfull_module_api::{SettingsGroupOwned, ShapeOwned};
use std::sync::Arc;

/// Why a module did not start.
pub type StartError = Box<dyn Error + Send + Sync>;

type Start<M> = dyn Fn() -> Result<Box<M>, StartError> + Send + Sync;

/// A module of the contract `M` in use: the app's own, or a program the person allowed. `I` is what it says of each of its
/// steps or readers.
///
/// Its texts come from outside where [is_program](Self::is_program): show them as such.
pub struct Listed<M: ?Sized, I> {
    /// Its id.
    pub id: String,
    /// Its name in a window.
    pub label: String,
    /// Its version.
    pub version: String,
    /// Whether it is a program the person allowed, not one of the app's own.
    pub is_program: bool,
    /// Its steps or readers, in its order.
    pub offers: Vec<I>,
    /// Its settings groups, which the offers name by id.
    pub groups: Vec<SettingsGroupOwned>,
    start: Arc<Start<M>>,
}

impl<M: ?Sized, I: Clone> Clone for Listed<M, I> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            version: self.version.clone(),
            is_program: self.is_program,
            offers: self.offers.clone(),
            groups: self.groups.clone(),
            start: Arc::clone(&self.start),
        }
    }
}

impl<M: ?Sized, I> Listed<M, I> {
    /// The app's own module of this `shape`; `start` makes one.
    pub fn own(shape: ShapeOwned, offers: Vec<I>, start: impl Fn() -> Box<M> + Send + Sync + 'static) -> Self {
        Self::new(shape, offers, false, Arc::new(move || Ok(start())))
    }

    /// An allowed program of this `shape`, which was checked; `start` starts one for one piece of work, and dropping it ends
    /// it.
    pub fn program(shape: ShapeOwned, offers: Vec<I>, start: impl Fn() -> Result<Box<M>, StartError> + Send + Sync + 'static) -> Self {
        Self::new(shape, offers, true, Arc::new(start))
    }

    fn new(shape: ShapeOwned, offers: Vec<I>, is_program: bool, start: Arc<Start<M>>) -> Self {
        let ShapeOwned { module: id, label, version, groups, .. } = shape;
        Self { id, label, version, is_program, offers, groups, start }
    }

    /// Starts one, for one piece of work.
    ///
    /// It waits for a program: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// Why it did not start: it was changed since the person allowed it, or it does not run here.
    pub fn start(&self) -> Result<Box<M>, StartError> {
        (self.start)()
    }
}
