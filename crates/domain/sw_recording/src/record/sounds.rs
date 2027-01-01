//! The sound cards' inputs of a recording: opened with its streams, each recorded by a take of its own (DEV-19).

use super::Picked;
use super::refused::Refused;
#[cfg(not(target_arch = "wasm32"))]
use super::refused::other;
use crate::host::RecordHost;
#[cfg(not(target_arch = "wasm32"))]
use crate::marks;
use std::sync::Arc;
use sw_api_types::TapeRun;

/// Sound cards' inputs opened for a recording.
#[cfg(not(target_arch = "wasm32"))]
pub(super) type Sounds<H> = Vec<crate::sound_take::Opened<H>>;

/// The browser opens no sound card.
#[cfg(target_arch = "wasm32")]
pub(super) type Sounds<H> = Vec<(core::convert::Infallible, core::marker::PhantomData<H>)>;

/// Opens the sound cards' inputs of `picked`; one that does not open is logged and goes to `refused`.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn open_sounds<H: RecordHost>(process: &Arc<H>, picked: Vec<Picked<'_>>, refused: &mut Refused) -> Sounds<H> {
    let mut opened = Vec::with_capacity(picked.len());
    for picked in picked {
        let Some(input) = &picked.device.sound else { continue };
        let role = &picked.device.role;
        match crate::sound_take::open(process, role, input) {
            Ok(input) => opened.push(input),
            Err(error) => {
                marks::not_opened(role, &picked.stream.name, &crate::sound_take::refused(role, &error));
                refused.add(picked.source_ref(), other(&error.to_string()));
            }
        }
    }
    opened
}

#[cfg(target_arch = "wasm32")]
pub(super) fn open_sounds<H: RecordHost>(_process: &Arc<H>, _picked: Vec<Picked<'_>>, _refused: &mut Refused) -> Sounds<H> {
    Vec::new()
}

/// Begins the takes of `sounds` in `session`, their runs to join the recording's tape. One that does not begin is
/// logged and goes to `refused`; how many did not.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn begin_takes<H: RecordHost>(session: &Arc<H::Session>, tape: TapeRun, sounds: Sounds<H>, refused: &mut Refused) -> usize {
    if sounds.is_empty() {
        return 0;
    }
    let failed = crate::sound_take::begin(session, tape.tape, sounds);
    for (role, error) in &failed {
        let samples = crate::streaming::samples();
        marks::not_opened(role, &samples.name, &crate::sound_take::refused(role, error));
        refused.add(sw_session_host::recorders::source_ref(role, &samples), other(&error.to_string()));
    }
    failed.len()
}

#[cfg(target_arch = "wasm32")]
pub(super) fn begin_takes<H: RecordHost>(_session: &Arc<H::Session>, _tape: TapeRun, _sounds: Sounds<H>, _refused: &mut Refused) -> usize {
    0
}
