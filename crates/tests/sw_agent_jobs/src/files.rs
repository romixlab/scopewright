//! The files a job finds in its folder: a DBC file, a network capture and a sound, all made here.

use crate::Failed;
use exact_units::prefix::One;
use exact_units::units::{Packet, Per, Sample, Second};
use exact_units::{Count, Fixed};
use std::path::Path;
use sw_sound_testkit::Clip;

/// Clicks in the sound.
pub const CLICKS: u32 = 12;
/// Packets of the capture that go to or come from port 53.
pub const PORT_PACKETS: Count<Packet, u32> = Count::new(6);
/// Packets of the capture.
const PACKETS: Count<Packet, u32> = Count::new(20);
/// How often the sound is sampled.
const RATE: Fixed<Per<Sample, Second>, One, u32> = Fixed::new(8_000);
/// The length of the sound, four seconds.
const SAMPLES: Count<Sample, u32> = Count::new(32_000);
/// The signals of the message 0x100.
const DBC: &str = "VERSION \"\"\nBU_: Ecu Dash\nBO_ 256 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (0.25,0) [0|16000] \"rpm\" Dash\n \
                   SG_ Coolant : 16|8@1+ (1,-40) [-40|215] \"degC\" Dash\n";

/// Writes the three files into `folder`.
///
/// # Errors
///
/// When a file cannot be written.
pub fn write(folder: &Path) -> Result<(), Failed> {
    let written = |name: &str| Failed::at(format!("{name} could not be written"));
    std::fs::write(folder.join("engine.dbc"), DBC).map_err(written("engine.dbc"))?;
    std::fs::write(folder.join("network.pcap"), capture()).map_err(written("network.pcap"))?;
    let clip = Clip { rate: RATE.get(), bytes: 2 };
    clip.wav(&folder.join("clicks.wav"), &sound()).map_err(written("clicks.wav"))
}

/// [SAMPLES] of a quiet hum with [CLICKS] clicks of 1 ms, unevenly spaced so that no count of a grid finds them.
fn sound() -> Vec<i64> {
    let clicks: Vec<u32> = (0..CLICKS).map(|nth| 1_200 + nth * 2_400 + nth % 3 * 480).collect();
    (0..SAMPLES.get())
        .map(|at| {
            let is_loud = clicks.iter().any(|start| (*start..start + 8).contains(&at));
            let height = if is_loud { 0x4000 } else { 0x20 };
            if at % 16 < 8 { height } else { -height }
        })
        .collect()
}

/// A pcap file of [PACKETS] UDP packets, [PORT_PACKETS] of them with port 53.
fn capture() -> Vec<u8> {
    let mut file = b"\xD4\xC3\xB2\xA1\x02\0\x04\0\0\0\0\0\0\0\0\0\xFF\xFF\0\0\x01\0\0\0".to_vec();
    for nth in 0..PACKETS.get() {
        let is_wanted = nth % 3 == 1 && nth / 3 < PORT_PACKETS.get();
        let port: u16 = if is_wanted { 53 } else { 5_000 };
        let frame = packet(port);
        let length = u32::try_from(frame.len()).unwrap_or(u32::MAX).to_le_bytes();
        file.extend(1_700_000_000_u32.to_le_bytes());
        file.extend((nth * 10_000).to_le_bytes());
        file.extend(length);
        file.extend(length);
        file.extend(frame);
    }
    file
}

/// An Ethernet frame with four bytes over UDP to `port`.
fn packet(port: u16) -> Vec<u8> {
    let ethernet = b"\x02\0\0\0\0\x01\x02\0\0\0\0\x02\x08\0";
    let ip = b"\x45\0\0\x20\0\0\0\0\x40\x11\0\0\xC0\0\x02\x01\xC0\0\x02\x35";
    let mut frame = [ethernet.as_slice(), ip, b"\xC0\0"].concat();
    frame.extend(port.to_be_bytes());
    frame.extend(b"\0\x0C\0\0ping");
    frame
}

#[cfg(test)]
mod tests {
    use super::{CLICKS, PORT_PACKETS, capture, sound};

    #[test]
    fn the_files_hold_what_the_jobs_ask_for() {
        let sound = sound();
        let starts = (1..sound.len()).filter(|at| sound[*at].abs() > 0x20 && sound[*at - 1].abs() == 0x20).count();
        assert_eq!(starts, usize::try_from(CLICKS).unwrap());
        let capture = capture();
        let wanted = capture.windows(4).filter(|bytes| *bytes == b"\xC0\0\0\x35").count();
        // the last two bytes of the address and the length of UDP make no such run
        assert_eq!(wanted, usize::try_from(PORT_PACKETS.get()).unwrap());
    }
}
