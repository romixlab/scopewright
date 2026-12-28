//! The setup header of a Vorbis stream, checked before the decoder reads it.
//!
//! The decoder checks most of a setup itself. It panics on a few that no encoder writes, and takes 16 MiB for each of up
//! to 256 codebooks. So this walks the header by the Vorbis I specification, section 4.2.4, and refuses those.
//!
//! The decoder also undoes the coupling of channels from the first step to the last. The specification, section 4.3.5, says
//! from the last to the first, which matters from three channels on. So the decoder gets the steps the other way round.

use crate::OggError;
use exact_units::Count;
use exact_units::units::{Bit, Item};

/// The magic of a setup header.
pub(crate) const MAGIC: &[u8] = b"\x05vorbis";
/// Most numbers all codebooks hold together: 32 MiB as the decoder keeps them.
const NUMBERS_MAX: Count<Item, u64> = Count::new(1 << 23);
/// Most entries of a codebook the decoder reads.
const ENTRIES_MAX: u32 = 1 << 17;
/// Most entries of a codebook that gives the points of a floor; a point is below 256.
const POINT_ENTRIES_MAX: u32 = 1 << 12;
/// The longest codeword.
const CODEWORD_BITS_MAX: u32 = 32;

/// A header that ends before its last field.
const SHORT: OggError = OggError::Header("its setup ends early");

/// The bits of a header, the lowest of each byte first.
struct Fields<'a> {
    bytes: &'a [u8],
    /// The next bit.
    at: Count<Bit, u64>,
}

impl Fields<'_> {
    /// The next `width` bits as a number, at most 32.
    fn take(&mut self, width: u32) -> Result<u32, OggError> {
        let from = self.at.get();
        self.pass(u64::from(width))?;
        let first = usize::try_from(from / 8).unwrap_or(usize::MAX);
        let bytes = self.bytes.get(first..).unwrap_or_default().iter().take(5);
        let word = bytes.enumerate().fold(0u64, |word, (k, byte)| word | u64::from(*byte) << (8 * k));
        let mask = (1u64 << width) - 1;
        Ok(u32::try_from((word >> (from % 8)) & mask).unwrap_or(u32::MAX))
    }

    /// Whether the next bit is set.
    fn flag(&mut self) -> Result<bool, OggError> {
        Ok(self.take(1)? == 1)
    }

    /// Passes `width` bits.
    fn pass(&mut self, width: u64) -> Result<(), OggError> {
        let end = self.at.get().saturating_add(width);
        if end > (self.bytes.len() as u64).saturating_mul(8) {
            return Err(SHORT);
        }
        self.at = Count::new(end);
        Ok(())
    }
}

/// The coupling steps of a mapping, as the header holds them.
struct Steps {
    /// Where the first begins.
    at: Count<Bit, u64>,
    count: Count<Item, u32>,
    /// The bits of one: its two channels.
    width: u32,
}

impl Steps {
    /// Puts the last step of `bytes` first, and so on.
    fn turn(&self, bytes: &mut [u8]) -> Result<(), OggError> {
        let mut fields = Fields { bytes, at: self.at };
        let steps = (0..self.count.get()).map(|_| fields.take(self.width)).collect::<Result<Vec<_>, _>>()?;
        let mut at = self.at.get();
        for step in steps.iter().rev() {
            for k in 0..self.width {
                let byte = usize::try_from(at / 8).ok().and_then(|byte| bytes.get_mut(byte)).ok_or(SHORT)?;
                let bit = 1u8 << (at % 8);
                *byte = if step >> k & 1 == 1 { *byte | bit } else { *byte & !bit };
                at += 1;
            }
        }
        Ok(())
    }
}

/// Bits that hold `value`.
const fn width_of(value: u32) -> u32 {
    u32::BITS - value.leading_zeros()
}

/// The setup header `packet` of a stream of `channels`, checked, as the decoder takes it.
///
/// # Errors
///
/// [OggError::Header] for a header that ends early, takes too much memory or that the decoder cannot take.
pub(crate) fn readied(packet: &[u8], channels: u8) -> Result<Vec<u8>, OggError> {
    let bytes = packet.strip_prefix(MAGIC).ok_or(OggError::Header("its setup is missing"))?;
    let mut fields = Fields { bytes, at: Count::new(0) };
    let books = codebooks(&mut fields)?;
    // times: placeholders
    each(&mut fields, |fields| fields.pass(16))?;
    each(&mut fields, |fields| floor(fields, &books))?;
    let are_joined = each(&mut fields, residue)?;
    let coupled = each(&mut fields, |fields| mapping(fields, channels, &are_joined))?;
    let mut bytes = bytes.to_vec();
    for steps in coupled.into_iter().flatten() {
        steps.turn(&mut bytes)?;
    }
    Ok([MAGIC, &bytes].concat())
}

/// Walks a list of 1 to 64 parts, each by `walk`: what it gives of each.
fn each<T>(fields: &mut Fields<'_>, walk: impl Fn(&mut Fields<'_>) -> Result<T, OggError>) -> Result<Vec<T>, OggError> {
    let mut parts = Vec::new();
    for _ in 0..=fields.take(6)? {
        parts.push(walk(fields)?);
    }
    Ok(parts)
}

/// Walks the codebooks: the entries of each.
fn codebooks(fields: &mut Fields<'_>) -> Result<Vec<u32>, OggError> {
    let mut books = Vec::new();
    let mut numbers = 0u64;
    for _ in 0..=fields.take(8)? {
        let (entries, held) = codebook(fields)?;
        books.push(entries);
        numbers = numbers.saturating_add(held);
        if numbers > NUMBERS_MAX.get() {
            return Err(OggError::Header("its codebooks take too much memory"));
        }
    }
    Ok(books)
}

/// Walks a codebook: its entries, and the numbers the decoder keeps of it.
fn codebook(fields: &mut Fields<'_>) -> Result<(u32, u64), OggError> {
    let (entries, dimensions) = codebook_size(fields)?;
    if fields.flag()? {
        ordered_codewords(fields, entries)?;
    } else {
        codewords(fields, entries)?;
    }
    let held = codebook_numbers(fields, (entries, dimensions))?;
    Ok((entries, u64::from(entries) + held))
}

/// Walks the mark and the size of a codebook: its entries and its dimensions.
fn codebook_size(fields: &mut Fields<'_>) -> Result<(u32, u32), OggError> {
    if fields.take(24)? != 0x56_43_42 {
        return Err(OggError::Header("a codebook has no mark"));
    }
    let dimensions = fields.take(16)?;
    let entries = fields.take(24)?;
    if dimensions == 0 || entries > ENTRIES_MAX {
        return Err(OggError::Header("a codebook has no size the decoder takes"));
    }
    Ok((entries, dimensions))
}

/// Walks the numbers that a codebook of `entries` and `dimensions` gives: how many the decoder keeps.
fn codebook_numbers(fields: &mut Fields<'_>, (entries, dimensions): (u32, u32)) -> Result<u64, OggError> {
    let kind = match fields.take(4)? {
        0 => return Ok(0),
        kind @ (1 | 2) => kind,
        _ => return Err(OggError::Header("a codebook is of no known kind")),
    };
    // the least value and the step
    fields.pass(64)?;
    let width = fields.take(4)? + 1;
    fields.pass(1)?;
    let numbers = u64::from(entries) * u64::from(dimensions);
    let written = if kind == 1 {
        u64::from(steps(entries, dimensions))
    } else {
        numbers
    };
    fields.pass(written * u64::from(width))?;
    Ok(numbers)
}

/// Walks the lengths of `entries` codewords, one each.
fn codewords(fields: &mut Fields<'_>, entries: u32) -> Result<(), OggError> {
    if !fields.flag()? {
        return fields.pass(u64::from(entries) * 5);
    }
    for _ in 0..entries {
        if fields.flag()? {
            fields.pass(5)?;
        }
    }
    Ok(())
}

/// Walks the lengths of `entries` codewords written as how many there are of each length. The decoder panics on a length
/// past [CODEWORD_BITS_MAX].
fn ordered_codewords(fields: &mut Fields<'_>, entries: u32) -> Result<(), OggError> {
    let first = fields.take(5)? + 1;
    let mut left = entries;
    for _ in first..=CODEWORD_BITS_MAX {
        let here = fields.take(width_of(left))?;
        left = left.checked_sub(here).ok_or(OggError::Header("a codebook has too many codewords"))?;
        if left == 0 {
            return Ok(());
        }
    }
    Err(OggError::Header("a codeword is too long"))
}

/// The largest number whose power `dimensions` is at most `entries`.
fn steps(entries: u32, dimensions: u32) -> u32 {
    let fits = |n: &u32| n.checked_pow(dimensions).is_some_and(|power| power <= entries);
    if dimensions == 1 {
        return entries;
    }
    // at two dimensions and ENTRIES_MAX entries it is 362
    (1..=entries).take_while(fits).last().unwrap_or(0)
}

/// Walks a floor.
fn floor(fields: &mut Fields<'_>, books: &[u32]) -> Result<(), OggError> {
    match fields.take(16)? {
        1 => {}
        0 => return Err(OggError::Header("its floors are of the kind 0, which no encoder in use writes")),
        _ => return Err(OggError::Header("a floor is of no known kind")),
    }
    let mut partitions = Vec::new();
    for _ in 0..fields.take(5)? {
        partitions.push(fields.take(4)?);
    }
    let mut points = Vec::new();
    let classes = partitions.iter().max().map_or(0, |most| most + 1);
    for _ in 0..classes {
        points.push(floor_class(fields, books)?);
    }
    floor_points(fields, &partitions, &points)
}

/// Walks the points of a floor: `partitions` gives the class of each partition, `points` how many each class has. The
/// decoder divides by zero where a point stands on the first one.
fn floor_points(fields: &mut Fields<'_>, partitions: &[u32], points: &[u32]) -> Result<(), OggError> {
    // the multiplier
    fields.pass(2)?;
    let width = fields.take(4)?;
    for class in partitions {
        let here = usize::try_from(*class).ok().and_then(|class| points.get(class)).copied().unwrap_or(0);
        for _ in 0..here {
            if fields.take(width)? == 0 {
                return Err(OggError::Header("a floor has two points in one place"));
            }
        }
    }
    Ok(())
}

/// Walks a class of a floor's partitions: how many points each partition of it has.
fn floor_class(fields: &mut Fields<'_>, books: &[u32]) -> Result<u32, OggError> {
    let points = fields.take(3)? + 1;
    let choices = fields.take(2)?;
    if choices > 0 {
        fields.pass(8)?;
    }
    for _ in 0..1u32 << choices {
        // the number of a codebook and one more; 0 is none
        let book = usize::try_from(fields.take(8)?).unwrap_or(usize::MAX);
        let entries = book.checked_sub(1).and_then(|book| books.get(book));
        if entries.is_some_and(|entries| *entries > POINT_ENTRIES_MAX) {
            return Err(OggError::Header("a floor has points out of reach"));
        }
    }
    Ok(points)
}

/// Walks a residue: whether it holds its channels joined, the kind 2.
fn residue(fields: &mut Fields<'_>) -> Result<bool, OggError> {
    let kind = fields.take(16)?;
    if kind > 2 {
        return Err(OggError::Header("a residue is of no known kind"));
    }
    // begin, end and the size of a partition
    fields.pass(72)?;
    let classes = fields.take(6)? + 1;
    fields.pass(8)?;
    let books = residue_books(fields, classes)?;
    fields.pass(u64::from(books) * 8)?;
    Ok(kind == 2)
}

/// Walks which passes the `classes` of a residue have a codebook for: how many codebooks that are.
fn residue_books(fields: &mut Fields<'_>, classes: u32) -> Result<u32, OggError> {
    let mut books = 0u32;
    for _ in 0..classes {
        let low = fields.take(3)?;
        let high = if fields.flag()? { fields.take(5)? } else { 0 };
        books += low.count_ones() + high.count_ones();
    }
    Ok(books)
}

/// Walks a mapping of `channels` onto the residues, of which `are_joined` says which join their channels. Gives its
/// coupling steps, if it has any.
fn mapping(fields: &mut Fields<'_>, channels: u8, are_joined: &[bool]) -> Result<Option<Steps>, OggError> {
    if fields.take(16)? != 0 {
        return Err(OggError::Header("a mapping is of no known kind"));
    }
    let submaps = if fields.flag()? { fields.take(4)? + 1 } else { 1 };
    let coupled = coupling(fields, channels)?;
    // reserved
    fields.pass(2)?;
    let submap_of = submap_of_each(fields, channels, submaps)?;
    check_submaps(fields, (submaps, &submap_of), are_joined)?;
    Ok(coupled)
}

/// Walks the coupling of a mapping of `channels`: its steps, if it has any.
fn coupling(fields: &mut Fields<'_>, channels: u8) -> Result<Option<Steps>, OggError> {
    if !fields.flag()? {
        return Ok(None);
    }
    let count = fields.take(8)? + 1;
    let width = 2 * width_of(u32::from(channels.saturating_sub(1)));
    let steps = Steps { at: fields.at, count: Count::new(count), width };
    fields.pass(u64::from(count) * u64::from(width))?;
    Ok(Some(steps))
}

/// Walks which of the `submaps` of a mapping each of `channels` is on; with one submap the header does not say it.
fn submap_of_each(fields: &mut Fields<'_>, channels: u8, submaps: u32) -> Result<Vec<u32>, OggError> {
    let mut submap_of = Vec::new();
    for _ in 0..channels {
        submap_of.push(if submaps > 1 { fields.take(4)? } else { 0 });
    }
    Ok(submap_of)
}

/// Walks the `submaps` of a mapping, `submap_of` the one of each channel. The decoder takes the wrong channels, or panics,
/// where a joined residue holds two channels and the first is not channel 0.
fn check_submaps(fields: &mut Fields<'_>, (submaps, submap_of): (u32, &[u32]), are_joined: &[bool]) -> Result<(), OggError> {
    for submap in 0..submaps {
        // a placeholder and the floor
        fields.pass(16)?;
        let residue = usize::try_from(fields.take(8)?).unwrap_or(usize::MAX);
        let is_pair = submap_of.iter().filter(|of| **of == submap).count() == 2;
        let is_first = submap_of.first() == Some(&submap);
        if is_pair && !is_first && are_joined.get(residue) == Some(&true) {
            return Err(OggError::Header("its channels are joined in a way that is not read"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{CODEWORD_BITS_MAX, Fields, MAGIC, OggError, Steps, readied, steps};
    use exact_units::Count;

    /// Writes fields as a header holds them, the lowest bit first.
    #[derive(Default)]
    struct Writer(Vec<bool>);

    impl Writer {
        fn put(&mut self, fields: &[(u32, u32)]) -> &mut Self {
            for (value, width) in fields {
                self.0.extend((0..*width).map(|k| value >> k & 1 == 1));
            }
            self
        }

        fn packet(&self) -> Vec<u8> {
            let bytes = self.0.chunks(8).map(|bits| bits.iter().rev().fold(0, |byte, bit| byte << 1 | u8::from(*bit)));
            MAGIC.iter().copied().chain(bytes).collect()
        }
    }

    /// A codebook of `entries`, a power of two, all codewords as long, that holds `dimensions` numbers an entry.
    fn book(to: &mut Writer, (entries, dimensions): (u32, u32)) {
        let width = u32::BITS - entries.leading_zeros();
        to.put(&[
            (0x56_43_42, 24),
            (dimensions, 16),
            (entries, 24),
            (1, 1),
            (width - 2, 5),
            (entries, width),
        ]);
        // the kind 1, whose numbers are few, each of 1 bit
        to.put(&[(1, 4), (0, 32), (0, 32), (0, 4), (0, 1)]);
        to.put(&vec![(0, 1); steps(entries, dimensions) as usize]);
    }

    /// A setup of one floor whose one partition has a point at `point`, a joined residue, and a mapping of two submaps
    /// onto four channels, `second` of them on the second.
    fn setup(point: u32, second: [u32; 4]) -> Vec<u8> {
        let mut to = Writer::default();
        to.put(&[(0, 8)]);
        book(&mut to, (4, 2));
        to.put(&[(0, 6), (0, 16)]);
        to.put(&[(0, 6), (1, 16), (1, 5), (0, 4), (0, 3), (0, 2), (1, 8), (0, 2), (4, 4), (point, 4)]);
        to.put(&[(0, 6), (2, 16), (0, 24), (8, 24), (1, 24), (0, 6), (0, 8), (0, 3), (0, 1)]);
        to.put(&[(0, 6), (0, 16), (1, 1), (1, 4), (0, 1), (0, 2)]);
        to.put(&second.map(|submap| (submap, 4)));
        to.put(&[(0, 24), (0, 24)]);
        to.packet()
    }

    fn why(packet: &[u8], channels: u8) -> &'static str {
        match readied(packet, channels) {
            Err(OggError::Header(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn fields_are_read_from_the_lowest_bit() {
        let mut fields = Fields { bytes: &[0b1010_0101, 0xff, 0, 0x80, 1], at: Count::new(0) };
        assert_eq!(fields.take(3).expect("there"), 0b101);
        assert_eq!(fields.take(32).expect("there"), 0b0011_0000_0000_0000_0001_1111_1111_0100);
        assert_eq!(fields.take(0).expect("nothing to read"), 0);
        assert!(fields.take(6).is_err(), "5 bits are left");
    }

    #[test]
    fn a_setup_is_walked_to_its_end() {
        let whole = setup(3, [0, 0, 0, 1]);
        assert_eq!(readied(&whole, 4).expect("sound"), whole, "nothing to turn");
        let cut = setup(3, [0, 0, 0, 1]);
        assert_eq!(why(cut.get(..cut.len() - 4).expect("within"), 4), "its setup ends early");
        assert_eq!(why(b"\x05vorbis", 1), "its setup ends early");
        assert_eq!(why(b"\x03vorbis", 1), "its setup is missing");
    }

    #[test]
    fn the_coupling_steps_are_turned_round() {
        let mut to = Writer::default();
        to.put(&[(0b101, 3), (0x12, 6), (0x34, 6), (0x05, 6), (0b11, 2)]);
        let mut bytes = to.packet().split_off(MAGIC.len());
        let steps = Steps { at: Count::new(3), count: Count::new(3), width: 6 };
        steps.turn(&mut bytes).expect("there");
        let mut turned = Writer::default();
        turned.put(&[(0b101, 3), (0x05, 6), (0x34, 6), (0x12, 6), (0b11, 2)]);
        assert_eq!(bytes, turned.packet().split_off(MAGIC.len()));
    }

    #[test]
    fn a_setup_the_decoder_panics_on_is_refused() {
        assert_eq!(why(&setup(0, [0, 0, 0, 1]), 4), "a floor has two points in one place");
        assert_eq!(why(&setup(3, [0, 0, 1, 1]), 4), "its channels are joined in a way that is not read");
        let mut long = Writer::default();
        long.put(&[
            (0, 8),
            (0x56_43_42, 24),
            (1, 16),
            (2, 24),
            (1, 1),
            (CODEWORD_BITS_MAX - 1, 5),
            (1, 2),
            (1, 1),
        ]);
        assert_eq!(why(&long.packet(), 1), "a codeword is too long");
    }

    #[test]
    fn codebooks_that_take_too_much_memory_are_refused() {
        let mut to = Writer::default();
        to.put(&[(255, 8)]);
        for _ in 0..8 {
            book(&mut to, (1 << 17, 16));
        }
        assert_eq!(why(&to.packet(), 1), "its codebooks take too much memory");
    }

    #[test]
    fn the_steps_of_a_codebook_are_the_whole_root_of_its_entries() {
        for (entries, dimensions, root) in [
            (81, 4, 3),
            (80, 4, 2),
            (1 << 17, 1, 1 << 17),
            (1 << 17, 2, 362),
            (3, 32, 1),
            (0, 2, 0),
        ] {
            assert_eq!(steps(entries, dimensions), root, "{entries} entries of {dimensions}");
        }
    }
}
