//! The rzCOBS encoding of a defmt frame, undone here so a frame can be checked before it is decoded.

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
            // one bit a byte, the highest first: set for a zero
            0x01..=0x7f => {
                for bit in (0..SHORT_RUN).rev() {
                    frame.push(if control & (1 << bit) == 0 { rest.next()? } else { 0 });
                }
            }
            0x80..=0xfe => {
                frame.push(0);
                for _ in 0..(control & 0x7f) + SHORT_RUN {
                    frame.push(rest.next()?);
                }
            }
            0xff => {
                for _ in 0..LONG_RUN {
                    frame.push(rest.next()?);
                }
            }
        }
    }
    frame.reverse();
    Some(frame)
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

    #[test]
    fn a_cut_or_broken_frame_is_none() {
        assert_eq!(decode(&[10, 0x7a]), None);
        assert_eq!(decode(&[1, 0]), None);
        assert_eq!(decode(&[1, 0xff]), None);
    }
}
