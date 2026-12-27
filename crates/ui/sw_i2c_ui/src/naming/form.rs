//! The form of a named stretch: what a person typed, the register it makes, and the map that takes it in.

use crate::grid::{Picked, named_at};
use sw_api::sw_library_api::ID_MAX;
use sw_regmap::{Access, AddressStep, AddressWidth, ByteOrder, ChipMap, ChipRegister, ChipScale, ChipValue, DECIMALS_MAX, RegisterWidth};

/// Most digits of a number typed into the form.
const DIGITS_MAX: usize = 9;
/// How many digits more than one step of the raw value needs a value may get, where they make it exact.
const EXACT_DIGITS_MAX: u32 = 3;

/// What a person typed of the register to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) name: String,
    pub(crate) order: ByteOrder,
    pub(crate) signed: bool,
    /// What the raw number is divided by: "340", "16.4".
    pub(crate) divide: String,
    /// What is added then: "36.53".
    pub(crate) plus: String,
    pub(crate) unit: String,
    pub(crate) access: Access,
    /// The name of the map it goes into.
    pub(crate) map: String,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            name: String::new(),
            order: ByteOrder::HighFirst,
            signed: false,
            divide: "1".to_owned(),
            plus: "0".to_owned(),
            unit: String::new(),
            access: Access::Read,
            map: String::new(),
        }
    }
}

impl Form {
    /// The register the form makes of `picked`, its name as typed: it may be empty yet.
    ///
    /// # Errors
    ///
    /// Which field is none, or why the stretch is no register.
    pub(crate) fn register(&self, picked: &Picked) -> Result<ChipRegister, String> {
        let step = step_of(picked.width);
        if step == AddressStep::Register && !picked.stretch.is_one() {
            return Err("Pick one register: each address of this chip holds a register of its own".to_owned());
        }
        Ok(ChipRegister {
            name: self.name.trim().to_owned().into(),
            address: picked.stretch.first,
            width: picked.stretch.as_one(picked.width).ok_or("A register is at most four bytes wide")?,
            order: self.order,
            access: self.access,
            description: "".into(),
            value: ChipValue::Number(self.scale()?),
        })
    }

    /// The value of `picked` in the form of the register: "-1.024 g".
    ///
    /// # Errors
    ///
    /// As [Self::register].
    pub(crate) fn reads_as(&self, picked: &Picked) -> Result<String, String> {
        let register = self.register(picked)?;
        let raw = register.from_bus(&picked.data).ok_or("The bytes do not fit the register")?;
        Ok(register.text(raw))
    }

    /// The scale: the raw number divided, then the offset added, with as many digits as one step of the raw number
    /// needs.
    fn scale(&self) -> Result<ChipScale, String> {
        let divide = Decimal::parse(&self.divide).map_err(|why| format!("The divisor: {why}"))?;
        let plus = Decimal::parse(&self.plus).map_err(|why| format!("The offset: {why}"))?;
        if divide.digits <= 0 {
            return Err("The divisor is a number above 0".to_owned());
        }
        let decimals = divide.decimals_of_a_step().max(plus.decimals);
        let too_long = || "The divisor and the offset have too many digits together".to_owned();
        let shifted = |number: i64, places: u32| 10_i64.checked_pow(places).and_then(|by| number.checked_mul(by));
        let whole = |number: Option<i64>| number.and_then(|number| i32::try_from(number).ok()).ok_or_else(too_long);
        Ok(ChipScale {
            signed: self.signed,
            times: whole(shifted(1, decimals + divide.decimals))?,
            divide: u32::try_from(divide.digits).map_err(|why| format!("The divisor: {why}"))?,
            plus: whole(shifted(plus.digits, decimals - plus.decimals))?,
            decimals: u8::try_from(decimals).ok().filter(|decimals| *decimals <= DECIMALS_MAX).ok_or_else(too_long)?,
            unit: self.unit.trim().to_owned().into(),
        })
    }

    /// The id of the map the form names, as [id_of] makes it.
    ///
    /// # Errors
    ///
    /// Why the name makes none.
    pub(crate) fn map_id(&self) -> Result<String, String> {
        id_of(&self.map)
    }

    /// `map`, or a new one under the id `id`, with the register of `picked` in it.
    ///
    /// # Errors
    ///
    /// Why the register cannot be in the map: a name or an address that is taken, or one outside a limit.
    pub(crate) fn added_to(&self, map: Option<&ChipMap>, id: &str, picked: &Picked) -> Result<ChipMap, String> {
        let register = self.register(picked)?;
        if register.name.is_empty() {
            return Err("Type a name for these bytes first".to_owned());
        }
        let mut map = map.cloned().unwrap_or_else(|| self.new_map(id, picked));
        fits(&map, &register, picked.width)?;
        let at = map.registers.partition_point(|other| other.address < register.address);
        map.registers.insert(at, register);
        map.check_limits().map_err(|why| format!("The map would not hold: {why}"))?;
        Ok(map)
    }

    fn new_map(&self, id: &str, picked: &Picked) -> ChipMap {
        ChipMap {
            id: id.to_owned().into(),
            chip: self.map.trim().to_owned().into(),
            description: format!("Named by hand from the chip at {}", picked.chip.text()).into(),
            // where the chip stands on this bus does not say what its maker gave it
            address: None,
            register_address: AddressWidth::One,
            step: step_of(picked.width),
            check: None,
            registers: Vec::new(),
            groups: Vec::new(),
        }
    }
}

/// The id of the map a person calls `name`, which is also its file's name: "My motion sensor" is `my-motion-sensor`.
///
/// # Errors
///
/// Why the name makes none.
pub(crate) fn id_of(name: &str) -> Result<String, String> {
    let splits = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    let words = name.split(splits).filter(|word| !word.is_empty());
    let id = words.map(str::to_ascii_lowercase).collect::<Vec<_>>().join("-");
    if id.is_empty() {
        return Err("Name the map with letters from a to z or digits: its file is called after it".to_owned());
    }
    if id.len() > ID_MAX {
        return Err(format!("The name of the map is too long: at most {ID_MAX} characters"));
    }
    Ok(id)
}

/// What the next address of a chip stands for whose addresses hold `width` each.
const fn step_of(width: RegisterWidth) -> AddressStep {
    match width {
        RegisterWidth::One => AddressStep::Byte,
        RegisterWidth::Two | RegisterWidth::Three | RegisterWidth::Four => AddressStep::Register,
    }
}

/// Whether `map` has room for `register` of a chip whose addresses hold `width` each.
fn fits(map: &ChipMap, register: &ChipRegister, width: RegisterWidth) -> Result<(), String> {
    if map.register_address != AddressWidth::One || map.step != step_of(width) {
        return Err(format!("The map {} counts its addresses in another way than this grid", map.chip));
    }
    if let Some(other) = map.named(&register.name) {
        return Err(format!("The map has a register {} at 0x{:02X} already", other.name, other.address));
    }
    let mut takes = register.address..register.address.saturating_add(map.addresses_of(register));
    match takes.find_map(|address| Some((address, named_at(map, address)?))) {
        Some((address, other)) => Err(format!("0x{address:02X} belongs to {} already", other.name)),
        None => Ok(()),
    }
}

/// A decimal number as a person types it, exact: 16.4 is 164 with one digit after the point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Decimal {
    digits: i64,
    decimals: u32,
}

impl Decimal {
    /// The number `text` names, without the zeros at its end after the point.
    fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (is_negative, amount) = match text.strip_prefix('-') {
            Some(amount) => (true, amount),
            None => (false, text),
        };
        let (whole, after) = amount.split_once('.').unwrap_or((amount, ""));
        let after = after.trim_end_matches('0');
        let digits = format!("{whole}{after}");
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!("\"{text}\" is no number like 340 or 16.4"));
        }
        if digits.len() > DIGITS_MAX {
            return Err(format!("a number has at most {DIGITS_MAX} digits"));
        }
        let value = digits.parse::<i64>().map_err(|why| why.to_string())?;
        Ok(Self {
            digits: if is_negative { -value } else { value },
            decimals: u32::try_from(after.len()).map_err(|why| why.to_string())?,
        })
    }

    /// How many digits after the point a number divided by this one, which is above 0, needs: enough to tell one step
    /// of the raw number from the next, and up to [EXACT_DIGITS_MAX] more where they make it exact.
    fn decimals_of_a_step(self) -> u32 {
        // one step is 10^decimals / digits; both are at most 10^9, so the powers stay below 10^22
        let shifted = |places: u32| 10_i128.pow(places + self.decimals);
        let divide = i128::from(self.digits);
        let tells = (0..).find(|places| shifted(*places) >= divide).unwrap_or_default();
        (tells..=tells + EXACT_DIGITS_MAX).find(|places| shifted(*places) % divide == 0).unwrap_or(tells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Stretch;
    use sw_i2c::ChipAddress;

    fn picked(first: u16, data: &[u8]) -> Picked {
        let after = u16::try_from(data.len()).expect("short") - 1;
        Picked {
            chip: ChipAddress::seven(0x68).expect("7-bit"),
            stretch: Stretch { first, last: first + after },
            width: RegisterWidth::One,
            data: data.to_vec(),
        }
    }

    fn form(name: &str, divide: &str, plus: &str, unit: &str) -> Form {
        Form {
            name: name.to_owned(),
            signed: true,
            divide: divide.to_owned(),
            plus: plus.to_owned(),
            unit: unit.to_owned(),
            map: "My motion sensor".to_owned(),
            ..Form::default()
        }
    }

    #[test]
    fn a_value_reads_with_its_divisor_its_offset_and_its_unit() {
        let reads = |divide, plus, data: &[u8]| form("", divide, plus, "u").reads_as(&picked(0x41, data));
        assert_eq!(reads("1", "0", &[0xff, 0xfe]).as_deref(), Ok("-2 u"));
        // the temperature of an MPU-6050: -3392 / 340 + 36.53
        assert_eq!(reads("340", "36.53", &[0xf2, 0xc0]).as_deref(), Ok("26.554 u"));
        assert_eq!(reads("16.4", "0", &[0x00, 0xa4]).as_deref(), Ok("10.00 u"));
        assert_eq!(reads("0.8", "-1", &[0x00, 0x01]).as_deref(), Ok("0.25 u"), "a divisor below 1 multiplies");
        assert_eq!(reads("16", "0", &[0x01]).as_deref(), Ok("0.0625 u"), "exact where a few digits more make it so");
        let low_first = Form { order: ByteOrder::LowFirst, ..form("", "1", "0", "") };
        assert_eq!(low_first.reads_as(&picked(0, &[0x01, 0x02])).as_deref(), Ok("513"));
    }

    #[test]
    fn a_number_that_is_none_says_which_field_it_is_in() {
        let refused = |divide, plus| form("", divide, plus, "").reads_as(&picked(0, &[1])).expect_err("no number");
        assert_eq!(refused("0", "0"), "The divisor is a number above 0");
        assert_eq!(refused("-2", "0"), "The divisor is a number above 0");
        assert!(refused("", "0").starts_with("The divisor: "));
        assert!(refused("1", "1.2.3").starts_with("The offset: "));
        assert!(refused("1", ".").starts_with("The offset: "));
        assert!(refused("1234567890", "0").contains("at most 9 digits"));
        assert!(refused("1", "0.123456789").contains("at most 9 digits"));
        assert!(refused("999999999", "99999999").contains("too many digits together"));
    }

    #[test]
    fn a_map_is_called_after_its_name() {
        assert_eq!(id_of("My motion sensor").as_deref(), Ok("my-motion-sensor"));
        assert_eq!(id_of(" ../Chip 0x68! ").as_deref(), Ok("chip-0x68"), "no way out of the folder");
        assert_eq!(id_of("my_supply-2").as_deref(), Ok("my_supply-2"), "an id names itself");
        assert!(id_of("  ").is_err());
        assert!(id_of("датчик").is_err());
        assert!(id_of(&"x".repeat(ID_MAX + 1)).is_err());
    }

    #[test]
    fn the_first_name_makes_the_map_and_the_next_one_goes_into_it() {
        let first = form("Accel Y", "16384", "0", "g");
        let map = first.added_to(None, "my-motion-sensor", &picked(0x3d, &[0, 0])).expect("a new map");
        assert_eq!((&*map.id, &*map.chip, map.address), ("my-motion-sensor", "My motion sensor", None));
        let second = form("Accel X", "16384", "0", "g");
        let map = second.added_to(Some(&map), "my-motion-sensor", &picked(0x3b, &[0, 0])).expect("room for it");
        let names: Vec<_> = map.registers.iter().map(|register| &*register.name).collect();
        assert_eq!(names, ["Accel X", "Accel Y"], "by rising address");

        let refused = |name: &str, first, data: &[u8]| {
            let form = form(name, "1", "0", "");
            form.added_to(Some(&map), "my-motion-sensor", &picked(first, data)).expect_err("it is taken")
        };
        assert_eq!(refused("Accel X", 0x43, &[0]), "The map has a register Accel X at 0x3B already");
        assert_eq!(refused("Other", 0x3c, &[0]), "0x3C belongs to Accel X already");
        assert_eq!(refused("Other", 0x3a, &[0, 0]), "0x3B belongs to Accel X already", "also from below");
        assert_eq!(refused(" ", 0x43, &[0]), "Type a name for these bytes first");
        assert!(refused(&"x".repeat(65), 0x43, &[0]).contains("a text is too long"));
    }

    #[test]
    fn a_register_of_two_bytes_at_one_address_is_named_alone() {
        let form = form("Bus Voltage", "800", "0", "V");
        let one = Picked { width: RegisterWidth::Two, ..picked(2, &[0x10]) };
        let one = Picked { data: vec![0x10, 0x00], ..one };
        let map = form.added_to(None, "supply", &one).expect("a new map");
        assert_eq!((map.step, map.registers[0].width), (AddressStep::Register, RegisterWidth::Two));
        let two = Picked { width: RegisterWidth::Two, ..picked(2, &[0, 0]) };
        assert!(form.added_to(None, "supply", &two).is_err_and(|why| why.starts_with("Pick one register")));
        assert!(
            form.added_to(Some(&map), "supply", &picked(8, &[0])).is_err_and(|why| why.contains("another way")),
            "a map of such registers takes none of a chip that counts bytes"
        );
    }
}
