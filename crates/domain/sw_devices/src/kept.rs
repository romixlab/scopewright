//! What the app remembers of each device over restarts and projects (REC-22): the person's name of it, how its
//! recordings are laid out on tracks (TL-296), the inputs ticked, a sound card's format, gain knob, set-up and whether it is recorded shared. Held by
//! the device's key and, natively, kept in a file.
//!
//! A change counts at once ([KeptInputs::change]) and is written by [KeptInputs::save], which may block.

use crate::lock::locked;
use eventfull_audio_in::SetupOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use sw_api::sw_camera_api::CameraSetUp;
use sw_api::sw_session_api::{InputFormat, TakeLayoutOwned};

#[cfg(not(target_arch = "wasm32"))]
mod file;

/// Most devices remembered.
pub const KEPT_INPUTS_MAX: u32 = 256;

/// Most changes that wait to be written: a disk that hangs lets no more pile up.
#[cfg(not(target_arch = "wasm32"))]
const UNSAVED_MAX: usize = 1_024;

/// Why something is not remembered, or in memory alone.
#[derive(Debug)]
pub enum KeptInputsError {
    /// As many devices are remembered as there is room for.
    TooMany,
    /// More changes wait to be written than are held.
    #[cfg(not(target_arch = "wasm32"))]
    Behind,
    /// The file could not be read or written.
    Io(std::io::Error),
    /// The file does not hold what this version reads.
    #[cfg(not(target_arch = "wasm32"))]
    NotKept(String),
}

impl core::fmt::Display for KeptInputsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany => write!(f, "at most {KEPT_INPUTS_MAX} devices keep how they are recorded"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Behind => write!(f, "the disk does not keep up: {UNSAVED_MAX} changes wait to be written"),
            Self::Io(e) => write!(f, "the sources' settings could not be read or written: {e}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::NotKept(why) => write!(f, "the file of the sources' settings does not read: {why}"),
        }
    }
}

impl core::error::Error for KeptInputsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// What is remembered of one device; the default is nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeptInput {
    /// The name the person gave it.
    pub name: Option<String>,
    /// How its next recordings are laid out on tracks.
    pub layout: TakeLayoutOwned,
    /// The paths of its inputs ticked for the common Record button.
    pub ticked: BTreeSet<String>,
    /// The rate, bits and blocks it was used at last.
    pub format: Option<InputFormat>,
    /// Whether its recordings share it with other programs (REC-23).
    pub is_shared: bool,
    /// Whether it has a gain knob, as the person said.
    pub has_knob: Option<bool>,
    /// How the person set its channels up on the hardware.
    pub setup: SetupOwned,
    /// What the person chose for a camera (CAM-4).
    pub camera: Option<CameraSetUp>,
}

/// What is remembered, by the device's key.
type Inputs = BTreeMap<String, KeptInput>;

/// A change of one device, made in memory and again in the file.
#[cfg(not(target_arch = "wasm32"))]
type Change = Box<dyn Fn(&mut KeptInput) + Send>;

/// What is remembered of each device, by its key.
#[derive(Default)]
pub struct KeptInputs {
    inputs: Mutex<Inputs>,
    #[cfg(not(target_arch = "wasm32"))]
    file: Mutex<Option<std::path::PathBuf>>,
    /// The changes the file does not hold yet, the oldest first.
    #[cfg(not(target_arch = "wasm32"))]
    unsaved: Mutex<Vec<(String, Change)>>,
    /// Held while the file is read and written, so that two saves do not overtake each other.
    #[cfg(not(target_arch = "wasm32"))]
    saving: Mutex<()>,
}

impl KeptInputs {
    /// What is remembered of the device `key`.
    pub fn of(&self, key: &str) -> KeptInput {
        locked(&self.inputs).get(key).cloned().unwrap_or_default()
    }

    /// What is remembered of every device, by its key.
    pub fn all(&self) -> BTreeMap<String, KeptInput> {
        locked(&self.inputs).clone()
    }

    /// Changes what is remembered of the device `key`: at once in memory, in the file with the next [Self::save].
    /// Never blocks on the disk. `change` runs again on what the file holds then, which another process of the app may
    /// have written since.
    ///
    /// # Errors
    ///
    /// [KeptInputsError::TooMany] past [KEPT_INPUTS_MAX] devices, nothing changed; else the change holds until the
    /// process ends.
    pub fn change(&self, key: &str, change: impl Fn(&mut KeptInput) + Send + 'static) -> Result<(), KeptInputsError> {
        apply(&mut locked(&self.inputs), key, &change)?;
        #[cfg(not(target_arch = "wasm32"))]
        if locked(&self.file).is_some() {
            let mut unsaved = locked(&self.unsaved);
            if unsaved.len() >= UNSAVED_MAX {
                return Err(KeptInputsError::Behind);
            }
            unsaved.push((key.to_owned(), Box::new(change)));
        }
        Ok(())
    }

    /// Writes the changes the file does not hold yet; blocks on the disk. Does nothing without a file.
    ///
    /// # Errors
    ///
    /// Why the file does not keep them: they hold in memory and wait for the next save. A device past
    /// [KEPT_INPUTS_MAX] in the file is told once the others are written, and not tried again.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self) -> Result<(), KeptInputsError> {
        let _saving = locked(&self.saving);
        // spirit-level: allow(nested-locks) `saving` is held over the whole save, taken here alone and before every other
        let file = locked(&self.file).clone();
        let Some(file) = file.filter(|_| !locked(&self.unsaved).is_empty()) else {
            return Ok(());
        };
        // read again: another process of the app may have written another device's since
        let mut kept = file::read(&file)?;
        let mut told = Ok(());
        let made = {
            let unsaved = locked(&self.unsaved);
            for (key, change) in unsaved.iter() {
                if let Err(error) = apply(&mut kept.inputs, key, change.as_ref()) {
                    told = Err(error);
                }
            }
            unsaved.len()
        };
        file::write(&file, kept)?;
        // those made during the write came after them
        locked(&self.unsaved).drain(..made);
        told
    }

    /// Writes nothing: a browser page has no such file.
    ///
    /// # Errors
    ///
    /// Never.
    #[cfg(target_arch = "wasm32")]
    pub fn save(&self) -> Result<(), KeptInputsError> {
        Ok(())
    }

    /// Keeps the changes in `file` from now on, and takes what it holds. The entry of a device that does not read is
    /// logged and stays in the file until that device is set again.
    ///
    /// # Errors
    ///
    /// Why the file does not read; nothing is remembered then, and the file stays as it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn keep_in(&self, file: std::path::PathBuf) -> Result<(), KeptInputsError> {
        let read = file::read(&file);
        *locked(&self.file) = Some(file);
        let read = read?;
        if !read.unread.is_empty() {
            logweaver_marks::warn!(
                name: "kept.unread",
                "the settings of {devices} devices do not read, they are left in the file",
                devices: u64 = u64::try_from(read.unread.len()).unwrap_or(u64::MAX)
            );
        }
        *locked(&self.inputs) = read.inputs;
        Ok(())
    }
}

/// Changes the device `key` of `inputs`, within [KEPT_INPUTS_MAX]. One left at the default takes no room.
fn apply(inputs: &mut Inputs, key: &str, change: &dyn Fn(&mut KeptInput)) -> Result<(), KeptInputsError> {
    let mut input = inputs.get(key).cloned().unwrap_or_default();
    change(&mut input);
    if input == KeptInput::default() {
        inputs.remove(key);
        return Ok(());
    }
    let full = usize::try_from(KEPT_INPUTS_MAX).is_ok_and(|max| inputs.len() >= max);
    if full && !inputs.contains_key(key) {
        return Err(KeptInputsError::TooMany);
    }
    inputs.insert(key.to_owned(), input);
    Ok(())
}
