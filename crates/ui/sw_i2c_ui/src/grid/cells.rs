//! What a grid holds of a chip: the bytes at each register address, which of them changed since the read before, and
//! the stretch a person picked.

use std::collections::{BTreeMap, VecDeque};
use sw_i2c::text::{TextError, parse_bytes};
use sw_regmap::{Access, ByteOrder, ChipMap, ChipRegister, ChipScale, ChipValue, RegisterWidth};
use ww_si::Bytes;

/// Most bytes of a picked stretch: as many as the widest register has.
const PICKED_MAX: usize = 4;

/// The registers from one address to another, both among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub(crate) first: u16,
    pub(crate) last: u16,
}

impl Stretch {
    /// The one register at `address`.
    pub(crate) const fn one(address: u16) -> Self {
        Self { first: address, last: address }
    }

    /// The stretch two addresses name in hex, the first one and the last one.
    ///
    /// # Errors
    ///
    /// Which of the two is no address, or that they are the wrong way round.
    pub(crate) fn parse(first: &str, last: &str) -> Result<Self, String> {
        let first = address(first).map_err(|why| format!("The first register: {why}"))?;
        let last = address(last).map_err(|why| format!("The last register: {why}"))?;
        if last < first {
            return Err("The last register comes before the first".to_owned());
        }
        Ok(Self { first, last })
    }

    /// Whether `address` is in it.
    pub(crate) fn holds(self, address: u16) -> bool {
        self.addresses().contains(&address)
    }

    /// Whether it is one address.
    pub(crate) const fn is_one(self) -> bool {
        self.first == self.last
    }

    /// Its addresses, by rising address.
    pub(crate) const fn addresses(self) -> std::ops::RangeInclusive<u16> {
        self.first..=self.last
    }

    /// How many bytes it is where each address holds `width`.
    pub(crate) fn bytes(self, width: RegisterWidth) -> usize {
        self.addresses().len() * width.bytes()
    }

    /// How wide a register of all its bytes is; `None` for more than four.
    pub(crate) fn as_one(self, width: RegisterWidth) -> Option<RegisterWidth> {
        RegisterWidth::of(self.bytes(width))
    }

    /// It as a person reads it: "0x3B", "0x3B to 0x3C".
    pub(crate) fn text(self) -> String {
        if self.is_one() {
            format!("0x{:02X}", self.first)
        } else {
            format!("0x{:02X} to 0x{:02X}", self.first, self.last)
        }
    }

    /// The transactions that read it, in order. A chip whose addresses hold one byte goes on to the next one by
    /// itself, so one transaction reads up to `longest`; a wider register is read alone.
    pub(crate) fn pieces(self, width: RegisterWidth, longest: Bytes<u16>) -> VecDeque<Self> {
        let step = match width {
            RegisterWidth::One => longest.get().max(1),
            RegisterWidth::Two | RegisterWidth::Three | RegisterWidth::Four => 1,
        };
        let piece = |first: u16| Self { first, last: self.last.min(first.saturating_add(step - 1)) };
        self.addresses().step_by(step.into()).map(piece).collect()
    }
}

/// The register address `text` names: one byte in hex.
fn address(text: &str) -> Result<u16, TextError> {
    let bytes = parse_bytes(text, 1)?;
    bytes.first().map(|&byte| byte.into()).ok_or(TextError::Empty)
}

/// What is known of the register at one address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cell {
    /// Its bytes as last read, in bus order; none before that, and after a read that failed.
    bytes: Option<Vec<u8>>,
    /// The bytes read before those.
    before: Option<Vec<u8>>,
    /// Why the last read failed.
    failed: Option<String>,
}

impl Cell {
    /// Its bytes, in bus order.
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        self.bytes.as_deref()
    }

    /// The bytes of the read before, where they were others.
    pub(crate) fn changed_from(&self) -> Option<&[u8]> {
        let now = self.bytes()?;
        self.before.as_deref().filter(|before| *before != now)
    }

    /// Why it holds nothing, where a read failed.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn take(&mut self, bytes: &[u8]) {
        self.before = self.bytes.take().or_else(|| self.before.take());
        (self.bytes, self.failed) = (Some(bytes.to_vec()), None);
    }

    fn fail(&mut self, why: &str) {
        self.before = self.bytes.take().or_else(|| self.before.take());
        self.failed = Some(why.to_owned());
    }
}

/// What is known of the registers of one chip: at most one cell for each address of one byte.
#[derive(Debug)]
pub(crate) struct Cells {
    width: RegisterWidth,
    known: BTreeMap<u16, Cell>,
    picked: Option<Stretch>,
}

impl Cells {
    /// Nothing known of a chip whose addresses hold `width` each.
    pub(crate) const fn new(width: RegisterWidth) -> Self {
        Self { width, known: BTreeMap::new(), picked: None }
    }

    /// How much one address holds.
    pub(crate) const fn width(&self) -> RegisterWidth {
        self.width
    }

    /// What is known of the register at `address`.
    pub(crate) fn cell(&self, address: u16) -> Option<&Cell> {
        self.known.get(&address)
    }

    /// Whether nothing was read yet.
    pub(crate) fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// The addresses something is known of, by rising address.
    pub(crate) fn addresses(&self) -> impl Iterator<Item = u16> {
        self.known.keys().copied()
    }

    /// How many registers changed since the read before.
    pub(crate) fn changed(&self) -> usize {
        self.known.values().filter(|cell| cell.changed_from().is_some()).count()
    }

    /// Why a read of a register failed, of the first one that has a reason.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.known.values().find_map(Cell::failed)
    }

    /// Takes the answer `data` to a read of `piece`. An answer that is too short or too long is a failed read: it does
    /// not say which registers its bytes are.
    pub(crate) fn take(&mut self, piece: Stretch, data: &[u8]) {
        let wanted = piece.bytes(self.width);
        if data.len() != wanted {
            return self.fail(piece, &format!("{} bytes came in place of {wanted}", data.len()));
        }
        for (address, bytes) in piece.addresses().zip(data.chunks(self.width.bytes())) {
            self.known.entry(address).or_default().take(bytes);
        }
    }

    /// Empties the registers of `piece`, which could not be read for the reason `why`.
    pub(crate) fn fail(&mut self, piece: Stretch, why: &str) {
        for address in piece.addresses() {
            self.known.entry(address).or_default().fail(why);
        }
    }

    /// A click on the register at `address`: the other end of the stretch when one register is picked and no more than
    /// four bytes lie between, or else the one register picked.
    pub(crate) fn click(&mut self, address: u16) {
        let to_here = self.picked.filter(|picked| picked.is_one()).map(|picked| Stretch {
            first: picked.first.min(address),
            last: picked.first.max(address),
        });
        let fits = |stretch: &Stretch| stretch.bytes(self.width) <= PICKED_MAX && self.bytes_of(*stretch).is_some();
        self.picked = Some(to_here.filter(fits).unwrap_or(Stretch::one(address)));
    }

    /// The stretch picked with its bytes, in bus order; `None` while one of them is not known.
    pub(crate) fn picked(&self) -> Option<(Stretch, Vec<u8>)> {
        let picked = self.picked?;
        Some((picked, self.bytes_of(picked)?))
    }

    fn bytes_of(&self, stretch: Stretch) -> Option<Vec<u8>> {
        let bytes = stretch.addresses().map(|address| self.cell(address)?.bytes());
        Some(bytes.collect::<Option<Vec<_>>>()?.concat())
    }
}

/// The bytes `data` as a plain number, the first or the last one the highest as `order` says; `None` for more than a
/// register has.
pub(crate) fn number(data: &[u8], order: ByteOrder, signed: bool) -> Option<i64> {
    let register = ChipRegister {
        name: "".into(),
        address: 0,
        width: RegisterWidth::of(data.len())?,
        order,
        access: Access::Read,
        description: "".into(),
        value: ChipValue::Number(ChipScale {
            signed,
            times: 1,
            divide: 1,
            plus: 0,
            decimals: 0,
            unit: "".into(),
        }),
    };
    Some(register.number(register.from_bus(data)?, signed))
}

/// The register of `map` that has a byte at `address`.
pub(crate) fn named_at(map: &ChipMap, address: u16) -> Option<&ChipRegister> {
    let has = |register: &&ChipRegister| (address.checked_sub(register.address)).is_some_and(|after| after < map.addresses_of(register));
    map.registers.iter().find(has)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stretch(first: u16, last: u16) -> Stretch {
        Stretch { first, last }
    }

    #[test]
    fn a_range_is_two_addresses_of_one_byte_in_order() {
        assert_eq!(Stretch::parse("00", "0x7f"), Ok(stretch(0, 0x7f)));
        assert_eq!(Stretch::parse("ff", "FF"), Ok(Stretch::one(0xff)));
        let refused = |first, last| Stretch::parse(first, last).expect_err("no range");
        assert!(refused("", "7f").starts_with("The first register: "));
        assert!(refused("00", "100").starts_with("The last register: "));
        assert_eq!(refused("10", "0f"), "The last register comes before the first");
    }

    #[test]
    fn a_long_range_is_read_in_pieces_of_what_the_bus_can_do() {
        let pieces = |width, longest| Vec::from(stretch(0, 0x22).pieces(width, Bytes::new(longest)));
        assert_eq!(pieces(RegisterWidth::One, 16), [stretch(0, 0x0f), stretch(0x10, 0x1f), stretch(0x20, 0x22)]);
        assert_eq!(pieces(RegisterWidth::One, 512), [stretch(0, 0x22)]);
        assert_eq!(pieces(RegisterWidth::One, 0).len(), 0x23, "a bus that tells no length reads byte by byte");
        assert_eq!(pieces(RegisterWidth::Two, 512).len(), 0x23, "each register of two bytes by itself");
        assert_eq!(stretch(0xf8, 0xff).pieces(RegisterWidth::One, Bytes::new(u16::MAX)), [stretch(0xf8, 0xff)]);
    }

    #[test]
    fn a_byte_is_marked_only_when_the_read_before_had_another() {
        let mut cells = Cells::new(RegisterWidth::One);
        cells.take(stretch(0, 2), &[1, 2, 3]);
        assert_eq!(cells.changed(), 0, "the first read changes nothing");
        cells.take(stretch(0, 2), &[1, 9, 3]);
        assert_eq!(cells.changed(), 1);
        assert_eq!(cells.cell(1).and_then(Cell::changed_from), Some([2].as_slice()));
        cells.take(stretch(0, 2), &[1, 9, 3]);
        assert_eq!(cells.changed(), 0, "and the mark goes with the next read");
    }

    #[test]
    fn a_read_that_failed_empties_its_cells_and_no_other() {
        let mut cells = Cells::new(RegisterWidth::One);
        cells.take(stretch(0, 3), &[1, 2, 3, 4]);
        cells.fail(stretch(2, 3), "NACK on the address");
        assert_eq!(cells.cell(1).and_then(Cell::bytes), Some([2].as_slice()));
        let failed = cells.cell(2).expect("known");
        assert_eq!((failed.bytes(), failed.failed()), (None, Some("NACK on the address")));
        cells.take(stretch(2, 3), &[3, 5]);
        assert_eq!(cells.changed(), 1, "compared with the last bytes that came");
        assert_eq!(cells.failed(), None);

        cells.take(stretch(0, 3), &[1, 2]);
        assert_eq!(cells.failed(), Some("2 bytes came in place of 4"));
    }

    #[test]
    fn two_clicks_pick_a_stretch_of_up_to_four_bytes() {
        let mut cells = Cells::new(RegisterWidth::One);
        cells.take(stretch(0, 7), &[0, 1, 2, 3, 4, 5, 6, 7]);
        cells.click(5);
        assert_eq!(cells.picked(), Some((Stretch::one(5), vec![5])));
        cells.click(2);
        assert_eq!(cells.picked(), Some((stretch(2, 5), vec![2, 3, 4, 5])), "the later click may come first");
        cells.click(3);
        assert_eq!(cells.picked(), Some((Stretch::one(3), vec![3])), "a third click starts again");
        cells.click(7);
        assert_eq!(cells.picked(), Some((Stretch::one(7), vec![7])), "five bytes are too many");

        cells.fail(stretch(6, 7), "gone");
        assert_eq!(cells.picked(), None, "a byte that is not known is no number");
    }

    #[test]
    fn registers_of_two_bytes_are_picked_two_at_most() {
        let mut cells = Cells::new(RegisterWidth::Two);
        cells.take(Stretch::one(0), &[0x0c, 0xd3]);
        cells.take(Stretch::one(1), &[0x02, 0x20]);
        cells.take(Stretch::one(2), &[0, 0]);
        cells.click(0);
        cells.click(1);
        assert_eq!(cells.picked(), Some((stretch(0, 1), vec![0x0c, 0xd3, 0x02, 0x20])));
        cells.click(0);
        cells.click(2);
        assert_eq!(cells.picked(), Some((Stretch::one(2), vec![0, 0])));
    }

    #[test]
    fn each_byte_of_a_register_has_its_name() {
        let map = ChipMap::from(sw_regmap::MAPS[0]);
        let at = |address| named_at(&map, address).map(|register| &*register.name);
        assert_eq!((at(0x14), at(0x15)), (Some("Cell 1 Voltage"), Some("Cell 1 Voltage")));
        assert_ne!(at(0x16), Some("Cell 1 Voltage"));
        assert_eq!(at(0x100), None);
    }

    #[test]
    fn bytes_read_as_numbers_in_either_order_and_with_a_sign() {
        let data = [0xff, 0x01];
        assert_eq!(number(&data, ByteOrder::HighFirst, false), Some(0xff01));
        assert_eq!(number(&data, ByteOrder::HighFirst, true), Some(-255));
        assert_eq!(number(&data, ByteOrder::LowFirst, true), Some(0x01ff));
        assert_eq!(number(&[0xff; 4], ByteOrder::LowFirst, false), Some(0xffff_ffff));
        assert_eq!(number(&[0; 5], ByteOrder::LowFirst, false), None);
    }
}
