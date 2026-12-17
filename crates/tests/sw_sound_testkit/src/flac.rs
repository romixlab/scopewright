//! A FLAC writer for test clips: a STREAMINFO block, then frames of a fixed block size whose one subframe stores its
//! samples verbatim. No compression and no MD5 of the samples, which a reader then does not check.

use crate::Clip;

/// Samples a frame: the last one holds the rest.
const BLOCK: usize = 4096;
/// The polynomial of a frame header's CRC-8.
const CRC8_POLY: u8 = 0x07;
/// The polynomial of a frame's CRC-16.
const CRC16_POLY: u16 = 0x8005;

/// The bytes of a FLAC file of `values` as `clip` says: mono, its rate and its width.
pub(crate) fn encode(clip: Clip, values: &[i64]) -> Vec<u8> {
    let width = usize::from(clip.bytes);
    let size_code = match width {
        1 => 0b001,
        2 => 0b100,
        3 => 0b110,
        _ => panic!("a FLAC clip is 1, 2 or 3 bytes wide, not {width}"),
    };
    assert!(clip.rate < 1 << 20, "a FLAC rate fits 20 bits");
    let total = u64::try_from(values.len()).expect("a test clip's length fits u64");
    assert!(total < 1 << 36, "a FLAC clip holds fewer than 2^36 samples");
    let mut out = b"fLaC".to_vec();
    // The last metadata block, STREAMINFO, 34 bytes.
    out.extend_from_slice(&[0x80, 0, 0, 34]);
    let block = u16::try_from(BLOCK).expect("a block fits u16");
    out.extend_from_slice(&block.to_be_bytes());
    out.extend_from_slice(&block.to_be_bytes());
    // Frame sizes not known.
    out.extend_from_slice(&[0; 6]);
    let bits = u64::from(clip.bytes) * 8;
    let packed = (u64::from(clip.rate) << 44) | ((bits - 1) << 36) | total;
    out.extend_from_slice(&packed.to_be_bytes());
    // No MD5.
    out.extend_from_slice(&[0; 16]);
    for (number, samples) in values.chunks(BLOCK).enumerate() {
        frame(&mut out, (number, size_code, width), samples);
    }
    out
}

/// Appends frame `number` of `samples`, each `width` bytes wide, of sample size code `size_code`.
fn frame(out: &mut Vec<u8>, (number, size_code, width): (usize, u8, usize), samples: &[i64]) {
    let start = out.len();
    // Sync, fixed blocks; a 16-bit block size at the header's end, the rate of STREAMINFO.
    out.extend_from_slice(&[0xFF, 0xF8, 0b0111_0000, size_code << 1]);
    utf8(out, u64::try_from(number).expect("a frame number fits u64"));
    let last = u16::try_from(samples.len() - 1).expect("a block fits u16");
    out.extend_from_slice(&last.to_be_bytes());
    let header = crc8(out.get(start..).expect("the header was written"));
    out.push(header);
    // A verbatim subframe, no wasted bits.
    out.push(0b0000_0010);
    for sample in samples {
        let bytes = sample.to_be_bytes();
        out.extend_from_slice(bytes.get(8 - width..).expect("at most 3 of 8 bytes"));
    }
    let crc = crc16(out.get(start..).expect("the frame was written"));
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Appends `n` as FLAC codes a frame number: UTF-8, extended to 36 bits.
fn utf8(out: &mut Vec<u8>, n: u64) {
    let Some(tail) = [0x80_u64, 0x800, 0x1_0000, 0x20_0000, 0x400_0000, 0x8000_0000].iter().position(|limit| n < *limit) else {
        return code(out, n, 6);
    };
    code(out, n, tail);
}

/// Appends `n` as a lead byte and `tail` continuation bytes of 6 bits each.
fn code(out: &mut Vec<u8>, n: u64, tail: usize) {
    if tail == 0 {
        out.push(u8::try_from(n).expect("under 0x80"));
        return;
    }
    let shift = u32::try_from(6 * tail).expect("at most 36");
    let marks = u8::try_from((0xFF00_u32 >> (tail + 1)) & 0xFF).expect("a byte");
    out.push(marks | u8::try_from(n >> shift).expect("the rest fits the lead byte"));
    for k in (0..tail).rev() {
        let six = (n >> (6 * k)) & 0x3F;
        out.push(0x80 | u8::try_from(six).expect("6 bits"));
    }
}

/// The CRC-8 of a frame header.
fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |mut crc, byte| {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 == 0 { crc << 1 } else { (crc << 1) ^ CRC8_POLY };
        }
        crc
    })
}

/// The CRC-16 of a frame.
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |mut crc, byte| {
        crc ^= u16::from(*byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 == 0 { crc << 1 } else { (crc << 1) ^ CRC16_POLY };
        }
        crc
    })
}

#[cfg(test)]
mod tests {
    use super::utf8;

    #[test]
    fn a_frame_number_is_coded_as_utf8() {
        for (n, want) in [
            (0x41, &[0x41][..]),
            (0x7FF, &[0xDF, 0xBF]),
            (0x800, &[0xE0, 0xA0, 0x80]),
            (0x1_0000, &[0xF0, 0x90, 0x80, 0x80]),
        ] {
            let mut out = Vec::new();
            utf8(&mut out, n);
            assert_eq!(out, want, "{n:#x}");
        }
    }
}
