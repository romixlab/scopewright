//! Any bytes as a map file, for the fuzz target `regmap_file`, the replay of its corpus and the other tests.

use sw_regmap::ChipMap;
use sw_regmap::file::{Why, parse, text};

/// Reads bytes as a map file, and the file written of its map again.
///
/// # Panics
///
/// When a map that was read is outside its limits or is another one once written, or an error names a line the file
/// does not have: what the fuzzer looks for.
pub fn check(data: &[u8]) -> Option<ChipMap> {
    let file = std::str::from_utf8(data).ok()?;
    let map = match parse(file) {
        Ok(map) => map,
        Err(error) => {
            let ends = file.bytes().filter(|byte| *byte == b'\n').count();
            assert!(error.line.is_none_or(|line| (1..=ends + 1).contains(&(line as usize))), "no such line: {error}");
            return None;
        }
    };
    map.check_limits().expect("a map that was read is within its limits");
    match text(&map) {
        Ok(written) => assert_eq!(parse(&written).as_ref(), Ok(&map), "written as {written}"),
        // a file near the limit can be longer in the form it is written in
        Err(error) => assert_eq!(error.why, Why::TooLong, "a map that was read is not written: {error}"),
    }
    Some(map)
}
