//! The way into the app from another PC, which is open while an agent runs there (AI-32).

use super::Agents;
use std::net::SocketAddr;
use std::sync::{Arc, PoisonError};

/// Why no agent of another PC can connect.
#[derive(Debug)]
pub enum DoorError {
    /// The app takes no agents.
    Closed,
    /// This PC is in no tailnet.
    NoTailnet,
    /// The address of this PC was not taken.
    Listen(SocketAddr, std::io::Error),
}

impl core::fmt::Display for DoorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Closed => f.write_str("Scopewright takes no agents now: turn on mcp.socket in Settings, Agents"),
            Self::NoTailnet => {
                f.write_str("this PC has no address of a tailnet: an agent on another PC connects over it, so start Tailscale")
            }
            Self::Listen(address, error) => write!(f, "{address} was not opened for agents of other PCs: {error}"),
        }
    }
}

impl core::error::Error for DoorError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Listen(_, error) => Some(error),
            Self::Closed | Self::NoTailnet => None,
        }
    }
}

/// What lets agents of other PCs in, which the host of the app's agents gives.
pub trait Door: Send + Sync {
    /// Whether it could open now.
    ///
    /// # Errors
    ///
    /// [DoorError::NoTailnet].
    fn check(&self) -> Result<(), DoorError>;

    /// Opens it, or joins those it is open for. It may block shortly.
    ///
    /// # Errors
    ///
    /// [DoorError].
    fn open(&self) -> Result<Opened, DoorError>;
}

/// The door is open while one of these lives.
pub struct Opened {
    /// Where agents connect.
    pub address: SocketAddr,
    /// Closes the door with the last one.
    _hold: Box<dyn Send>,
}

impl core::fmt::Debug for Opened {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Opened").field("address", &self.address).finish_non_exhaustive()
    }
}

impl Opened {
    /// The door at `address`, which closes once every `hold` dropped.
    pub fn new(address: SocketAddr, hold: Box<dyn Send>) -> Self {
        Self { address, _hold: hold }
    }
}

/// The door of an app; `None` while it takes no agents.
pub(super) type Way = Arc<std::sync::Mutex<Option<Arc<dyn Door>>>>;

impl Agents {
    /// Notes the way in from other PCs; `None` once there is none.
    pub fn set_door(&self, door: Option<Arc<dyn Door>>) {
        *self.door.lock().unwrap_or_else(PoisonError::into_inner) = door;
    }

    /// The way in from other PCs.
    ///
    /// # Errors
    ///
    /// [DoorError::Closed] while the app takes no agents.
    pub fn door(&self) -> Result<Arc<dyn Door>, DoorError> {
        self.door.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or(DoorError::Closed)
    }
}
