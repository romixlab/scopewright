//! A small writer of GHW files, and files made with it.

/// Which byte of a number comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Little,
    Big,
}

/// The kinds of types, scopes and signals that the files here have.
pub const ENUM: u8 = 23;
pub const WHOLE: u8 = 25;
pub const REAL: u8 = 27;
pub const ARRAY: u8 = 31;
pub const RECORD: u8 = 32;
pub const PART_ARRAY: u8 = 35;
pub const INSTANCE: u8 = 6;
pub const GENERATE_FOR: u8 = 5;
pub const PROCESS: u8 = 13;
const DESIGN: u8 = 1;
const LEAVE: u8 = 15;
const SIGNAL: u8 = 16;
/// The bit of a range that falls.
pub const FALLS: u8 = 0x80;

/// A number in groups of seven bits, the lowest first.
pub fn varint(mut number: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while number > 0x7f {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
    bytes
}

/// Such a number with a sign.
pub fn signed(mut number: i64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while !(-64..64).contains(&number) {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8 & 0x7f);
    bytes
}

/// What a file is made of.
#[derive(Debug)]
pub struct File {
    order: Order,
    texts: Vec<String>,
    types: Vec<Vec<u8>>,
    entries: Vec<u8>,
    values: Vec<u8>,
}

impl File {
    pub fn new(order: Order) -> Self {
        Self {
            order,
            texts: Vec::new(),
            types: Vec::new(),
            entries: Vec::new(),
            values: Vec::new(),
        }
    }

    /// The number of `text`.
    pub fn text(&mut self, text: &str) -> Vec<u8> {
        let known = self.texts.iter().position(|known| known == text);
        let place = known.unwrap_or_else(|| {
            self.texts.push(text.to_owned());
            self.texts.len() - 1
        });
        varint(place as u64 + 1)
    }

    /// Adds a type without a name, which has the `rest` behind that. Its number.
    pub fn ty(&mut self, kind: u8, rest: &[u8]) -> u8 {
        self.types.push([&[kind, 0][..], rest].concat());
        u8::try_from(self.types.len()).expect("a file here has few types")
    }

    /// Adds a type with these `literals`.
    pub fn literals(&mut self, literals: &[&str]) -> u8 {
        let mut rest = varint(literals.len() as u64);
        literals.iter().for_each(|literal| rest.extend(self.text(literal)));
        self.ty(ENUM, &rest)
    }

    /// Goes into a scope of this `kind`, which has the `rest` behind its name.
    pub fn enter(&mut self, kind: u8, name: &str, rest: &[u8]) {
        let name = self.text(name);
        self.entries.extend([&[kind][..], &name, rest].concat());
    }

    /// Goes out of a scope.
    pub fn leave(&mut self) {
        self.entries.push(LEAVE);
    }

    /// Adds a signal of the type `ty` whose scalars have these `numbers`.
    pub fn signal(&mut self, name: &str, ty: u8, numbers: impl IntoIterator<Item = u64>) {
        self.enter(SIGNAL, name, &[ty]);
        numbers.into_iter().for_each(|number| self.entries.extend(varint(number)));
    }

    /// Adds all `values` at the `time`.
    pub fn all_at(&mut self, time: i64, values: &[u8]) {
        let time = self.long(time);
        self.values.extend([&b"SNP\0\0\0\0\0"[..], &time, values, b"ESN\0"].concat());
    }

    /// Adds changes from the `time` on: how much later each is than the one before, and its changes, by how many numbers each
    /// is behind the last one.
    pub fn changes(&mut self, time: i64, cycles: &[(i64, &[(u64, &[u8])])]) {
        let time = self.long(time);
        self.values.extend([&b"CYC\0"[..], &time].concat());
        for (place, (later, changes)) in cycles.iter().enumerate() {
            if place > 0 {
                self.values.extend(signed(*later));
            }
            for (more, value) in *changes {
                self.values.extend([&varint(*more)[..], value].concat());
            }
            self.values.push(0);
        }
        self.values.extend([&signed(-1)[..], b"ECY\0"].concat());
    }

    fn long(&self, number: i64) -> [u8; 8] {
        match self.order {
            Order::Little => number.to_le_bytes(),
            Order::Big => number.to_be_bytes(),
        }
    }

    fn count(&self, count: usize) -> [u8; 4] {
        let count = i32::try_from(count).expect("a file here is small");
        match self.order {
            Order::Little => count.to_le_bytes(),
            Order::Big => count.to_be_bytes(),
        }
    }

    /// A real number as the file has it.
    pub fn real(&self, number: f64) -> [u8; 8] {
        self.long(number.to_bits().cast_signed())
    }

    /// The bytes of the file.
    pub fn finish(&self) -> Vec<u8> {
        let order = if self.order == Order::Little { 1 } else { 2 };
        let mut file = [&b"GHDLwave\n"[..], &[16, 0, 1, order, 4, 1, 0]].concat();
        let size: usize = self.texts.iter().map(String::len).sum();
        file.extend([&b"STR\0\0\0\0\0"[..], &self.count(self.texts.len()), &self.count(size)].concat());
        let mut last = "";
        for (place, text) in self.texts.iter().enumerate() {
            let next = self.texts.get(place + 1).map_or("", String::as_str);
            file.extend_from_slice(&text.as_bytes()[shared(last, text)..]);
            file.push(u8::try_from(shared(text, next)).expect("it fits five bits"));
            last = text;
        }
        file.extend(
            [
                &b"EOS\0TYP\0\0\0\0\0"[..],
                &self.count(self.types.len()),
                &self.types.concat(),
                &[0],
            ]
            .concat(),
        );
        // the type with the number 1 is the one that all know as std_ulogic
        file.extend_from_slice(b"WKT\0\0\0\0\0\x03\x01\0");
        // the counts of scopes, signals and numbers are read over
        file.extend([&b"HIE\0\0\0\0\0"[..], &[0; 12], &self.entries, b"\0EOH\0"].concat());
        file.extend_from_slice(&self.values);
        file.extend(
            [
                &b"DIR\0\0\0\0\0"[..],
                &self.count(0),
                b"EOD\0TAI\0\0\0\0\0",
                &self.count(file.len()),
            ]
            .concat(),
        );
        file
    }
}

/// How many letters `next` begins with as `text` does, as far as five bits count.
fn shared(text: &str, next: &str) -> usize {
    text.bytes().zip(next.bytes()).take_while(|(one, other)| one == other).count().min(31)
}

/// The levels of `std_ulogic` in its order.
const LEVELS: [&str; 9] = ["'U'", "'X'", "'0'", "'1'", "'Z'", "'W'", "'L'", "'H'", "'-'"];
/// The places of some of them.
pub const X: u8 = 1;
pub const LOW: u8 = 2;
pub const HIGH: u8 = 3;

/// A file with the types `std_ulogic`, `integer` and a vector of eight bits, which have the numbers 1, 2 and 4.
pub fn with_types(order: Order) -> File {
    let mut file = File::new(order);
    let level = file.literals(&LEVELS);
    let integer = file.ty(WHOLE, &[]);
    let vector = file.ty(ARRAY, &[level, 1, integer]);
    file.ty(PART_ARRAY, &[vector, WHOLE | FALLS, 7, 0]);
    file
}

/// Every kind of signal, scopes in scopes, a second name, the nine levels, and values all at a time and one by one.
pub fn all(order: Order) -> Vec<u8> {
    let mut file = with_types(order);
    let real = file.ty(REAL, &[]);
    let state = file.literals(&["idle", "run"]);
    let fields = [vec![2], file.text("valid"), vec![1], file.text("data"), vec![4]].concat();
    let record = file.ty(RECORD, &fields);
    let boolean = file.literals(&["false", "true"]);
    file.enter(DESIGN, "top", &[]);
    file.signal("clk", 1, [1]);
    file.signal("bus", 4, 2..=9);
    file.enter(INSTANCE, "cpu", &[]);
    file.signal("clk", 1, [1]);
    file.signal("u", real, [10]);
    file.signal("state", state, [11]);
    file.signal("r", record, 12..=20);
    file.signal("n", 2, [21]);
    file.signal("go", boolean, [22]);
    file.enter(GENERATE_FOR, "g", &[2, 3]);
    file.signal("b", 1, [23]);
    file.leave();
    file.enter(PROCESS, "p", &[]);
    file.leave();
    file.leave();
    let (half, large) = (file.real(1.5), file.real(-2e3));
    let values = [&[LOW][..], &[X; 8], &half, &[0, LOW], &[HIGH; 8], &signed(-70), &[0, 0]].concat();
    file.all_at(0, &values);
    // at 1.0005 ns the clock and the bus, at 2 ns the clock, the real, the state and the last bit of the record
    let bus: [&[u8]; 8] = [&[2], &[3], &[4], &[1], &[6], &[7], &[5], &[8]];
    let mut first: Vec<(u64, &[u8])> = vec![(1, &[HIGH])];
    first.extend(bus.map(|level| (1, level)));
    let second: [(u64, &[u8]); 4] = [(1, &[LOW]), (9, &large), (1, &[1]), (9, &[LOW])];
    file.changes(0, &[(0, &[]), (1_000_500, &first), (999_500, &second)]);
    file.all_at(
        3_000_000,
        &[
            &[HIGH][..],
            &[LOW; 8],
            &large,
            &[1, LOW],
            &[HIGH; 7],
            &[LOW],
            &signed(700),
            &[1, HIGH],
        ]
        .concat(),
    );
    file.finish()
}

/// A bit with two names, a vector and a number, which change at whole nanoseconds.
pub fn whole() -> Vec<u8> {
    let mut file = with_types(Order::Little);
    file.enter(DESIGN, "top", &[]);
    file.signal("clk", 1, [1]);
    file.signal("bus", 4, 2..=9);
    file.signal("n", 2, [10]);
    file.enter(INSTANCE, "cpu", &[]);
    file.signal("clk", 1, [1]);
    file.leave();
    file.leave();
    file.all_at(0, &[&[LOW][..], &[X; 8], &signed(-70)].concat());
    file.changes(5_000_000, &[(0, &[(1, &[HIGH])]), (7_000_000, &[(1, &[LOW]), (8, &[8])])]);
    file.finish()
}

/// An array of two vectors, and a signal with the numbers of one of them.
pub fn memory() -> Vec<u8> {
    let mut file = with_types(Order::Little);
    let words = file.ty(ARRAY, &[4, 1, 2]);
    let memory = file.ty(PART_ARRAY, &[words, WHOLE, 0, 1]);
    file.signal("m", memory, 1..=16);
    file.signal("second", 4, 9..=16);
    file.all_at(5, &[[LOW; 8], [HIGH; 8]].concat());
    file.changes(5, &[(0, &[(16, &[LOW])])]);
    file.finish()
}
