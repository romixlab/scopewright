//! What every open device is asked over its client, however it was reached: its firmware, to blink, and what its mount
//! slots hold.

use crate::mismatch;
use crate::port::PortError;
use logweaver_marks::Text;
use std::sync::Arc;
use wire_weaver::call::Error;
use wire_weaver::prelude::UNib32;
use wire_weaver::slot::MountBackend;
use wire_weaver_client::ww_client_server::{PathKind, ResourceIndex};
use wire_weaver_client::ww_si::{self, Secs};
use wire_weaver_client::{ClientConfig, Commander, DynClient};
use ww_board_info::BoardSummaryOwned;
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

/// The mount slot at `path` of the open `device`, followed until it is dropped; its API is learned when one is loaded.
pub(crate) async fn slot(device: &DynClient, path: &[u32]) -> Result<Arc<dyn MountBackend>, PortError> {
    let failed = |error: wire_weaver_client::Error| PortError::Hub(Error::unavailable(error));
    let path: Vec<ResourceIndex> = path.iter().map(|id| ResourceIndex::new(UNib32(*id))).collect();
    let slot = device.cmd().mount_slot(PathKind::absolute(&path)).map_err(failed)?;
    Ok(Arc::new(slot.view().await.map_err(failed)?))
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
trait_client!(BoardInfoClient, board_info_client, ww_board_info::BoardInfo, ww_board_info::BOARD_INFO_FULL_GID);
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

/// The board `device` is built on, as [board_name] writes it; `None` when it does not tell.
pub(crate) async fn board(device: &DynClient) -> Option<String> {
    match BoardInfoClient::new(device).read_BOARD().read().await {
        Ok(summary) => board_name(&summary),
        Err(e) => {
            no_board(&e);
            None
        }
    }
}

/// "b135b": the board's number and its revision, "b135" without one, in lower-case letters and digits. The number is
/// the word of the name that ends in a digit, "B153" of "Portwright B153"; a name without one counts whole.
fn board_name(summary: &BoardSummaryOwned) -> Option<String> {
    let whole = summary.name.as_str();
    let number = whole
        .split_whitespace()
        .rfind(|word| word.starts_with(|c: char| c.is_ascii_alphabetic()) && word.ends_with(|c: char| c.is_ascii_digit()));
    let name = plain(number.unwrap_or(whole));
    (!name.is_empty()).then(|| name + &plain(summary.revision.as_str()))
}

/// The letters and digits of `text`, in lower case.
pub(crate) fn plain(text: &str) -> String {
    let kept = text.chars().filter(char::is_ascii_alphanumeric);
    kept.map(|c| c.to_ascii_lowercase()).collect()
}

/// "portwright" of `portwright_api`.
pub(crate) fn product_of(api_crate: &str) -> &str {
    api_crate.strip_suffix("_api").unwrap_or(api_crate)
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

/// An opened device did not tell its board because of `error`.
fn no_board(error: &dyn core::fmt::Display) {
    logweaver_marks::info!(
        name: "device.no_board",
        "a device did not tell its board: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The start of `text`, at most `max` bytes, cut at a character boundary.
pub(crate) fn cut(text: &str, max: usize) -> String {
    text.get(..text.floor_char_boundary(max)).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::ww_api::prelude::MaxLen;
    use ww_board_info::RevisionSource;

    fn board(name: &str, revision: &str) -> Option<String> {
        let text = |text: &str| text.to_owned();
        board_name(&BoardSummaryOwned {
            name: MaxLen::new(text(name)).expect("short"),
            revision: MaxLen::new(text(revision)).expect("short"),
            revision_source: RevisionSource::Assumed,
            variant: MaxLen::new(String::new()).expect("short"),
            bom_variant: MaxLen::new(String::new()).expect("short"),
            serial: MaxLen::new(String::new()).expect("short"),
            build_date: None,
        })
    }

    #[test]
    fn a_board_is_its_number_and_revision() {
        assert_eq!(board("B135", "B").as_deref(), Some("b135b"));
        assert_eq!(board("B135", "").as_deref(), Some("b135"), "its revision is not known");
        assert_eq!(board("Portwright B153", "B").as_deref(), Some("b153b"), "the product before it is left out");
        assert_eq!(board("Bench Rig", "2").as_deref(), Some("benchrig2"), "a name without a number");
        assert_eq!(board("", "B"), None);
    }

    #[test]
    fn a_product_is_named_after_its_api() {
        assert_eq!(product_of("portwright_api"), "portwright");
        assert_eq!(product_of("b135_api"), "b135");
        assert_eq!(product_of("thermo"), "thermo");
    }
}
