//! Any bytes as frames of a device, for the fuzz target `defmt_frame` and the replay of its corpus.
//!
//! The first byte picks the encoding. When it is odd, a format string of the file's own follows, up to a zero: the
//! file comes from outside too. The rest are frames.

use sw_log::firmware::Firmware;
use sw_log::fixture::elf;
use sw_log::lines::What;

/// One entry of each kind and places for every type. The first has index 2; index 1 is the string of the input.
const ENTRIES: [(&str, &str); 16] = [
    ("defmt_warn", "{=?}"),
    ("defmt_error", "{=[?]:a} {=[?;3]}"),
    ("defmt_println", "{=[u8]:#04x} {=[u8;4]:a} {=str:?} {=istr}"),
    ("defmt_debug", "{=u64:iso8601ms} {=u64:tus} {=u32:ms}"),
    ("defmt_trace", "{0=0..4:b} {0=9..14} {1=100..128:a} {=bool} {=char}"),
    ("defmt_info", "{=i8:b} {=i16:#x} {=i128:o} {=isize} {=u128:X} {=usize:08} {=f32} {=f64}"),
    ("defmt_prim", "{=u8}"),
    ("defmt_prim", "{=[?]}"),
    ("defmt_prim", "{=__internal_FormatSequence}"),
    ("defmt_prim", "{=__internal_Debug}"),
    ("defmt_derived", "None|Some({=?})"),
    ("defmt_derived", "Unit"),
    ("defmt_write", "a|{=u8:x}"),
    ("defmt_bitflags", "{=u8:__internal_bitflags_Flags@fixture@0@fixture}"),
    ("defmt_bitflags_value", "Flags::0::A=1"),
    ("defmt_str", "interned"),
];

/// Reads `data` and returns its lines.
///
/// # Panics
///
/// When reading panics, a line is longer than a line may be, or raw bytes go missing: what the fuzzer looks for.
pub fn read(data: &[u8]) -> Vec<What> {
    let Some((first, mut frames)) = data.split_first() else {
        return Vec::new();
    };
    let mut own = String::from("{=u8}");
    if first & 1 == 1 {
        let mut parts = frames.splitn(2, |byte| *byte == 0);
        own = String::from_utf8_lossy(parts.next().unwrap_or_default()).into_owned();
        frames = parts.next().unwrap_or_default();
    }
    let encoding = if first & 2 == 0 { "raw" } else { "rzcobs" };
    let entries = [&[("defmt_info", own.as_str())], &ENTRIES[..]].concat();
    let elf = elf(&[], encoding, &entries).expect("the file is written");
    let lines = Firmware::parse("fuzzed.elf", &elf).expect("the file is read").read(frames);
    assert_eq!(lines.is_empty(), frames.iter().all(|byte| encoding == "rzcobs" && *byte == 0));
    for (time, what) in &lines {
        assert_eq!(time, &None);
        if let What::Message { text, .. } = what {
            assert!(text.len() <= 16 << 10, "a line of {} bytes", text.len());
        }
    }
    lines.into_iter().map(|(_, what)| what).collect()
}
