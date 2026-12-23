//! The codes and the names of the message types.

use super::PdKind;

/// A message type: its code in the header, what it is, its name in the specification.
type Named = (u8, PdKind, &'static str);

/// The messages without objects.
const CONTROL: [Named; 24] = [
    (1, PdKind::GoodCrc, "GoodCRC"),
    (2, PdKind::GotoMin, "GotoMin"),
    (3, PdKind::Accept, "Accept"),
    (4, PdKind::Reject, "Reject"),
    (5, PdKind::Ping, "Ping"),
    (6, PdKind::PsRdy, "PS Ready"),
    (7, PdKind::GetSourceCap, "Get Source Capabilities"),
    (8, PdKind::GetSinkCap, "Get Sink Capabilities"),
    (9, PdKind::DrSwap, "Data Role Swap"),
    (10, PdKind::PrSwap, "Power Role Swap"),
    (11, PdKind::VconnSwap, "VCONN Swap"),
    (12, PdKind::Wait, "Wait"),
    (13, PdKind::SoftReset, "Soft Reset"),
    (14, PdKind::DataReset, "Data Reset"),
    (15, PdKind::DataResetComplete, "Data Reset Complete"),
    (16, PdKind::NotSupported, "Not Supported"),
    (17, PdKind::GetSourceCapExtended, "Get Source Capabilities Extended"),
    (18, PdKind::GetStatus, "Get Status"),
    (19, PdKind::FrSwap, "Fast Role Swap"),
    (20, PdKind::GetPpsStatus, "Get PPS Status"),
    (21, PdKind::GetCountryCodes, "Get Country Codes"),
    (22, PdKind::GetSinkCapExtended, "Get Sink Capabilities Extended"),
    (23, PdKind::GetSourceInfo, "Get Source Info"),
    (24, PdKind::GetRevision, "Get Revision"),
];

/// The messages of one to seven objects.
const DATA: [Named; 13] = [
    (1, PdKind::SourceCapabilities, "Source Capabilities"),
    (2, PdKind::Request, "Request"),
    (3, PdKind::Bist, "BIST"),
    (4, PdKind::SinkCapabilities, "Sink Capabilities"),
    (5, PdKind::BatteryStatus, "Battery Status"),
    (6, PdKind::Alert, "Alert"),
    (7, PdKind::GetCountryInfo, "Get Country Info"),
    (8, PdKind::EnterUsb, "Enter USB"),
    (9, PdKind::EprRequest, "EPR Request"),
    (10, PdKind::EprMode, "EPR Mode"),
    (11, PdKind::SourceInfo, "Source Info"),
    (12, PdKind::Revision, "Revision"),
    (15, PdKind::VendorDefined, "Vendor Defined"),
];

/// The messages of up to 260 bytes.
const EXTENDED: [Named; 19] = [
    (1, PdKind::SourceCapabilitiesExtended, "Source Capabilities Extended"),
    (2, PdKind::Status, "Status"),
    (3, PdKind::GetBatteryCap, "Get Battery Capabilities"),
    (4, PdKind::GetBatteryStatus, "Get Battery Status"),
    (5, PdKind::BatteryCapabilities, "Battery Capabilities"),
    (6, PdKind::GetManufacturerInfo, "Get Manufacturer Info"),
    (7, PdKind::ManufacturerInfo, "Manufacturer Info"),
    (8, PdKind::SecurityRequest, "Security Request"),
    (9, PdKind::SecurityResponse, "Security Response"),
    (10, PdKind::FirmwareUpdateRequest, "Firmware Update Request"),
    (11, PdKind::FirmwareUpdateResponse, "Firmware Update Response"),
    (12, PdKind::PpsStatus, "PPS Status"),
    (13, PdKind::CountryInfo, "Country Info"),
    (14, PdKind::CountryCodes, "Country Codes"),
    (15, PdKind::SinkCapabilitiesExtended, "Sink Capabilities Extended"),
    (16, PdKind::ExtendedControl, "Extended Control"),
    (17, PdKind::EprSourceCapabilities, "EPR Source Capabilities"),
    (18, PdKind::EprSinkCapabilities, "EPR Sink Capabilities"),
    (30, PdKind::VendorDefinedExtended, "Vendor Defined Extended"),
];

/// What is no message of the specification.
const OTHERS: [(PdKind, &str); 4] = [
    (PdKind::Unread, "Unreadable frame"),
    (PdKind::Reserved, "Reserved type"),
    (PdKind::HardReset, "Hard Reset"),
    (PdKind::CableReset, "Cable Reset"),
];

/// Which of the three tables of types a header points into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdClass {
    /// No objects.
    Control,
    /// One to seven objects.
    Data,
    /// An extended message, of up to 260 bytes.
    Extended,
}

impl PdClass {
    fn types(self) -> &'static [Named] {
        match self {
            Self::Control => &CONTROL,
            Self::Data => &DATA,
            Self::Extended => &EXTENDED,
        }
    }
}

impl PdKind {
    /// The type with `code` in the tables of `class`; [Reserved](Self::Reserved) for a code without a type.
    #[must_use]
    pub fn of(class: PdClass, code: u8) -> Self {
        let named = class.types().iter().find(|(known, _, _)| *known == code);
        named.map_or(Self::Reserved, |(_, kind, _)| *kind)
    }

    /// Its name, as people write it: `Source Capabilities`.
    #[must_use]
    pub fn name(self) -> &'static str {
        let messages = CONTROL.iter().chain(&DATA).chain(&EXTENDED).map(|(_, kind, name)| (*kind, *name));
        let named = messages.chain(OTHERS).find(|(kind, _)| *kind == self);
        named.map_or("Of a later version", |(_, name)| name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_means_another_type_in_each_class() {
        assert_eq!(PdKind::of(PdClass::Control, 1), PdKind::GoodCrc);
        assert_eq!(PdKind::of(PdClass::Data, 1), PdKind::SourceCapabilities);
        assert_eq!(PdKind::of(PdClass::Extended, 1), PdKind::SourceCapabilitiesExtended);
        assert_eq!(PdKind::of(PdClass::Data, 13), PdKind::Reserved);
        assert_eq!(PdKind::of(PdClass::Control, 0), PdKind::Reserved);
    }

    #[test]
    fn every_type_has_its_name() {
        assert_eq!(PdKind::PsRdy.name(), "PS Ready");
        assert_eq!(PdKind::EprSourceCapabilities.name(), "EPR Source Capabilities");
        assert_eq!(PdKind::HardReset.name(), "Hard Reset");
        assert_eq!(PdKind::Unknown(200).name(), "Of a later version");
    }
}
