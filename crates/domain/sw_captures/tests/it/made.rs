//! Files as the public descriptions of their formats have them, written here byte by byte.

use flate2::Crc;

/// How a part of a ZIP file is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// Not at all.
    Stored,
    /// By deflate, in a block that holds the bytes as they are, so that no library decides the bytes.
    Deflated,
}

/// A part of a ZIP file.
pub struct Part<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
    pub packing: Packing,
}

/// A part that is not packed.
pub fn stored<'a>(name: &'a str, bytes: &'a [u8]) -> Part<'a> {
    Part { name, bytes, packing: Packing::Stored }
}

/// A part that is packed.
pub fn deflated<'a>(name: &'a str, bytes: &'a [u8]) -> Part<'a> {
    Part { name, bytes, packing: Packing::Deflated }
}

/// The bytes of `part` as they lie in the file, and their method.
fn packed(part: &Part<'_>) -> (Vec<u8>, u16) {
    match part.packing {
        Packing::Stored => (part.bytes.to_vec(), 0),
        Packing::Deflated => {
            let len = u16::try_from(part.bytes.len()).expect("one block of deflate");
            let head = [&[1][..], &len.to_le_bytes(), &(!len).to_le_bytes()].concat();
            ([&head, part.bytes].concat(), 8)
        }
    }
}

/// A ZIP file of `parts`.
pub fn zip(parts: &[Part<'_>]) -> Vec<u8> {
    let (mut file, mut directory) = (Vec::new(), Vec::new());
    for part in parts {
        let (bytes, method) = packed(part);
        let mut sum = Crc::new();
        sum.update(part.bytes);
        let len = |bytes: &[u8]| u32::try_from(bytes.len()).expect("a small part").to_le_bytes();
        // the version, the flags, the method, the time, the checksum and the lengths, the same in both places
        let about = [
            &20_u16.to_le_bytes()[..],
            &0_u16.to_le_bytes(),
            &method.to_le_bytes(),
            &[0; 4],
            &sum.sum().to_le_bytes(),
            &len(&bytes),
            &len(part.bytes),
            &u16::try_from(part.name.len()).expect("a short name").to_le_bytes(),
            &[0; 2],
        ]
        .concat();
        let at = len(&file);
        directory.extend(
            [
                b"PK\x01\x02",
                &20_u16.to_le_bytes()[..],
                &about,
                &[0; 10],
                &at,
                part.name.as_bytes(),
            ]
            .concat(),
        );
        file.extend([b"PK\x03\x04", &about[..], part.name.as_bytes(), &bytes].concat());
    }
    let count = u16::try_from(parts.len()).expect("a few parts").to_le_bytes();
    let [len, at] = [directory.len(), file.len()].map(|bytes| u32::try_from(bytes).expect("a small file").to_le_bytes());
    let end = [b"PK\x05\x06", &[0; 4][..], &count, &count, &len, &at, &[0; 2]].concat();
    [file, directory, end].concat()
}

/// Two digital channels of four, and an analog one.
pub const METADATA: &str = "[global]\nsigrok version=0.5.2\n\n[device 1]\ncapturefile=logic-1\ntotal probes=4\nsamplerate=1 MHz\n\
total analog=1\nprobe2=SDA\nprobe4=SCL\nanalog5=VCC\nunitsize=1\n";
/// The digital samples of a session file, in two chunks.
pub const LOGIC: [&[u8]; 2] = [&[0b0010, 0b1000, 0b1010], &[0b0000, 0b0101]];

/// The analog samples of a session file, in volts.
pub fn volts() -> Vec<u8> {
    [3.25_f32, 3.5, 0.0, -1.5, 5.0].iter().flat_map(|volts| volts.to_le_bytes()).collect()
}

/// A whole session file of sigrok.
pub fn session() -> Vec<u8> {
    let volts = volts();
    zip(&[
        stored("version", b"2"),
        deflated("metadata", METADATA.as_bytes()),
        deflated("logic-1-1", LOGIC[0]),
        stored("logic-1-2", LOGIC[1]),
        deflated("analog-1-5-1", &volts),
    ])
}

/// What a binary export begins with: its version, and 0 for digital or 1 for analog.
fn head(version: i32, kind: i32) -> Vec<u8> {
    [&b"<SALEAE>"[..], &version.to_le_bytes(), &kind.to_le_bytes()].concat()
}

/// The digital export of version 0: the first level, the begin and the end, and the time of each change.
pub fn digital(first: u32, (begin, end): (f64, f64), changes: &[f64]) -> Vec<u8> {
    let count = changes.len() as u64;
    let changes: Vec<u8> = changes.iter().flat_map(|at| at.to_le_bytes()).collect();
    [
        &head(0, 0)[..],
        &first.to_le_bytes(),
        &begin.to_le_bytes(),
        &end.to_le_bytes(),
        &count.to_le_bytes(),
        &changes,
    ]
    .concat()
}

/// A run of a digital export of version 1: the first level, the rate, the begin and the end, and the time of each change.
pub type DigitalRun<'a> = (u32, f64, (f64, f64), &'a [f64]);

/// The digital export of version 1.
pub fn digital_runs(runs: &[DigitalRun<'_>]) -> Vec<u8> {
    let mut file = [&head(1, 0)[..], &(runs.len() as u64).to_le_bytes()].concat();
    for (first, rate, (begin, end), changes) in runs {
        file.extend(first.to_le_bytes());
        [rate, begin, end].iter().for_each(|number| file.extend(number.to_le_bytes()));
        file.extend((changes.len() as u64).to_le_bytes());
        changes.iter().for_each(|at| file.extend(at.to_le_bytes()));
    }
    file
}

/// The analog export of version 0: the begin, the rate of the device, the samples that one stands for, and the volts.
pub fn analog(begin: f64, rate: u64, every: u64, volts: &[f32]) -> Vec<u8> {
    let count = volts.len() as u64;
    let volts: Vec<u8> = volts.iter().flat_map(|volts| volts.to_le_bytes()).collect();
    [
        &head(0, 1)[..],
        &begin.to_le_bytes(),
        &rate.to_le_bytes(),
        &every.to_le_bytes(),
        &count.to_le_bytes(),
        &volts,
    ]
    .concat()
}

/// The analog export of version 1 with the samples of `runs`, each of which begins at its time, at 1 MHz.
pub fn analog_runs(runs: &[(f64, &[f32])]) -> Vec<u8> {
    let mut file = [&head(1, 1)[..], &(runs.len() as u64).to_le_bytes()].concat();
    for (begin, volts) in runs {
        let trigger = 0.0_f64;
        [*begin, trigger, 1e6].iter().for_each(|number| file.extend(number.to_le_bytes()));
        file.extend(1_u64.to_le_bytes());
        file.extend((volts.len() as u64).to_le_bytes());
        volts.iter().for_each(|volts| file.extend(volts.to_le_bytes()));
    }
    file
}

/// The digital export as CSV: a row for each change, and one for the end.
pub const DIGITAL_CSV: &str = "Time [s],SDA,SCL\r\n-0.000002000,1,1\r\n-0.000001000,0,1\r\n0.000000500,0,0\r\n0.000001000,0,0\r\n";
/// The analog export as CSV, with the column of the trigger.
pub const ANALOG_CSV: &str = "Trigger [s],Time [s],VCC,VIO\n0,0.000000,3.3,1.8\n0,0.001000,3.2,1.7\n0,0.002000,3.1,1.6\n";
