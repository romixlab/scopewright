//! The sound cards a session lists beside its hub's devices (DEV-19): this PC's, or others it was given.

use crate::sound::{remembering, with_sound};
use eventfull_audio_in::AudioInput;
use std::sync::Arc;
use sw_commands::Commands;
use sw_devices::{DefaultRate, HubPort, SoundPort};

/// Puts sound cards beside a hub's devices, as [with_sound] does.
type Beside = dyn Fn(Arc<dyn HubPort>, &Commands, &DefaultRate) -> Arc<dyn HubPort> + Send + Sync;

/// The sound cards a session lists beside its hub's devices: this PC's, or those it was given, such as a test's.
#[derive(Clone)]
pub(crate) struct Cards(Arc<Beside>);

impl Default for Cards {
    /// This PC's.
    fn default() -> Self {
        Self(Arc::new(with_sound))
    }
}

impl Cards {
    /// Those of `input` in place of this PC's.
    pub(crate) fn of<I>(input: Arc<I>) -> Self
    where
        I: AudioInput<Stream: Send> + Send + Sync + 'static,
        I::Stream: Send + 'static,
    {
        Self(Arc::new(move |hub, commands, rate| {
            let port = SoundPort::new(hub, Arc::clone(&input)).with_default_rate(rate.clone());
            let port = Arc::new(remembering(port, commands));
            commands.use_voices(port.clone());
            port
        }))
    }

    /// `hub` with these cards beside its devices, as `commands` remember them; one nobody has set records at `rate`.
    pub(crate) fn beside(&self, hub: Arc<dyn HubPort>, commands: &Commands, rate: &DefaultRate) -> Arc<dyn HubPort> {
        (self.0)(hub, commands, rate)
    }
}
