//! What the editor knows of each register, and the reads and writes it asks for, one at a time.

use std::collections::{BTreeMap, VecDeque};
use sw_regmap::{Access, Register, RegisterMap};
use ve_device::State;

/// The registers of one chip: what was read of them, and the change a person makes to the one picked.
pub struct RegisterEditor {
    pub(crate) map: &'static RegisterMap,
    reach: Reach,
    /// What is known of each register, by its address.
    held: BTreeMap<u8, Held>,
    /// The steps not sent yet, oldest first; at most one per register of the map.
    waiting: VecDeque<Step>,
    /// The step sent and not answered, with its ticket.
    under_way: Option<(u64, Step)>,
    /// The ticket of the last step sent.
    ticket: u64,
    /// The register whose fields show.
    pub(crate) picked: Option<&'static Register>,
    /// The value to write to the register picked, once the person changed it.
    pub(crate) draft: Option<u16>,
    /// Why the value typed last is none.
    pub(crate) mistyped: Option<String>,
}

/// Whether the chip can be asked now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reach {
    /// It can.
    #[default]
    Ready,
    /// Not now, for this reason; what was read still holds.
    NotNow(String),
    /// Its bus is away, for this reason; what was read may no longer hold.
    Gone(String),
}

/// A transfer the editor asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterRequest {
    /// Names the request in [RegisterEditor::answered].
    pub ticket: u64,
    /// The bytes to write: the register's address, then its new value if it is written.
    pub write: Vec<u8>,
    /// How many bytes to read after a repeated start; `None` for a write.
    pub read: Option<usize>,
}

/// What is known of a register.
#[derive(Debug, Default)]
struct Held {
    /// Its value as last read.
    raw: Option<u16>,
    /// Whether the chip may hold another value by now.
    is_old: bool,
    /// Why the last read or write of it failed.
    refused: Option<String>,
}

/// A read or a write of one register.
#[derive(Debug, Clone, Copy)]
struct Step {
    register: &'static Register,
    /// The value to write; `None` for a read.
    write: Option<u16>,
}

impl RegisterEditor {
    /// The editor of the chip `map` describes, with nothing read yet.
    pub fn new(map: &'static RegisterMap) -> Self {
        Self {
            map,
            reach: Reach::Ready,
            held: BTreeMap::new(),
            waiting: VecDeque::new(),
            under_way: None,
            ticket: 0,
            picked: map.registers.first(),
            draft: None,
            mistyped: None,
        }
    }

    /// The register map of the chip.
    pub const fn map(&self) -> &'static RegisterMap {
        self.map
    }

    /// The 7-bit I2C address the chip leaves the factory with.
    pub const fn address(&self) -> u8 {
        self.map.address
    }

    /// Forgets what was read and asked: another chip is meant from now on.
    pub fn forget(&mut self) {
        self.held.clear();
        self.waiting.clear();
        self.under_way = None;
        self.edit(None);
    }

    /// Says whether the chip can be asked now; the panel says it every frame.
    pub fn set_reach(&mut self, reach: Reach) {
        if reach != Reach::Ready {
            self.waiting.clear();
        }
        if matches!(reach, Reach::Gone(_)) {
            for held in self.held.values_mut() {
                held.is_old = true;
            }
        }
        self.reach = reach;
    }

    /// The next transfer to send; `None` while one is under way or none is wanted.
    pub fn take_request(&mut self) -> Option<RegisterRequest> {
        if self.under_way.is_some() || self.reach != Reach::Ready {
            return None;
        }
        let step = self.waiting.pop_front()?;
        self.ticket = self.ticket.saturating_add(1);
        self.under_way = Some((self.ticket, step));
        let mut write = vec![step.register.address];
        let read = match step.write {
            Some(raw) => {
                write.extend(step.register.to_bus(raw));
                None
            }
            None => Some(step.register.width.takes()),
        };
        Some(RegisterRequest { ticket: self.ticket, write, read })
    }

    /// Takes the answer to the request `ticket`: the bytes read, none for a write, or why it failed.
    pub fn answered(&mut self, ticket: u64, answer: Result<Vec<u8>, String>) {
        let Some((_, step)) = self.under_way.take_if(|(sent, _)| *sent == ticket) else {
            return;
        };
        let held = self.held.entry(step.register.address).or_default();
        // from a write on, only a read says what the register holds
        held.is_old |= step.write.is_some();
        match (step.write, answer) {
            (Some(_), Err(why)) => held.refused = Some(format!("not written: {why}")),
            (None, Err(why)) => held.refused = Some(format!("not read: {why}")),
            (Some(_), Ok(_)) => {
                self.waiting.push_front(Step { write: None, ..step });
                if self.is_picked(step.register) {
                    self.edit(None);
                }
            }
            (None, Ok(data)) => match step.register.from_bus(&data) {
                Some(raw) => *held = Held { raw: Some(raw), ..Held::default() },
                None => held.refused = Some(format!("not read: the chip answered {} bytes", data.len())),
            },
        }
    }

    /// Says that no request waits for an answer any more: one still under way got none.
    pub fn lost(&mut self) {
        if let Some((ticket, _)) = self.under_way {
            self.answered(ticket, Err("no answer came".to_owned()));
        }
    }

    /// Asks for a read of `register`, unless it waits for one already.
    pub(crate) fn read(&mut self, register: &'static Register) {
        self.ask(Step { register, write: None });
    }

    /// Asks for a read of every register.
    pub(crate) fn read_all(&mut self) {
        for register in self.map.registers {
            self.read(register);
        }
    }

    /// Asks for a write of `raw` to `register`.
    pub(crate) fn write(&mut self, register: &'static Register, raw: u16) {
        self.ask(Step { register, write: Some(raw) });
    }

    fn ask(&mut self, step: Step) {
        if self.step(step.register).is_none() {
            self.waiting.push_back(step);
        }
    }

    /// Shows the fields of `register`; a change not written to the one picked before is dropped.
    pub(crate) fn pick(&mut self, register: &'static Register) {
        if !self.is_picked(register) {
            self.picked = Some(register);
            self.edit(None);
        }
    }

    /// Whether the fields of `register` show.
    pub(crate) fn is_picked(&self, register: &Register) -> bool {
        self.picked.is_some_and(|picked| picked.address == register.address)
    }

    /// Makes `draft` the value to write.
    pub(crate) fn edit(&mut self, draft: Option<u16>) {
        self.draft = draft;
        self.mistyped = None;
    }

    /// The value of `register` as last read.
    pub(crate) fn raw(&self, register: &Register) -> Option<u16> {
        self.held.get(&register.address).and_then(|held| held.raw)
    }

    /// Why the last read or write of `register` failed.
    pub(crate) fn refused(&self, register: &Register) -> Option<&str> {
        self.held.get(&register.address).and_then(|held| held.refused.as_deref())
    }

    /// How many registers wait to be read or written, the one under way included.
    pub(crate) fn left(&self) -> usize {
        self.waiting.len() + usize::from(self.under_way.is_some())
    }

    /// The value a write starts from: the one read without its reserved bits, or no bit for a register whose written
    /// bits are cleared.
    pub(crate) fn start(&self, register: &Register) -> Option<u16> {
        self.raw(register).map(|raw| {
            if register.access == Access::ClearBits {
                0
            } else {
                raw & register.known_bits()
            }
        })
    }

    /// The step of `register` that is under way or waits.
    fn step(&self, register: &Register) -> Option<Step> {
        let under_way = self.under_way.iter().map(|(_, step)| step);
        under_way.chain(&self.waiting).find(|step| step.register.address == register.address).copied()
    }

    /// The state of the chip as a whole.
    pub(crate) fn chip_state(&self) -> State {
        match &self.reach {
            Reach::Ready => State::Ready,
            Reach::NotNow(why) => State::not_now(why.as_str()),
            Reach::Gone(why) => State::gone(why.as_str()),
        }
    }

    /// The state of what asks for `register`.
    pub(crate) fn control_state(&self, register: &Register) -> State {
        match self.step(register) {
            Some(Step { write: Some(_), .. }) => State::busy("writing"),
            Some(Step { write: None, .. }) => State::busy("reading"),
            None => self.chip_state(),
        }
    }

    /// The state of the value of `register`.
    pub(crate) fn value_state(&self, register: &Register) -> State {
        if let busy @ State::Busy { .. } = self.control_state(register) {
            return busy;
        }
        let held = self.held.get(&register.address);
        if let Some(why) = held.and_then(|held| held.refused.as_deref()) {
            return State::refused(why);
        }
        match (held.filter(|held| held.raw.is_some()), &self.reach) {
            (None, _) => State::unread("Not read yet: press Read"),
            (Some(_), Reach::Gone(why)) => State::gone(why.as_str()),
            (Some(held), _) if held.is_old => State::gone("This may have changed since it was read: press Read"),
            (Some(_), _) => State::Ready,
        }
    }

    /// The state of what edits `register`: a change starts from a value just read.
    pub(crate) fn edit_state(&self, register: &Register) -> State {
        if register.access == Access::Read {
            return State::not_now("The chip only lets this register be read");
        }
        match (self.control_state(register), self.held.get(&register.address)) {
            (State::Ready, Some(Held { raw: Some(_), is_old: false, .. })) => State::Ready,
            (State::Ready, _) => State::not_now("Read the register first"),
            (state, _) => state,
        }
    }

    /// The state of Write: something to write is needed too.
    pub(crate) fn write_state(&self, register: &Register) -> State {
        match self.edit_state(register) {
            State::Ready if self.draft.is_none_or(|draft| Some(draft) == self.start(register)) => {
                State::not_now(if register.access == Access::ClearBits {
                    "Tick the bits to clear first"
                } else {
                    "Change the value first"
                })
            }
            state => state,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Reach, RegisterEditor};
    use sw_regmap::{BQ769X2, Register};
    use ve_device::State;

    fn register(address: u8) -> &'static Register {
        BQ769X2.register(address).expect("a register of the map")
    }

    /// Reads the register at `address`, which answers `data`.
    fn read(editor: &mut RegisterEditor, address: u8, data: &[u8]) {
        editor.read(register(address));
        let request = editor.take_request().expect("a read");
        editor.answered(request.ticket, Ok(data.to_vec()));
    }

    #[test]
    fn a_read_shows_its_value_only_once_answered() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        let cell = register(0x14);
        assert!(matches!(editor.value_state(cell), State::Unread(_)));
        editor.read(cell);
        let request = editor.take_request().expect("a read");
        assert_eq!((request.write, request.read), (vec![0x14], Some(2)));
        assert!(matches!(editor.value_state(cell), State::Busy { .. }));
        assert_eq!(editor.raw(cell), None);
        editor.answered(request.ticket, Ok(vec![0x74, 0x0e]));
        assert_eq!(editor.raw(cell), Some(0x0e74));
        assert_eq!(editor.value_state(cell), State::Ready);
    }

    #[test]
    fn one_request_is_under_way_at_a_time() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        editor.read_all();
        editor.read_all();
        assert_eq!(editor.left(), BQ769X2.registers.len(), "each register waits once");
        let first = editor.take_request().expect("the first");
        assert_eq!(editor.take_request(), None);
        editor.answered(first.ticket, Ok(vec![0, 0]));
        assert!(editor.take_request().is_some());
    }

    #[test]
    fn a_write_is_read_back_before_it_shows() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        let enable = register(0x66);
        read(&mut editor, 0x66, &[0x00, 0xf8]);
        editor.write(enable, 0xf804);
        let write = editor.take_request().expect("the write");
        assert_eq!((write.write, write.read), (vec![0x66, 0x04, 0xf8], None));
        editor.answered(write.ticket, Ok(Vec::new()));
        assert_eq!(editor.raw(enable), Some(0xf800), "the chip has not said the new value");
        let back = editor.take_request().expect("the read back");
        assert_eq!((back.write, back.read), (vec![0x66], Some(2)));
        editor.answered(back.ticket, Ok(vec![0x04, 0xf8]));
        assert_eq!(editor.raw(enable), Some(0xf804));
    }

    #[test]
    fn a_refused_write_keeps_the_change_and_says_why() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        let enable = register(0x66);
        read(&mut editor, 0x66, &[0x00, 0xf8]);
        editor.pick(enable);
        editor.edit(Some(1));
        editor.write(enable, 1);
        let write = editor.take_request().expect("the write");
        editor.answered(write.ticket, Err("NACK on byte 1".to_owned()));
        assert_eq!(editor.refused(enable), Some("not written: NACK on byte 1"));
        assert_eq!(editor.draft, Some(1));
        assert_eq!(editor.take_request(), None, "nothing to read back");
        assert_eq!(editor.write_state(enable), State::not_now("Read the register first"));
    }

    #[test]
    fn a_request_without_an_answer_fails() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        editor.read(register(0x14));
        assert!(editor.take_request().is_some());
        editor.lost();
        assert_eq!(editor.refused(register(0x14)), Some("not read: no answer came"));
        assert_eq!(editor.left(), 0);
    }

    #[test]
    fn a_bus_that_left_keeps_the_values_grey_until_read_again() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        let cell = register(0x14);
        read(&mut editor, 0x14, &[0x74, 0x0e]);
        editor.read_all();
        editor.set_reach(Reach::Gone("No device is connected".to_owned()));
        assert_eq!(editor.left(), 0, "nothing waits for a bus that is away");
        assert_eq!(editor.value_state(cell), State::gone("No device is connected"));
        editor.set_reach(Reach::Ready);
        assert!(matches!(editor.value_state(cell), State::Gone(_)), "the chip may have restarted");
        read(&mut editor, 0x14, &[0x75, 0x0e]);
        assert_eq!(editor.value_state(cell), State::Ready);
    }

    #[test]
    fn an_answer_for_the_chip_before_is_dropped() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        editor.read(register(0x14));
        let request = editor.take_request().expect("a read");
        editor.forget();
        editor.answered(request.ticket, Ok(vec![0x74, 0x0e]));
        assert_eq!(editor.raw(register(0x14)), None);
    }

    #[test]
    fn bits_to_clear_start_from_none() {
        let mut editor = RegisterEditor::new(&BQ769X2);
        let status = register(0x62);
        read(&mut editor, 0x62, &[0x82, 0x00]);
        assert_eq!(editor.start(status), Some(0));
        assert_eq!(editor.write_state(status), State::not_now("Tick the bits to clear first"));
        editor.edit(Some(0x80));
        assert_eq!(editor.write_state(status), State::Ready);
        assert!(matches!(editor.write_state(register(0x14)), State::NotNow(_)), "only read");
    }
}
