//! The bit fields of the direct commands, chapter 12.2 of the manual.

use crate::map::Field;

/// A field of one bit, bit `at`.
const fn bit(at: u8, name: &'static str, description: &'static str) -> Field {
    Field {
        name,
        high: at,
        low: at,
        description,
        values: &[],
    }
}

/// The bits of Control Status.
pub(super) const CONTROL_STATUS: &[Field] = &[
    bit(2, "DEEPSLEEP", "The chip is in deep sleep."),
    bit(1, "LD_TIMEOUT", "The load detection timed out and stopped checking."),
    bit(0, "LD_ON", "The load detection pulled the LD pin up at its last measurement."),
];

/// The bits of Safety Alert A and Safety Status A.
pub(super) const SAFETY_A: &[Field] = &[
    bit(7, "SCD", "Short circuit in discharge."),
    bit(6, "OCD2", "Overcurrent in discharge, second tier."),
    bit(5, "OCD1", "Overcurrent in discharge, first tier."),
    bit(4, "OCC", "Overcurrent in charge."),
    bit(3, "COV", "A cell above its highest voltage."),
    bit(2, "CUV", "A cell below its lowest voltage."),
];

/// The bits of Safety Alert B and Safety Status B.
pub(super) const SAFETY_B: &[Field] = &[
    bit(7, "OTF", "FETs too hot."),
    bit(6, "OTINT", "The chip itself too hot."),
    bit(5, "OTD", "Too hot to discharge."),
    bit(4, "OTC", "Too hot to charge."),
    bit(2, "UTINT", "The chip itself too cold."),
    bit(1, "UTD", "Too cold to discharge."),
    bit(0, "UTC", "Too cold to charge."),
];

/// The bits of Safety Alert C.
pub(super) const SAFETY_ALERT_C: &[Field] = &[
    bit(7, "OCD3", "Overcurrent in discharge, third tier."),
    bit(6, "SCDL", "Latch of the short circuit in discharge."),
    bit(5, "OCDL", "Latch of the overcurrent in discharge."),
    bit(4, "COVL", "Latch of the cell overvoltage."),
    bit(3, "PTOS", "The precharge timeout is suspended."),
];

/// The bits of Safety Status C.
pub(super) const SAFETY_STATUS_C: &[Field] = &[
    bit(7, "OCD3", "Overcurrent in discharge, third tier."),
    bit(6, "SCDL", "Latch of the short circuit in discharge."),
    bit(5, "OCDL", "Latch of the overcurrent in discharge."),
    bit(4, "COVL", "Latch of the cell overvoltage."),
    bit(2, "PTO", "The precharge took too long."),
    bit(1, "HWDF", "The host was silent for too long."),
];

/// The bits of PF Alert A and PF Status A.
pub(super) const PF_A: &[Field] = &[
    bit(7, "CUDEP", "Copper deposition in a cell."),
    bit(6, "SOTF", "FETs far too hot."),
    bit(4, "SOT", "Cells far too hot."),
    bit(3, "SOCD", "Far too much current in discharge."),
    bit(2, "SOCC", "Far too much current in charge."),
    bit(1, "SOV", "A cell far above its highest voltage."),
    bit(0, "SUV", "A cell far below its lowest voltage."),
];

/// The bits of PF Alert B and PF Status B.
pub(super) const PF_B: &[Field] = &[
    bit(7, "SCDL", "Latch of the short circuit in discharge."),
    bit(4, "VIMA", "Cell voltages differ too much under load."),
    bit(3, "VIMR", "Cell voltages differ too much at rest."),
    bit(2, "2LVL", "The second protector tripped."),
    bit(1, "DFETF", "The discharge FET does not switch off."),
    bit(0, "CFETF", "The charge FET does not switch off."),
];

/// The bits of PF Alert C.
pub(super) const PF_ALERT_C: &[Field] = &[
    bit(6, "HWMX", "The multiplexer of the protections."),
    bit(5, "VSSF", "The measurement of VSS."),
    bit(4, "VREF", "The internal voltage reference."),
    bit(3, "LFOF", "The internal low-frequency oscillator."),
];

/// The bits of PF Status C.
pub(super) const PF_STATUS_C: &[Field] = &[
    bit(7, "CMDF", "A command forced the failure."),
    bit(6, "HWMX", "The multiplexer of the protections."),
    bit(5, "VSSF", "The measurement of VSS."),
    bit(4, "VREF", "The internal voltage reference."),
    bit(3, "LFOF", "The internal low-frequency oscillator."),
    bit(2, "IRMF", "The instruction ROM."),
    bit(1, "DRMF", "The data ROM."),
    bit(0, "OTPF", "The OTP memory."),
];

/// The bits of PF Alert D and PF Status D.
pub(super) const PF_D: &[Field] = &[
    bit(0, "TOSF", "The stack voltage is not the sum of the cells."),
];

/// The bits of Battery Status.
pub(super) const BATTERY_STATUS: &[Field] = &[
    bit(15, "SLEEP", "The chip is in sleep mode."),
    bit(13, "SD_CMD", "A shutdown is pending, by command or by the RST_SHUT pin."),
    bit(12, "PF", "An enabled permanent failure tripped."),
    bit(11, "SS", "An enabled protection tripped."),
    bit(10, "FUSE", "The FUSE pin, as last seen."),
    Field {
        name: "SEC",
        high: 9,
        low: 8,
        description: "How far the chip is locked.",
        values: &["not initialized", "FULLACCESS", "UNSEALED", "SEALED"],
    },
    bit(7, "OTPB", "Voltage or temperature do not allow writing the OTP."),
    bit(6, "OTPW", "Data waits to be written to the OTP."),
    bit(5, "COW_CHK", "A check for open cell wires runs."),
    bit(4, "WD", "The internal watchdog caused the last reset."),
    bit(3, "POR", "The chip fully reset since CONFIG_UPDATE was last left: its settings are the defaults."),
    bit(2, "SLEEP_EN", "Sleep mode is allowed."),
    bit(1, "PCHG_MODE", "Precharge: the PCHG FET is on instead of the CHG FET."),
    bit(0, "CFGUPDATE", "CONFIG_UPDATE mode: only now may settings change."),
];

/// The bits of Alarm Status, Alarm Raw Status and Alarm Enable.
pub(super) const ALARM: &[Field] = &[
    bit(15, "SSBC", "A bit is set in Safety Status B or C."),
    bit(14, "SSA", "A bit is set in Safety Status A."),
    bit(13, "PF", "An enabled permanent failure tripped."),
    bit(12, "MSK_SFALERT", "A safety alert that the SF Alert Masks let through."),
    bit(11, "MSK_PFALERT", "A permanent failure alert that the PF Alert Masks let through."),
    bit(10, "INITSTART", "The chip started up."),
    bit(9, "INITCOMP", "The chip finished its first measurement scan after the start."),
    bit(7, "FULLSCAN", "A full voltage scan is complete: cells, pins and thermistors."),
    bit(6, "XCHG", "The CHG FET is off."),
    bit(5, "XDSG", "The DSG FET is off."),
    bit(4, "SHUTV", "The stack voltage is below the shutdown voltage."),
    bit(3, "FUSE", "The FUSE pin is driven, by the chip or by the second protector."),
    bit(2, "CB", "Cells are being balanced."),
    bit(1, "ADSCAN", "A voltage scan of the cells is complete."),
    bit(0, "WAKE", "The chip woke from sleep mode."),
];

/// The bits of FET Status.
pub(super) const FET_STATUS: &[Field] = &[
    bit(6, "ALRT_PIN", "The ALERT pin."),
    bit(5, "DDSG_PIN", "The DDSG pin."),
    bit(4, "DCHG_PIN", "The DCHG pin."),
    bit(3, "PDSG_FET", "The predischarge FET."),
    bit(2, "DSG_FET", "The discharge FET."),
    bit(1, "PCHG_FET", "The precharge FET."),
    bit(0, "CHG_FET", "The charge FET."),
];
