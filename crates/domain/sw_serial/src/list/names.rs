//! What Windows and macOS say of a serial port in names.

/// The interface number in a Windows id of a part of a USB device, `USB\VID_0403&PID_6010&MI_01\...`.
#[cfg(any(windows, test))]
pub(super) fn interface_in(id: &str) -> Option<u8> {
    let at = id.to_ascii_uppercase().find("&MI_")? + "&MI_".len();
    u8::from_str_radix(id.get(at..at + 2)?, 16).ok()
}

/// The channel, counted from 0, of the port `id` of FTDI's own bus, `VID_0403+PID_6010+A1B2C3B`, whose adapter has
/// `serial`: the driver adds A, B, C or D to it.
#[cfg(any(windows, test))]
pub(super) fn ftdi_channel(id: &str, (vid, pid): (u16, u16), serial: &str) -> Option<u8> {
    let ids = format!("VID_{vid:04X}+PID_{pid:04X}+");
    let rest = id.to_ascii_uppercase().strip_prefix(&ids)?.strip_prefix(&serial.to_ascii_uppercase())?.to_owned();
    match rest.as_bytes() {
        [] => Some(0),
        [channel @ b'A'..=b'D'] => Some(channel - b'A'),
        _ => None,
    }
}

/// What is left of the macOS name `cu.usbserial-A1B20` behind the serial number or the place of its USB device, for the
/// device whose serial number is `serial` and which sits at `location`: "0" there. `None` when it is not that device's.
#[cfg(any(target_os = "macos", test))]
pub(super) fn mac_part<'n>(name: &'n str, serial: Option<&str>, location: u32) -> Option<&'n str> {
    let own = ["cu.usbserial-", "cu.usbmodem", "cu.wchusbserial", "cu.SLAB_USBtoUART"]
        .iter()
        .find_map(|kind| name.strip_prefix(kind))?;
    // macOS leaves the zeros at the end of a place out: 0x01420000 is 142
    let place = format!("{location:x}");
    let place = place.trim_end_matches('0');
    let by_serial = serial.filter(|serial| !serial.is_empty()).and_then(|serial| own.strip_prefix(serial));
    by_serial.or_else(|| own.strip_prefix(place).filter(|_| !place.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_ids_name_the_part_of_an_adapter() {
        assert_eq!(interface_in(r"USB\VID_1366&PID_0105&MI_02\7&2A"), Some(2));
        assert_eq!(interface_in(r"USB\VID_1366&PID_0105\0001"), None);
        assert_eq!(ftdi_channel("VID_0403+PID_6010+A1B2C3B", (0x0403, 0x6010), "A1B2C3"), Some(1));
        assert_eq!(ftdi_channel("VID_0403+PID_6001+a1b2c3A", (0x0403, 0x6001), "A1B2C3"), Some(0));
        assert_eq!(ftdi_channel("VID_0403+PID_6001+A1B2C3XA", (0x0403, 0x6001), "A1B2C3"), None, "another adapter");
    }

    #[test]
    fn a_mac_names_a_port_by_serial_number_or_by_place() {
        assert_eq!(mac_part("cu.usbserial-A1B20", Some("A1B2"), 0x0142_0000), Some("0"));
        assert_eq!(mac_part("cu.usbmodem1421", None, 0x0142_0000), Some("1"));
        assert_eq!(mac_part("cu.usbmodem1421", Some("77"), 0x0143_0000), None);
        assert_eq!(mac_part("cu.Bluetooth-Incoming-Port", Some("A1"), 0x0142_0000), None);
    }
}
