//! The released firmware file of a Portwright: the one of the version it says it runs (LOG-1).
//!
//! The address is made of Portwright's own repository, three numbers and one of two variants. No text of the device
//! gets into it. What comes back is used only after Portwright's own checks: the sum, the signature by a key of its
//! releases, and the version and variant the image says.

use crate::error::UpdateError;
use core::fmt;
use portwright_core::release::{
    Asset, CHECKSUM_SIZE_MAX_BYTES, ELF_SIZE_MAX_BYTES, GITHUB_REPO, GithubReleases, ReleaseSource, asset_names, check_files,
    signature_name,
};
use portwright_core::signature::SIGNATURE_SIZE_MAX_BYTES;
use portwright_core::variant::FirmwareVariant;
use semver::Version;
use std::sync::Arc;
use sw_log::released::{Progress, Released, Vendor};
use sw_tree::typed::Device;
use wire_weaver::call::{BoxFuture, Source};
use ww_firmware_info::{BuildProfileOwned, FirmwareSummaryOwned};
use ww_si::Bytes;

/// What the API of a Portwright is called.
const API: &str = "portwright_api ";
/// What the firmware of a release is called.
const FIRMWARE: &str = "portwright";
/// The name, version and build of the running firmware.
const SUMMARY: &str = "device.firmware.FIRMWARE";
/// Which firmware of the release runs.
const VARIANT: &str = "device.firmware_variant";

/// The released firmware files of Portwrights.
#[derive(Debug, Clone)]
pub struct PortwrightFiles {
    source: Arc<dyn ReleaseSource>,
}

impl PortwrightFiles {
    /// Those on GitHub, asked by the app of this `version`. Nothing is asked until a file is fetched.
    pub fn new(version: &str) -> Self {
        Self::on(Arc::new(GithubReleases::new(&format!("scopewright/{version}"))))
    }

    /// Those of `source`.
    pub fn on(source: Arc<dyn ReleaseSource>) -> Self {
        Self { source }
    }

    /// The file of the firmware `summary` in the `variant`, of a device with the API `api`.
    ///
    /// # Errors
    ///
    /// Why no release has it.
    pub fn of(&self, api: &str, summary: &FirmwareSummaryOwned, variant: Option<FirmwareVariant>) -> Result<PortwrightFile, NotReleased> {
        if self.source.accepted_keys().is_empty() {
            return Err(NotReleased::NoKeys);
        }
        let (variant, version) = release_of(api, summary, variant)?;
        let (name, _) = asset_names(variant, &version);
        Ok(PortwrightFile {
            source: Arc::clone(&self.source),
            site: format!("github.com/{GITHUB_REPO}"),
            name,
            variant,
            version,
        })
    }
}

impl Vendor for PortwrightFiles {
    fn offer(&self, device: Device) -> BoxFuture<'static, Result<Arc<dyn Released>, String>> {
        let files = self.clone();
        Box::pin(async move {
            if !device.api().starts_with(API) {
                return Err(NotReleased::OtherDevice.to_string());
            }
            let summary = device.read::<FirmwareSummaryOwned>(SUMMARY).await.map_err(|error| error.to_string())?;
            let variant = if device.has(VARIANT) {
                // one that is neither refuses the read
                device.read::<portwright_api::FirmwareVariant>(VARIANT).await.ok().and_then(known)
            } else {
                None
            };
            let file = files.of(device.api(), &summary, variant).map_err(|why| why.to_string())?;
            Ok(Arc::new(file) as Arc<dyn Released>)
        })
    }
}

/// `variant` when a release of today has it.
fn known(variant: portwright_api::FirmwareVariant) -> Option<FirmwareVariant> {
    match variant {
        portwright_api::FirmwareVariant::Standard => Some(FirmwareVariant::Standard),
        portwright_api::FirmwareVariant::Lab => Some(FirmwareVariant::Lab),
        _ => None,
    }
}

/// Why no release has the firmware of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotReleased {
    /// It is no Portwright.
    OtherDevice,
    /// It runs another firmware than the one of the releases.
    OtherFirmware,
    /// It was built on a PC: a debug build, one with changes of its own, or a version between two releases.
    OwnBuild,
    /// It does not say which of the release's firmwares it is.
    NoVariant,
    /// This build of the app has no key to check a release with.
    NoKeys,
}

impl fmt::Display for NotReleased {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OtherDevice => "This app knows no released firmware files for this device.",
            Self::OtherFirmware => "The device runs a firmware that is in no release.",
            Self::OwnBuild => "The device runs a build that is no release.",
            Self::NoVariant => "The device does not say which firmware of the release it runs.",
            Self::NoKeys => "This app has no key to check a release with.",
        })
    }
}

impl core::error::Error for NotReleased {}

/// The release that the firmware `summary` is of.
fn release_of(
    api: &str,
    summary: &FirmwareSummaryOwned,
    variant: Option<FirmwareVariant>,
) -> Result<(FirmwareVariant, Version), NotReleased> {
    let version = &summary.version;
    let is_release = matches!(summary.profile, BuildProfileOwned::Release);
    let is_changed = summary.git.as_ref().is_some_and(|git| git.dirty);
    if !api.starts_with(API) {
        Err(NotReleased::OtherDevice)
    } else if summary.name.as_str() != FIRMWARE {
        Err(NotReleased::OtherFirmware)
    } else if !is_release || is_changed || version.pre.is_some() {
        Err(NotReleased::OwnBuild)
    } else {
        let numbers = Version::new(version.major.0.into(), version.minor.0.into(), version.patch.0.into());
        variant.map(|variant| (variant, numbers)).ok_or(NotReleased::NoVariant)
    }
}

/// The firmware file of one release of Portwright.
#[derive(Debug)]
pub struct PortwrightFile {
    source: Arc<dyn ReleaseSource>,
    site: String,
    name: String,
    variant: FirmwareVariant,
    version: Version,
}

impl PortwrightFile {
    /// The file `name` of the release.
    fn asset(&self, name: &str) -> Asset {
        Asset {
            name: name.to_owned(),
            url: format!("https://github.com/{GITHUB_REPO}/releases/download/v{}/{name}", self.version),
            // the site says it with the file
            size_bytes: 0,
        }
    }

    /// The checked file.
    fn checked(&self, progress: &Progress) -> Result<Vec<u8>, UpdateError> {
        let (elf_name, checksum_name) = asset_names(self.variant, &self.version);
        let small = |name: &str, max| self.source.fetch(&self.asset(name), max, &mut |_, _| {});
        // the small ones first: a release without them is refused before the large one is fetched
        let checksum = small(&checksum_name, CHECKSUM_SIZE_MAX_BYTES)?;
        let signature = small(&signature_name(&elf_name), SIGNATURE_SIZE_MAX_BYTES)?;
        let mut told = |done, total| progress.tell(Bytes::new(done), Bytes::new(total));
        let elf = self.source.fetch(&self.asset(&elf_name), ELF_SIZE_MAX_BYTES, &mut told)?;
        let keys = self.source.accepted_keys();
        check_files(keys, self.variant, &self.version, &elf, &checksum, &signature)?;
        Ok(elf)
    }
}

impl Released for PortwrightFile {
    fn name(&self) -> &str {
        &self.name
    }

    fn site(&self) -> &str {
        &self.site
    }

    fn size_max(&self) -> Bytes<u64> {
        Bytes::new(ELF_SIZE_MAX_BYTES)
    }

    fn fetch(&self, progress: &Progress) -> Result<Vec<u8>, Source> {
        self.checked(progress).map_err(Source::from)
    }
}
