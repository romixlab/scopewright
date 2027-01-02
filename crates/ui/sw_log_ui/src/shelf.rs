//! The firmware file of a Log panel, and the work that puts one there: off the thread that draws (LOG-1).

use crate::pick::{Chosen, Picker};
use crate::sources::Sources;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_log::build_id::BuildId;
use sw_log::firmware::{FILE_MAX, Firmware, FirmwareError, Fit};
use sw_log::off_thread;
use sw_log::opened::{Opened, Origin};
use sw_log::released::{Progress, Released};
use sw_panels::Failed;
use sw_tree::typed::Device;
use ww_log::DefmtInfoOwned;

/// What the thread that reads a file is called.
const READER: &str = "firmware file";
/// What the thread that fetches one is called.
const FETCHER: &str = "firmware release";

/// What a panel knows of the firmware file: the work on another thread puts it here, the panel draws it.
#[derive(Clone, Default)]
pub(crate) struct Shelf(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    file: Option<Arc<Opened>>,
    looked: Option<Looked>,
}

/// What the search for the file of a build came to.
#[derive(Clone)]
pub(crate) struct Looked {
    /// The build.
    pub(crate) build: BuildId,
    /// What could not be looked at.
    pub(crate) problems: Vec<String>,
    /// The released file of the build, or why there is none.
    pub(crate) offer: Result<Arc<dyn Released>, String>,
}

impl Shelf {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The open file.
    pub(crate) fn file(&self) -> Option<Arc<Opened>> {
        self.held().file.clone()
    }

    /// What the last search came to.
    pub(crate) fn looked(&self) -> Option<Looked> {
        self.held().looked.clone()
    }
}

/// A file for the log of the firmware that said `info`, and where it goes.
#[derive(Clone)]
pub(crate) struct Job {
    pub(crate) shelf: Shelf,
    pub(crate) sources: Sources,
    pub(crate) info: DefmtInfoOwned,
}

impl Job {
    /// Asks for a file with `picker` and opens it when it can read the log.
    pub(crate) async fn open(self, picker: Arc<dyn Picker>) -> Result<String, Failed> {
        let Some(chosen) = picker.pick().await.map_err(Failed::new)? else {
            return Ok("No file was opened.".to_owned());
        };
        let read = off_thread(READER, move || self.take_chosen(&chosen)).await;
        read.map_err(|error| Failed::new(format!("The file was not read: {error}.")))?
    }

    /// Opens the file the person chose and keeps it.
    fn take_chosen(&self, chosen: &Chosen) -> Result<String, Failed> {
        match chosen {
            #[cfg(not(target_arch = "wasm32"))]
            Chosen::Path(path) => {
                let elf = sw_log::firmware::bytes_of(path).map_err(failed)?;
                let firmware = Firmware::parse(&sw_log::firmware::name_of(path), &elf);
                self.take(firmware, &elf, |_| (Origin::Picked, Some(path.clone())))
            }
            Chosen::Bytes { bytes, .. } if bytes.len() as u64 > FILE_MAX.get() => Err(failed(FirmwareError::TooLarge)),
            Chosen::Bytes { name, bytes } => self.take(Firmware::parse(name, bytes), bytes, |_| (Origin::Picked, None)),
        }
    }

    /// Looks for the file on this PC, then asks the vendor whether `device` runs a released firmware.
    pub(crate) async fn find(self, device: Device) -> Result<String, Failed> {
        let Some(build) = BuildId::of(self.info.build_id.as_slice()) else {
            return Ok("The device does not say which build it runs.".to_owned());
        };
        let (opened, problems) = self.search().await;
        let done = match &opened {
            Some(opened) => format!("The lines are read with {}.", opened.firmware.name()),
            None => "No firmware file of this build was found on this PC.".to_owned(),
        };
        let offer = match (&opened, &self.sources.vendor) {
            (Some(_), _) => Err("The firmware file is open already.".to_owned()),
            (None, Some(vendor)) => vendor.offer(device).await,
            (None, None) => Err("This app knows no released firmware files.".to_owned()),
        };
        let mut held = self.shelf.held();
        held.looked = Some(Looked { build, problems, offer });
        // the person may have opened one meanwhile
        let has_own = held.file.as_ref().is_some_and(|file| matches!(file.firmware.fits(&self.info), Ok(Fit::Same)));
        if let Some(opened) = opened.filter(|_| !has_own) {
            held.file = Some(Arc::new(opened));
        }
        Ok(done)
    }

    /// The file on this PC, and what could not be looked at.
    #[cfg(not(target_arch = "wasm32"))]
    async fn search(&self) -> (Option<Opened>, Vec<String>) {
        let Some(roots) = self.sources.roots.clone() else {
            return (None, Vec::new());
        };
        let info = self.info.clone();
        match off_thread(READER, move || roots.search(&info)).await {
            Ok(search) => (search.opened, search.problems.iter().map(ToString::to_string).collect()),
            Err(error) => (None, vec![format!("This PC was not searched: {error}.")]),
        }
    }

    /// A page has no files to look through.
    #[cfg(target_arch = "wasm32")]
    async fn search(&self) -> (Option<Opened>, Vec<String>) {
        (None, Vec::new())
    }

    /// Fetches the file `released`, opens it and keeps it. The one step that reaches the network.
    pub(crate) async fn get(self, released: Arc<dyn Released>, progress: Arc<Progress>) -> Result<String, Failed> {
        let fetched = off_thread(FETCHER, move || self.fetch(&*released, &progress)).await;
        fetched.map_err(|error| Failed::new(format!("The file was not fetched: {error}.")))?
    }

    fn fetch(&self, released: &dyn Released, progress: &Progress) -> Result<String, Failed> {
        let elf = released.fetch(progress).map_err(|error| Failed::new(error.to_string()))?;
        let firmware = Firmware::parse(released.name(), &elf).and_then(|firmware| match firmware.fits(&self.info)? {
            Fit::Same => Ok(firmware),
            // a fetched file is used only when the build proves it
            Fit::Unproven => Err(FirmwareError::OtherBuild),
        });
        let origin = Origin::Release(released.site().to_owned());
        self.take(firmware, &elf, |kept| (origin, kept))
    }

    /// Opens `firmware`, which `elf` holds, when it reads the log; the file opened before stays when it does not. One
    /// that is proven to be of the device's build is kept in the cache: `found` tells from its place there where it was
    /// found and where it is.
    fn take(
        &self,
        firmware: Result<Firmware, FirmwareError>,
        elf: &[u8],
        found: impl FnOnce(Option<PathBuf>) -> (Origin, Option<PathBuf>),
    ) -> Result<String, Failed> {
        let firmware = firmware.map_err(failed)?;
        let fit = firmware.fits(&self.info).map_err(failed)?;
        let mut done = format!("The lines are read with {}.", firmware.name());
        let kept = self.keep(&firmware, &fit, elf).unwrap_or_else(|why| {
            done = format!("{done} It was not kept for the next time: {why}.");
            None
        });
        let (origin, path) = found(kept);
        self.shelf.held().file = Some(Arc::new(Opened { firmware: Arc::new(firmware), origin, path }));
        Ok(done)
    }

    /// Keeps `elf` in the cache when it is the file of the device's build; gives back where.
    #[cfg(not(target_arch = "wasm32"))]
    fn keep(&self, firmware: &Firmware, fit: &Fit, elf: &[u8]) -> std::io::Result<Option<PathBuf>> {
        match (&self.sources.roots, firmware.build_id(), fit) {
            (Some(roots), Some(build), Fit::Same) => roots.keep(&build, elf).map(Some),
            _ => Ok(None),
        }
    }

    /// A page keeps no files.
    #[cfg(target_arch = "wasm32")]
    fn keep(&self, _firmware: &Firmware, _fit: &Fit, _elf: &[u8]) -> std::io::Result<Option<PathBuf>> {
        Ok(None)
    }
}

/// `error` in words.
#[expect(clippy::needless_pass_by_value, reason = "it is what map_err gives")]
fn failed(error: FirmwareError) -> Failed {
    Failed::new(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Chosen, Job, Shelf, Sources};
    use sw_log::fixture::elf;
    use wire_weaver::prelude::MaxLen;
    use ww_log::{DefmtEncoding, DefmtInfoOwned};

    fn chosen(name: &str, build: u8) -> Chosen {
        let elf = elf(&[build; 20], "raw", &[("defmt_info", "up")]).expect("the file is made");
        Chosen::Bytes { name: name.to_owned(), bytes: elf.into() }
    }

    #[test]
    fn a_file_of_another_build_is_refused_and_the_open_one_stays() {
        let build_id = MaxLen::new(vec![7; 20]).expect("a short build id");
        let info = DefmtInfoOwned { encoding: DefmtEncoding::Raw, build_id };
        let job = Job { shelf: Shelf::default(), sources: Sources::default(), info };
        assert!(job.take_chosen(&chosen("right.elf", 7)).is_ok());
        assert!(job.take_chosen(&chosen("wrong.elf", 8)).is_err());
        let file = job.shelf.file().expect("a file is open");
        assert_eq!(file.firmware.name(), "right.elf");
    }
}
