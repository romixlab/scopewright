//! The API of the test hub's device: wire_weaver generates its server only outside the crate that declares it.

use ww_api::prelude::*;
use ww_si::Timed;

/// The device behind the test hub.
#[ww_api_root]
pub trait HubTestDevice {
    /// What firmware runs.
    ww_impl!(firmware: ww_firmware_info::FirmwareInfo);
    /// Its board.
    ww_impl!(board: ww_board_info::BoardInfo);
    /// The indicators, to find the device by.
    ww_impl!(indication: ww_indication::Indication);
    /// The clock that stamps the items of `level`.
    ww_impl!(clock: ww_timebase::Clock);
    /// A line's level at each change, by the device's clock.
    stream!(level: Timed<bool>);
    /// A count the device sends without a time.
    stream!(count: u32);
    /// A part that can come without its definition.
    ww_impl!(drawer: Drawer);
}

/// A device whose clock a host steers.
#[ww_api_root]
pub trait SteeredTestDevice {
    /// The clock, with its `host_sync` group.
    ww_impl!(clock: ww_timebase::Clock);
}

/// A device whose levels a program arms through `ww_arming::Arming`.
#[ww_api_root]
#[effect(actuate)]
pub trait ArmedTestDevice {
    /// Moves only while a program has it.
    ww_impl!(motor: ArmedMotor);
    /// Two axes, each with a program of its own.
    #[lifecycle(hold = required, time = "1 s")]
    ww_impl!(axis[]: ArmedAxis);
    /// Runs without a program too.
    #[lifecycle(hold = optional, time = "2 s")]
    ww_impl!(fan: ArmedFan);
}

/// A motor with a brake.
#[ww_trait]
#[lifecycle(hold = required, time = "500 ms", time_max = "2 s")]
#[effect(actuate)]
pub trait ArmedMotor {
    /// Who has the motor.
    ww_impl!(arming: ww_arming::Arming);
    /// The bridge is on.
    #[safe(false)]
    property!(rw enabled: bool);
    /// The brake is closed: a program that is done leaves the motor free to turn.
    #[safe(lost = true, closed = false, start = true)]
    property!(rw brake: bool);
}

/// One axis.
#[ww_trait]
#[effect(actuate)]
pub trait ArmedAxis {
    /// Who has the axis.
    ww_impl!(arming: ww_arming::Arming);
    /// The axis is driven.
    #[safe(false)]
    property!(rw enabled: bool);
}

/// A fan.
#[ww_trait]
#[effect(actuate)]
pub trait ArmedFan {
    /// Who has the fan.
    ww_impl!(arming: ww_arming::Arming);
    /// The fan turns.
    #[safe(true)]
    property!(rw on: bool);
}

/// A part of the device. `sw_hub_testkit::NetworkDevice::with_a_hole` sends its name alone, as firmware does whose crate
/// is not public.
#[ww_trait]
#[effect(read)]
pub trait Drawer {
    /// Whether the drawer opened or closed.
    stream!(moved: bool);
}
