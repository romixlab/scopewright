//! The registers that are read on a timer (I2C-6).

use core::task::Waker;
use std::sync::{Arc, Mutex};
use sw_actors::ProjectKey;
use sw_api_types::SourceRefOwned;
use sw_devices::{DeviceStream, Feed};
use sw_i2c::watch::{LaneUnit, TimedRegister};
use sw_session_api::{SessionError, WATCHES_MAX};
use sw_session_host::calls::{too_many, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::call::CallError;
use ww_si::Millis;

/// The registers that are read on a timer.
#[derive(Default)]
pub(crate) struct Registers {
    pub(crate) timers: Arc<Mutex<Timers>>,
}

#[derive(Default)]
pub(crate) struct Timers {
    /// The number of the next timer.
    next: u64,
    pub(crate) all: Vec<Timer>,
}

/// A register read on a timer.
pub(crate) struct Timer {
    /// Its number, never given twice.
    pub(crate) id: u64,
    pub(crate) project: ProjectKey,
    /// What it is recorded as.
    pub(crate) source: SourceRefOwned,
    /// The path of its bus on the device.
    pub(crate) bus: String,
    /// The path of the method that reads it.
    pub(crate) method: Vec<u32>,
    pub(crate) form: TimedRegister,
    pub(crate) every: Millis<u32>,
    /// Whether its recording has not begun yet.
    pub(crate) is_starting: bool,
    /// Who waits for its next read, to be told of another time.
    pub(crate) waits: Option<Waker>,
}

impl Timer {
    pub(crate) fn role(&self) -> &str {
        self.source.role.0.as_str()
    }

    /// The number of its lane among those of its device.
    fn number(&self) -> u32 {
        self.form.lane_number(&self.bus)
    }

    pub(crate) fn stream(&self) -> DeviceStream {
        DeviceStream {
            name: self.source.path.as_str().to_owned(),
            path: vec![sw_adc::tracks::CHANNEL, self.number(), property(self.form.unit())],
            keys: Vec::new(),
            feed: Feed::Property { batched: false },
            series: true,
            blocked: None,
            arguments: Vec::new(),
        }
    }
}

/// The property of [sw_adc::tracks::ChannelApi] whose values are in `unit`.
pub(crate) fn property(unit: LaneUnit) -> u32 {
    use sw_adc::tracks::Measured;
    let measured = match unit {
        LaneUnit::Volt => Measured::Voltage,
        LaneUnit::Ampere => Measured::Current,
        LaneUnit::Kelvin => Measured::Temperature,
        LaneUnit::Plain => Measured::Ratio,
    };
    measured.property()
}

impl Timers {
    pub(crate) fn at(&self, role: &str, number: u32) -> Option<&Timer> {
        self.all.iter().find(|timer| timer.role() == role && timer.number() == number)
    }

    /// Takes out the timers `ended` names; whoever waits for their next read looks again.
    pub(crate) fn remove(&mut self, ended: impl Fn(&Timer) -> bool) {
        for timer in self.all.extract_if(.., |timer| ended(timer)) {
            if let Some(waker) = timer.waits {
                waker.wake();
            }
        }
    }

    /// Sets the time of the timer that `new` asks for once more; `false` when there is none.
    ///
    /// # Errors
    ///
    /// When another project reads the register.
    pub(crate) fn change(&mut self, new: &Timer) -> Result<bool, CallError<SessionError>> {
        let Some(timer) = self.all.iter_mut().find(|timer| timer.source == new.source) else {
            return Ok(false);
        };
        if timer.project != new.project {
            return Err(wrong_state("another project reads this register on a timer"));
        }
        timer.every = new.every;
        if let Some(waker) = timer.waits.take() {
            waker.wake();
        }
        Ok(true)
    }

    /// Adds `new`; its number.
    ///
    /// # Errors
    ///
    /// When its bus has [WATCHES_MAX] timers, or the register is read under another name.
    pub(crate) fn add(&mut self, new: Timer) -> Result<u64, CallError<SessionError>> {
        if self.at(new.role(), new.number()).is_some() {
            return Err(wrong_state("this register is read on a timer under another name"));
        }
        let of_bus = self.all.iter().filter(|timer| timer.role() == new.role() && timer.bus == new.bus);
        if of_bus.count() >= WATCHES_MAX {
            return Err(too_many(WATCHES_MAX));
        }
        let id = self.next;
        self.next += 1;
        self.all.push(Timer { id, ..new });
        Ok(id)
    }
}

/// A timer whose recording is being started: it goes again unless [Self::began] keeps it.
pub(crate) struct Starting {
    pub(crate) timers: Arc<Mutex<Timers>>,
    pub(crate) id: u64,
}

impl Starting {
    /// Keeps the timer, as its recording began; `false` when it was stopped meanwhile.
    pub(crate) fn began(&self) -> bool {
        let mut timers = locked(&self.timers);
        let timer = timers.all.iter_mut().find(|timer| timer.id == self.id);
        timer.map(|timer| timer.is_starting = false).is_some()
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        locked(&self.timers).remove(|timer| timer.id == self.id && timer.is_starting);
    }
}
