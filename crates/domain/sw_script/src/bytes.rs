//! Functions over whole runs of bytes, which a script calls instead of looping over them.

/// All of `bytes` combined with exclusive or: the checksum of a GPS sentence.
#[must_use]
pub fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, byte| sum ^ byte)
}

/// Takes the whole lines out of `rest`, without their line ends, and leaves the last unfinished one there.
pub fn take_lines(rest: &mut Vec<u8>) -> Vec<String> {
    let Some(end) = rest.iter().rposition(|byte| *byte == b'\n') else {
        return Vec::new();
    };
    let unfinished = rest.split_off(end + 1);
    let whole = core::mem::replace(rest, unfinished);
    let lines = whole[..end].split(|byte| *byte == b'\n');
    lines
        .map(|line| String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_lines_are_taken_and_the_rest_stays() {
        let mut rest = b"one\r\ntwo\n\nend".to_vec();
        assert_eq!(take_lines(&mut rest), ["one", "two", ""]);
        assert_eq!(rest, b"end");
        assert!(take_lines(&mut rest).is_empty(), "no whole line");
    }

    #[test]
    fn xor_is_the_checksum_of_a_gps_sentence() {
        assert_eq!(xor(b"GPGLL,4916.45,N,12311.12,W,225444,A"), 0x31);
    }
}
