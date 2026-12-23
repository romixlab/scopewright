//! The rzCOBS encoding of a defmt frame, undone. What it writes is said in defmt 1.2.0, `src/encoding/rzcobs.rs`.

/// How many bytes a plain run holds, and the fewest of one that ends in a zero.
const LONG_RUN: u8 = 134;
const SHORT_RUN: u8 = 7;

/// The frame encoded as `data`, without the zero that ends it; `None` when it is cut or broken.
///
/// The encoding is read from its end: a control byte, then the bytes it speaks of.
pub fn decode(data: &[u8]) -> Option<Vec<u8>> {
    let mut frame = Vec::new();
    let mut rest = data.iter().rev().copied();
    while let Some(control) = rest.next() {
        match control {
            0 => return None,
            0x01..=0x7f => frame.extend(mixed_run(control, &mut rest)?),
            0x80..=0xfe => {
                frame.push(0);
                plain_run((control & 0x7f) + SHORT_RUN, &mut rest, &mut frame)?;
            }
            0xff => plain_run(LONG_RUN, &mut rest, &mut frame)?,
        }
    }
    frame.reverse();
    Some(frame)
}

/// Seven bytes, one a bit of `control`, the highest first: a set bit is a zero, for another the byte is in `rest`.
fn mixed_run(control: u8, rest: &mut impl Iterator<Item = u8>) -> Option<Vec<u8>> {
    let bits = (0..SHORT_RUN).rev();
    bits.map(|bit| if control & (1 << bit) == 0 { rest.next() } else { Some(0) }).collect()
}

/// `length` bytes as they are.
fn plain_run(length: u8, rest: &mut impl Iterator<Item = u8>, frame: &mut Vec<u8>) -> Option<()> {
    for _ in 0..length {
        frame.push(rest.next()?);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn it_undoes_each_kind_of_control_byte() {
        assert_eq!(decode(&[1, 10, 0x7a]), Some(vec![1, 0, 10, 0, 0, 0, 0]));
        assert_eq!(decode(&[1, 2, 3, 4, 5, 6, 7, 0x80]), Some(vec![1, 2, 3, 4, 5, 6, 7, 0]));
        let mut long = vec![9; 134];
        long.push(0xff);
        assert_eq!(decode(&long), Some(vec![9; 134]));
    }

    /// Pairs of defmt 1.2.0, `src/encoding/rzcobs.rs`, test `it_works`. The decoder adds zeros up to a whole run.
    #[test]
    fn it_undoes_what_defmt_encodes() {
        let pairs: [(&[u8], &[u8]); 5] = [
            (&[0x00, 0x01], &[0x01, 0x7d]),
            (&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x00], &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x40]),
            (
                &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88],
                &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x81],
            ),
            (&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff], &[0x7f, 0xff, 0x3f]),
            (&[0, 0, 0, 0, 0, 0x44, 0, 0, 0, 0, 0, 0, 0, 0xff], &[0x44, 0x5f, 0xff, 0x3f]),
        ];
        for (frame, encoded) in pairs {
            let decoded = decode(encoded).expect("defmt encoded it");
            let (start, padding) = decoded.split_at(frame.len());
            assert_eq!(start, frame);
            assert!(padding.iter().all(|byte| *byte == 0));
        }
    }

    #[test]
    fn a_cut_or_broken_frame_is_none() {
        assert_eq!(decode(&[10, 0x7a]), None);
        assert_eq!(decode(&[1, 0]), None);
        assert_eq!(decode(&[1, 0xff]), None);
    }
}
