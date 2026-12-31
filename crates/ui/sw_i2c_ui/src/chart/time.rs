//! The size of an hour of reads as a person reads it (I2C-6).

use ww_si::Bytes;

/// `size` in two or three digits: "1.4 MB".
pub(super) fn size_text(size: Bytes<u64>) -> String {
    let mut size = size.get() as f64;
    let mut unit = "B";
    for larger in ["kB", "MB", "GB"] {
        if size < 1e3 {
            break;
        }
        (size, unit) = (size / 1e3, larger);
    }
    if size < 10.0 && unit != "B" {
        format!("{size:.1} {unit}")
    } else {
        format!("{size:.0} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_has_two_or_three_digits() {
        let text = |size| size_text(Bytes::new(size));
        assert_eq!([text(640), text(1_440_000), text(36_000_000)], ["640 B", "1.4 MB", "36 MB"]);
    }
}
