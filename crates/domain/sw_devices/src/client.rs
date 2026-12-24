//! What every open device is asked over its client, however it was reached: its firmware and to blink.

use crate::mismatch;
use crate::port::PortError;
use logweaver_marks::Text;
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver_client::ww_si::{self, Secs};
use wire_weaver_client::{ClientConfig, Commander, DynClient};
use ww_firmware_info::{FirmwareSummaryOwned, VersionOwned};
use ww_indication::Second;

/// How long a device blinks to be found.
const IDENTIFY: Secs<u32> = Secs::new(3);
/// The status a hub refuses a device with that it does not know (`ww_byte_stream::Status::UnknownDevice`).
const HUB_UNKNOWN_DEVICE: u8 = 1;
/// How many characters of a commit a firmware line shows, as git's short form.
const COMMIT_CHARS: usize = 7;

/// Why a device was not opened.
pub(crate) struct Refused {
    pub(crate) error: PortError,
    /// The device took no connection or left it: another client may have it. False when it answered, or the cause lies
    /// on this side.
    pub(crate) maybe_taken: bool,
}

impl From<Refused> for PortError {
    fn from(refused: Refused) -> Self {
        refused.error
    }
}

/// Opens the device `config` names.
pub(crate) async fn connect_with(config: ClientConfig) -> Result<DynClient, Refused> {
    use wire_weaver_client::Error as Cause;
    let connected = DynClient::from_config(config).connect().await;
    connected.map_err(|e| {
        let cause = e.downcast_ref::<Cause>();
        // An error of the socket alone has no kind of the client's.
        let maybe_taken = cause.is_none_or(|cause| {
            matches!(
                cause,
                Cause::ConnectFailed { .. }
                    | Cause::Timeout
                    | Cause::LinkSetupTimeout
                    | Cause::NoPingFromDevice
                    | Cause::Disconnected
                    | Cause::Transport(_)
            )
        });
        let error = match cause {
            Some(Cause::DeviceNotFound { .. } | Cause::HubRefused { status: HUB_UNKNOWN_DEVICE, .. }) => PortError::UnknownDevice,
            cause => match cause.and_then(mismatch::of) {
                Some(mismatch) => PortError::Mismatch(mismatch),
                None => PortError::Hub(Error::unavailable(e)),
            },
        };
        Refused { error, maybe_taken }
    })
}

/// Closes `client`, once the device let go.
pub(crate) async fn close(client: Arc<DynClient>) -> Result<(), PortError> {
    client.disconnect().asynch().await.map_err(|e| PortError::Hub(Error::unavailable(e)))
}

/// Clients of the standard traits a device may serve anywhere in its API.
macro_rules! trait_client {
    ($client:ident, $module:ident, $krate:ident :: $tr:ident, $gid:path) => {
        struct $client {
            cmd: Commander,
        }

        impl $client {
            fn new(device: &DynClient) -> Self {
                Self { cmd: device.global_attachment($gid, stringify!($tr)).cmd_tx_take() }
            }
        }

        mod $module {
            use super::*;
            wire_weaver::ww_codegen!(
                $krate :: $tr for $client,
                client = "trait_client",
                no_alloc = false,
                use_async = true,
            );
        }
    };
}

trait_client!(
    FirmwareInfoClient,
    firmware_info_client,
    ww_firmware_info::FirmwareInfo,
    ww_firmware_info::FIRMWARE_INFO_FULL_GID
);
trait_client!(IndicationClient, indication_client, ww_indication::Indication, ww_indication::INDICATION_FULL_GID);

/// The firmware `device` runs, in one line; `None` when it does not tell.
pub(crate) async fn firmware(device: &DynClient) -> Option<String> {
    match FirmwareInfoClient::new(device).read_FIRMWARE().read().await {
        Ok(summary) => Some(firmware_line(&summary)),
        Err(e) => {
            no_firmware(&e);
            None
        }
    }
}

/// "portwright 0.5.0 (a1b2c3d-dirty)".
fn firmware_line(summary: &FirmwareSummaryOwned) -> String {
    let built = format!("{} {}", summary.name.as_str(), version(&summary.version));
    match &summary.git {
        Some(git) => {
            let commit: String = git.commit.iter().map(|byte| format!("{byte:02x}")).collect();
            let dirty = if git.dirty { "-dirty" } else { "" };
            format!("{built} ({}{dirty})", commit.get(..COMMIT_CHARS).unwrap_or(&commit))
        }
        None => built,
    }
}

/// "0.5.0-rc.1+b2".
pub(crate) fn version(version: &VersionOwned) -> String {
    let pre = version.pre.as_ref().map(|pre| format!("-{}", pre.as_str())).unwrap_or_default();
    let build = version.build.as_ref().map(|build| format!("+{}", build.as_str())).unwrap_or_default();
    format!("{}.{}.{}{pre}{build}", version.major.0, version.minor.0, version.patch.0)
}

/// Blinks `device` for [IDENTIFY].
pub(crate) async fn identify(device: &DynClient) -> Result<(), PortError> {
    let blinked = IndicationClient::new(device).identify(Second::from(IDENTIFY)).call().await;
    blinked.map_err(|e| PortError::Hub(Error::unavailable(e)))
}

/// An opened device did not tell its firmware because of `error`.
fn no_firmware(error: &dyn core::fmt::Display) {
    logweaver_marks::info!(
        name: "device.no_firmware",
        "a device did not tell its firmware: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The start of `text`, at most `max` bytes, cut at a character boundary.
pub(crate) fn cut(text: &str, max: usize) -> String {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default().to_owned()
}
