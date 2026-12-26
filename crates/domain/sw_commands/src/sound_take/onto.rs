//! Whose tracks a take goes on. A sound card on another port is another endpoint of the system, and an endpoint has tracks
//! of its own; the same card goes on those it had (REC-19).

use super::marks;
use crate::record_needs::RecordHost;
use eventfull_audio_in::{EndpointOwned, SourceOwned};
use eventfull_audio_record::{RecordError, begun_by, endpoint_of_tracks};
use sw_api_types::RunId;
use sw_capture::eventfull_store::Store;
use sw_devices::SOUND_KEY_PREFIX;
use sw_session_api::{TakeLayoutOwned, TakeOnto};
use sw_session_host::lock::locked;
use ww_si::Count;
use ww_si::units::Item;

/// The tracks a take goes on, as the recorder takes them.
#[derive(Default)]
pub(super) struct Tracks {
    /// The take that began them as its own.
    pub begun_by: Option<Count<Item, u32>>,
    /// The endpoint they are of; `None` for the take's own.
    pub of: Option<String>,
    /// Whether the take before is on others, though this one was to go on.
    pub apart: bool,
}

/// The tracks of take `number` of `source`, laid out as `layout`, whose last take before is `last`.
///
/// # Errors
///
/// The store does not read.
pub(super) fn of<H: RecordHost>(
    process: Option<&H>,
    store: &Store,
    (source, number, last): (&SourceOwned, Count<Item, u32>, Option<RunId>),
    layout: &TakeLayoutOwned,
) -> Result<Tracks, RecordError> {
    if layout.onto == TakeOnto::New {
        return Ok(Tracks { begun_by: Some(number), ..Tracks::default() });
    }
    let Some(last) = last else { return Ok(Tracks::default()) };
    let apart = Tracks { apart: true, ..Tracks::default() };
    let was = sw_sound::card_of(&store.run_record(last)?);
    let moved = was.filter(|was| was.id != source.endpoint.id);
    if moved.is_some_and(|was| !process.is_some_and(|process| is_same(process, &was, &source.endpoint))) {
        return Ok(apart);
    }
    match endpoint_of_tracks(store, last, source) {
        Ok(endpoint) => Ok(Tracks {
            begun_by: begun_by(store, last)?,
            of: Some(endpoint),
            apart: false,
        }),
        Err(error @ RecordError::OtherFormat { .. }) => {
            marks::tracks_apart(&source.endpoint.name, &error);
            Ok(apart)
        }
        Err(error) => Err(error),
    }
}

/// Whether `now` is the card that was `was` on another port: of the same model and serial number, and `was` is gone. Of
/// two alike that are there at once neither is the other.
fn is_same<H: RecordHost>(process: &H, was: &EndpointOwned, now: &EndpointOwned) -> bool {
    let alike = match (&was.usb, &now.usb) {
        (Some(was), Some(now)) => (was.id, &was.serial) == (now.id, &now.serial),
        _ => was.device == now.device,
    };
    alike && !locked(process.bench()).is_present(&format!("{SOUND_KEY_PREFIX}{}", was.id))
}
