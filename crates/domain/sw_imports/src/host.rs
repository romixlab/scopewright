//! What an import needs of the session it is made in.

use crate::source::SourceFile;
use core::fmt;
use eventfull_store::Store;
use std::io;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::disk::Weighs;
use sw_data::import::{Looked, ReadAs};
use sw_data::tables::Maker;
use sw_jobs::Work;
use sw_session_api::{ChangeKind, OpenedFile};
use sw_session_host::Tasks;
use ww_si::Bytes;

/// A file, open, as a reader found it.
#[derive(Debug, Clone)]
pub struct FoundFile {
    /// The file.
    pub file: SourceFile,
    /// How the reader read it.
    pub read_as: ReadAs,
    /// What it found.
    pub looked: Looked,
}

/// The session an import is made in, as the import sees it.
pub trait ImportHost: Send + Sync + 'static {
    /// The session's jobs.
    fn work(&self) -> &Work;

    /// Where an import runs.
    fn tasks(&self) -> &Arc<dyn Tasks>;

    /// The store of the project the session has open now.
    fn store(&self) -> Arc<Store>;

    /// What a table made by `actor` says of its maker.
    fn maker(&self, actor: ActorId) -> Maker;

    /// Whether work that `actor` began may go on.
    fn goes_on(&self, actor: ActorId) -> bool;

    /// How much more the disk of the project may take, now; `None` where only the store bounds it. It may wait for the disk.
    fn room(&self) -> Option<Bytes<u64>>;

    /// What the person is told before `size` more bytes are taken in, now. It may wait for the disk.
    fn weighs(&self, size: Bytes<u64>) -> Weighs;

    /// Lets the imports of this host have the room that is otherwise kept free: the person said so.
    fn let_fill(&self);

    /// Counts what was listed at `path` as an unsaved change of the project, and tells who follows its data.
    fn listed(&self, path: &str);

    /// Starts the job that reads the recording in a file onto the timeline of the session, for `actor`, as `sound` says: a sound
    /// onto a track of its own, a capture of packets or a CAN log onto theirs. It may wait for the disk, not for the file.
    ///
    /// # Errors
    ///
    /// Why it is not read, in a sentence.
    fn take_sound(&self, actor: ActorId, sound: FoundFile) -> Result<OpenedFile, String>;

    /// Tells the session's callers that `what` changed.
    fn note(&self, what: ChangeKind);
}

/// Why an import did not begin.
#[derive(Debug)]
pub enum NotBegun {
    /// The session runs as many jobs as it can.
    Busy,
    /// Its caller was stopped, or left.
    Stopped,
    /// The project it was for is not open any more.
    OtherProject,
    /// No thread could be started for it.
    Thread(io::Error),
}

impl fmt::Display for NotBegun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("too many jobs run in this project: wait until one ends, or stop one"),
            Self::Stopped => f.write_str("its caller was stopped"),
            Self::OtherProject => f.write_str("another project is open now: begin again in it"),
            Self::Thread(error) => write!(f, "the job did not start: {error}"),
        }
    }
}

impl core::error::Error for NotBegun {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Thread(error) => Some(error),
            Self::Busy | Self::Stopped | Self::OtherProject => None,
        }
    }
}
