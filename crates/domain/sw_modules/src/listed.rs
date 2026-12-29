//! A module in use, of any contract: what it offers and how one is started.

use core::error::Error;
use eventfull_module_api::{SettingsGroupOwned, ShapeOwned};
use std::sync::Arc;

/// Why a module did not start.
pub type StartError = Box<dyn Error + Send + Sync>;

/// For whom a program is started. A part of the programs that run at once is kept for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartedBy {
    /// The person, by hand in the app's window.
    Person,
    /// Anyone else: an agent, a script, a command.
    Other,
}

/// Whether the one who asked wants it no more. It is asked again and again while a start waits.
pub type Stopping = Arc<dyn Fn() -> bool + Send + Sync>;

type Start<M> = dyn Fn(StartedBy, Stopping) -> Result<Box<M>, StartError> + Send + Sync;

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
    /// Whether the person gave it the network: what it is sent may leave this PC.
    pub has_network: bool,
    /// Its steps or readers, in its order.
    pub offers: Vec<I>,
    /// Its settings groups, which the offers name by id.
    pub groups: Vec<SettingsGroupOwned>,
    shape: Arc<ShapeOwned>,
    start: Arc<Start<M>>,
}

impl<M: ?Sized, I: Clone> Clone for Listed<M, I> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            label: self.label.clone(),
            version: self.version.clone(),
            is_program: self.is_program,
            has_network: self.has_network,
            offers: self.offers.clone(),
            groups: self.groups.clone(),
            shape: Arc::clone(&self.shape),
            start: Arc::clone(&self.start),
        }
    }
}

impl<M: ?Sized, I> Listed<M, I> {
    /// The app's own module of this `shape`; `start` makes one.
    pub fn own(shape: ShapeOwned, offers: Vec<I>, start: impl Fn() -> Box<M> + Send + Sync + 'static) -> Self {
        Self::new(shape, offers, false, Arc::new(move |_, _| Ok(start())))
    }

    /// An allowed program of this `shape`, which was checked; `start` starts one for one piece of work, and dropping it ends
    /// it.
    pub fn program(shape: ShapeOwned, offers: Vec<I>, start: impl Fn() -> Result<Box<M>, StartError> + Send + Sync + 'static) -> Self {
        Self::new(shape, offers, true, Arc::new(move |_, _| start()))
    }

    /// As [program](Self::program), where `start` is told for whom it starts and may give up while it waits.
    pub fn program_for(
        shape: ShapeOwned,
        offers: Vec<I>,
        start: impl Fn(StartedBy, Stopping) -> Result<Box<M>, StartError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(shape, offers, true, Arc::new(start))
    }

    /// The same, marked whether the person gave it the network.
    #[must_use]
    pub fn with_network(self, has_network: bool) -> Self {
        Self { has_network, ..self }
    }

    fn new(shape: ShapeOwned, offers: Vec<I>, is_program: bool, start: Arc<Start<M>>) -> Self {
        let ShapeOwned { module: id, label, version, groups, .. } = shape.clone();
        Self {
            id,
            label,
            version,
            is_program,
            has_network: false,
            offers,
            groups,
            shape: Arc::new(shape),
            start,
        }
    }

    /// All that it says of itself, which one that runs must say too.
    pub fn shape(&self) -> &ShapeOwned {
        &self.shape
    }

    /// Starts one, for one piece of work that the person did not ask for by hand.
    ///
    /// It waits for a program: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// Why it did not start: it was changed since the person allowed it, or it does not run here.
    pub fn start(&self) -> Result<Box<M>, StartError> {
        self.start_for(StartedBy::Other, Arc::new(|| false))
    }

    /// Starts one for `by`, for one piece of work, and gives up once `stopping` says so.
    ///
    /// It waits for a program: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// Why it did not start: it was changed since the person allowed it, it does not run here, too many run, or it was stopped.
    pub fn start_for(&self, by: StartedBy, stopping: Stopping) -> Result<Box<M>, StartError> {
        (self.start)(by, stopping)
    }
}
