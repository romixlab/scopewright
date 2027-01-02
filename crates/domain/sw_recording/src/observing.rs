//! A property opened for a recording: observed at its level, every sample of a batched one where the device gives them,
//! else its value at each change.

use sw_device_capture::Items;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::Error;
use wire_weaver::observe::{ObserveMode, ObserveProperty, ObserveRefusal};
use ww_si::Micros;

/// How old a sample may get before the device sends it: a recording shows it soon, and a batch still holds many.
const SAMPLE_AGE_MAX: Micros<u32> = Micros::new(100_000);

/// The device refused to have a property observed.
#[derive(Debug)]
pub(crate) struct NotObserved(Option<ObserveRefusal>);

impl NotObserved {
    /// What a person reads of it; the log has the device's reason too.
    pub(crate) const WHY: &str = "the device does not let it be observed";
}

impl core::fmt::Display for NotObserved {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {:?}", Self::WHY, self.0)
    }
}

impl core::error::Error for NotObserved {}

/// Observes the property at `path` of `device` for a recording; a `batched` one sample by sample if the device can.
///
/// # Errors
///
/// What the device or the gate answers; an error of its own when the device refuses to have the property observed.
pub(crate) async fn open(device: &dyn ByPath, cx: &CallContext, path: &[u32], batched: bool) -> Result<Items, Error> {
    let Some((&index, level)) = path.split_last() else {
        return Err(Error::internal("a property's path names it"));
    };
    let samples = ObserveMode::Samples { every: Micros::new(0), max_age: SAMPLE_AGE_MAX };
    let changes = ObserveMode::OnChange { min: Micros::new(0) };
    let modes: &[ObserveMode] = if batched { &[samples, changes] } else { &[changes] };
    let mut refused = None;
    for &mode in modes {
        let asked = PathOp::Observe(vec![ObserveProperty { index, mode }]);
        let observation = device.request(cx, level, asked).await?.into_observation()?;
        if let Some(granted) = observation.granted.first() {
            let sampled = matches!(granted.mode, ObserveMode::Samples { .. });
            return Ok(Items::Observed { updates: observation.updates, sampled });
        }
        refused = observation.refused.first().map(|refused| refused.reason);
    }
    Err(Error::internal(NotObserved(refused)))
}
