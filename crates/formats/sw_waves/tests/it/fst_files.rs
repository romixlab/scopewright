//! A small writer of FST files, and files made with it. What is packed is packed without making it shorter, so the files are
//! the same with every version of a packer.

use crate::ghw_files::varint;

/// How the changes of a block are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    None,
    Zlib,
    Lz4,
    FastLz,
}

/// The kinds of blocks that say the same in other ways: the changes with the places of the signals in an older and in the
/// newest table, and the names packed by gzip, LZ4, and LZ4 twice.
pub const CHANGES_ALIASED: u8 = 5;
pub const CHANGES_SIGNED: u8 = 8;
pub const NAMES_GZIP: u8 = 4;
pub const NAMES_LZ4: u8 = 6;
pub const NAMES_LZ4_TWICE: u8 = 7;
const HEADER: u8 = 0;
const WIDTHS: u8 = 3;
const WHOLE: u8 = 254;
/// The kinds of signals that the files here have.
pub const EVENT: u8 = 0;
pub const REAL: u8 = 3;
pub const REG: u8 = 5;
pub const WIRE: u8 = 16;
pub const STRING: u8 = 21;
/// The width of a text.
pub const ANY: u32 = u32::MAX;

/// The changes of a signal in a block.
#[derive(Debug, Clone)]
pub enum Wave {
    None,
    Own(Vec<u8>),
    /// Those of the signal at this place.
    Same(u8),
}

/// A block of this `kind`.
pub fn block(kind: u8, data: &[u8]) -> Vec<u8> {
    [&[kind][..], &(data.len() as u64 + 8).to_be_bytes(), data].concat()
}

/// A header that counts times in ten to the power of `exponent` seconds and calls the time `zero` zero.
pub fn header(exponent: i8, zero: i64, is_big: bool) -> Vec<u8> {
    let mut data = vec![0; 321];
    let number = core::f64::consts::E;
    data[16..24].copy_from_slice(&if is_big { number.to_be_bytes() } else { number.to_le_bytes() });
    data[64] = exponent.cast_unsigned();
    data[313..].copy_from_slice(&zero.to_be_bytes());
    block(HEADER, &data)
}

/// The widths of the signals.
pub fn widths(widths: &[u32]) -> Vec<u8> {
    let bytes: Vec<u8> = widths.iter().flat_map(|width| varint(u64::from(*width))).collect();
    let counts = [(bytes.len() as u64).to_be_bytes(), (widths.len() as u64).to_be_bytes()].concat();
    block(WIDTHS, &[&counts[..], &zlib(&bytes)].concat())
}

/// The scopes and signals `entries` in a block of this `kind`.
pub fn names(kind: u8, entries: &[u8]) -> Vec<u8> {
    let packed = match kind {
        NAMES_GZIP => gzip(entries),
        NAMES_LZ4 => lz4(entries),
        _ => [varint(lz4(entries).len() as u64), lz4(&lz4(entries))].concat(),
    };
    block(kind, &[&(entries.len() as u64).to_be_bytes()[..], &packed].concat())
}

/// The entry of a scope.
pub fn scope(name: &str) -> Vec<u8> {
    [&[254, 0][..], name.as_bytes(), &[0, 0]].concat()
}

/// The entry of a signal with a width of its own, or the one that the signal with the number `other` has.
pub fn signal(kind: u8, name: &str, other: u8) -> Vec<u8> {
    [&[kind, 0][..], name.as_bytes(), &[0, 1, other]].concat()
}

/// A block of changes: its start with the `first` values there, its `times`, and the changes of each signal.
pub fn changes((kind, pack): (u8, Pack), (start, first): (u64, &[u8]), times: &[u64], waves: &[Wave]) -> Vec<u8> {
    let end = times.last().copied().unwrap_or(start);
    let mut data = [start.to_be_bytes(), end.to_be_bytes(), [0; 8]].concat();
    let length = varint(first.len() as u64);
    let signals = varint(waves.len() as u64);
    data.extend([&length[..], &length, &signals, first, &signals].concat());
    let (bytes, places) = packed(kind, pack, waves);
    data.extend(bytes);
    data.extend([&places[..], &(places.len() as u64).to_be_bytes()].concat());
    let steps = times.iter().scan(0, |last, time| Some(varint(time - core::mem::replace(last, *time))));
    let steps: Vec<u8> = steps.flatten().collect();
    let sizes = [steps.len(), zlib(&steps).len(), times.len()].map(|size| (size as u64).to_be_bytes());
    data.extend([&zlib(&steps)[..], &sizes.concat()].concat());
    block(kind, &data)
}

/// The changes of all signals behind the letter of their `pack`, and the table of their places for a block of this `kind`.
fn packed(kind: u8, pack: Pack, waves: &[Wave]) -> (Vec<u8>, Vec<u8>) {
    let mut bytes = vec![match pack {
        Pack::Lz4 => b'4',
        Pack::FastLz => b'F',
        Pack::None | Pack::Zlib => b'Z',
    }];
    let (mut places, mut last) = (Vec::new(), 0);
    for wave in waves {
        match wave {
            // one without changes
            Wave::None => places.push(2),
            Wave::Same(other) if kind == CHANGES_SIGNED => {
                places.push((-2 * i8::try_from(*other).expect("few") - 1).cast_unsigned() & 0x7f)
            }
            Wave::Same(other) => places.extend([0, other + 1]),
            Wave::Own(wave) => {
                let more = (bytes.len() - last) as u64 * 2 + 1;
                // a number with a sign needs a byte more where its highest bit is one
                let more = varint(more);
                let is_low = more.last().is_some_and(|byte| byte & 0x40 == 0);
                if kind != CHANGES_SIGNED || is_low {
                    places.extend(more);
                } else {
                    let (last, others) = more.split_last().expect("it has a byte");
                    places.extend([others, &[last | 0x80, 0]].concat());
                }
                last = bytes.len();
                let length = if pack == Pack::None { 0 } else { wave.len() };
                bytes.extend(varint(length as u64));
                bytes.extend(match pack {
                    Pack::None => wave.clone(),
                    Pack::Zlib => zlib(wave),
                    Pack::Lz4 => lz4(wave),
                    Pack::FastLz => fastlz(wave),
                });
            }
        }
    }
    (bytes, places)
}

/// A file that is packed as a whole.
pub fn whole(file: &[u8]) -> Vec<u8> {
    block(WHOLE, &[&(file.len() as u64).to_be_bytes()[..], &gzip(file)].concat())
}

/// The bytes as they are in the format of deflate.
fn stored(bytes: &[u8]) -> Vec<u8> {
    let length = u16::try_from(bytes.len()).expect("a file here is small");
    [&[1][..], &length.to_le_bytes(), &(!length).to_le_bytes(), bytes].concat()
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let (mut low, mut high) = (1_u32, 0_u32);
    for byte in bytes {
        low = (low + u32::from(*byte)) % 65_521;
        high = (high + low) % 65_521;
    }
    [&[0x78, 0x01][..], &stored(bytes), &((high << 16) | low).to_be_bytes()].concat()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut sum = u32::MAX;
    for byte in bytes {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            sum = if sum & 1 == 1 { (sum >> 1) ^ 0xedb8_8320 } else { sum >> 1 };
        }
    }
    let length = u32::try_from(bytes.len()).expect("a file here is small");
    [
        &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255][..],
        &stored(bytes),
        &(!sum).to_le_bytes(),
        &length.to_le_bytes(),
    ]
    .concat()
}

fn lz4(bytes: &[u8]) -> Vec<u8> {
    let Some(mut more) = bytes.len().checked_sub(15) else {
        return [&[(bytes.len() as u8) << 4][..], bytes].concat();
    };
    let mut packed = vec![0xf0];
    while more >= 255 {
        packed.push(255);
        more -= 255;
    }
    packed.push(more as u8);
    packed.extend_from_slice(bytes);
    packed
}

fn fastlz(bytes: &[u8]) -> Vec<u8> {
    bytes.chunks(32).flat_map(|piece| [&[piece.len() as u8 - 1][..], piece].concat()).collect()
}

/// The scopes and signals of [all].
fn all_entries() -> Vec<u8> {
    [
        scope("top"),
        signal(WIRE, "clk", 0),
        signal(REG, "bus [8:0]", 0),
        scope("cpu"),
        signal(WIRE, "clk", 1),
        signal(REAL, "u", 0),
        signal(STRING, "state", 0),
        signal(EVENT, "go", 0),
        signal(WIRE, "rst", 0),
        vec![255, 255],
    ]
    .concat()
}

/// Every kind of signal, scopes in scopes, a second name, the nine levels, two signals with the same changes, and two blocks.
/// A step is 100 fs.
pub fn all((kind, pack): (u8, Pack), names_kind: u8, is_big: bool) -> Vec<u8> {
    let real = |number: f64| if is_big { number.to_be_bytes() } else { number.to_le_bytes() };
    let first = [&b"xxxxxxxxxx"[..], &real(f64::from_bits(0x7ff8 << 48)), b"xx"].concat();
    let waves = [
        // 0 and 1 at the first two times, and both at the third
        Wave::Own(vec![0, 6, 4, 2]),
        Wave::Own([&[3][..], b"01zxlhwu-"].concat()),
        Wave::Own([&[1][..], &real(1.5), &[5], &real(-2e3)].concat()),
        Wave::Own(b"\x00\x04IDLE\x04\x03RUN".to_vec()),
        Wave::Own(vec![6]),
        Wave::Same(0),
    ];
    // the bus alone changes in the second block, its bits packed
    let more = [
        Wave::None,
        Wave::Own(vec![0, 0xa5, 0x80]),
        Wave::None,
        Wave::None,
        Wave::None,
        Wave::None,
    ];
    [
        header(-13, 0, is_big),
        widths(&[1, 9, 0, ANY, 1, 1]),
        names(names_kind, &all_entries()),
        changes((kind, pack), (0, &first), &[0, 10_005, 20_000], &waves),
        changes((kind, pack), (20_000, &first), &[25_000, 30_000], &more),
    ]
    .concat()
}

/// A file with one bit `s`, which counts in ten to the power of `exponent` seconds and has these blocks of `changes`.
pub fn one(exponent: i8, changes: &[Vec<u8>]) -> Vec<u8> {
    [
        header(exponent, 0, false),
        widths(&[1]),
        names(NAMES_LZ4, &signal(WIRE, "s", 0)),
        changes.concat(),
    ]
    .concat()
}
