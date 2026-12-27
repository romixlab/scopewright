//! What the editor knows of each register, and the reads and writes it asks for, one transfer at a time.

use crate::steps::{Step, Steps, cut};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_regmap::{Access, ChipMap, ChipRegister};
use ve_device::State;

/// The registers of one chip: what was read of them, and the change a person makes to the one picked.
pub struct RegisterEditor {
    map: Arc<ChipMap>,
    /// The registers as the list shows them.
    pub(crate) shelves: Arc<[Shelf]>,
    reach: Reach,
    /// What is known of each register, by its address.
    held: BTreeMap<u16, Held>,
    steps: Steps,
    /// The address of the register whose fields show; none before the person picked one.
    picked: Option<u16>,
    /// The value to write to the register picked, once the person changed it.
    pub(crate) draft: Option<u32>,
    /// Why the value typed last is none.
    pub(crate) mistyped: Option<String>,
    /// What a register's name or address must have to be in the list.
    pub(crate) filter: String,
    /// The groups a person folded or unfolded, by their place among the groups.
    folds: BTreeMap<usize, bool>,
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
    /// How many bytes to read after a repeated start, at most 32: one register, or several that follow each other.
    /// `None` for a write.
    pub read: Option<usize>,
}

/// A stretch of the list: the registers of a group, or the ones in no group.
#[derive(Debug)]
pub(crate) struct Shelf {
    /// What stands over it.
    pub title: String,
    /// Their places in the map.
    pub places: Vec<usize>,
}

/// What is known of a register.
#[derive(Debug, Default)]
struct Held {
    /// Its value as last read.
    raw: Option<u32>,
    /// Whether the chip may hold another value by now.
    is_old: bool,
    /// Why the last read or write of it failed.
    refused: Option<String>,
}

impl RegisterEditor {
    /// The editor of the chip `map` describes, with nothing read yet and no register picked.
    pub fn new(map: Arc<ChipMap>) -> Self {
        Self {
            shelves: shelves(&map).into(),
            map,
            reach: Reach::Ready,
            held: BTreeMap::new(),
            steps: Steps::default(),
            picked: None,
            draft: None,
            mistyped: None,
            filter: String::new(),
            folds: BTreeMap::new(),
        }
    }

    /// The register map of the chip.
    pub const fn map(&self) -> &Arc<ChipMap> {
        &self.map
    }

    /// The 7-bit I2C address the chip leaves the factory with, where its map names one.
    pub fn address(&self) -> Option<u8> {
        self.map.address
    }

    /// The register whose detail shows; `None` before the person picked one.
    pub fn picked(&self) -> Option<&ChipRegister> {
        self.map.register(self.picked?)
    }

    /// Forgets what was read and asked: another chip is meant from now on.
    pub fn forget(&mut self) {
        self.held.clear();
        self.steps.drop_waiting();
        self.steps.end_any();
        self.edit(None);
    }

    /// Says whether the chip can be asked now; the panel says it every frame.
    pub fn set_reach(&mut self, reach: Reach) {
        if reach != Reach::Ready {
            self.steps.drop_waiting();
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
        if self.reach != Reach::Ready {
            return None;
        }
        let (ticket, steps) = self.steps.send(&self.map)?;
        let registers = || steps.iter().filter_map(|step| self.map.register(step.register));
        let first = registers().next()?;
        let mut write = self.map.pointer(first);
        let read = match steps.first()?.write {
            Some(raw) => {
                write.extend(first.to_bus(raw));
                None
            }
            None => Some(registers().map(|register| register.width.bytes()).sum()),
        };
        Some(RegisterRequest { ticket, write, read })
    }

    /// Takes the answer to the request `ticket`: the bytes read, none for a write, or why it failed.
    pub fn answered(&mut self, ticket: u64, answer: Result<Vec<u8>, String>) {
        let Some(steps) = self.steps.end(ticket) else {
            return;
        };
        if let [step] = *steps {
            return self.finish(step, answer);
        }
        let parts = answer.ok().and_then(|data| cut(&self.map, &steps, &data));
        let Some(parts) = parts else {
            // one register the chip refuses would hide the others: each is asked for alone, and gives its own reason
            return self.steps.again_alone(steps);
        };
        for (step, part) in steps.into_iter().zip(parts) {
            self.finish(step, Ok(part));
        }
    }

    /// Takes the answer to `step` alone.
    fn finish(&mut self, step: Step, answer: Result<Vec<u8>, String>) {
        let map = Arc::clone(&self.map);
        let Some(register) = map.register(step.register) else {
            return;
        };
        let held = self.held.entry(step.register).or_default();
        // from a write on, only a read says what the register holds
        held.is_old |= step.write.is_some();
        match (step.write, answer) {
            (Some(_), Err(why)) => held.refused = Some(format!("not written: {why}")),
            (None, Err(why)) => held.refused = Some(format!("not read: {why}")),
            (Some(_), Ok(_)) => {
                self.steps.ask_next(Step::read(register));
                if self.is_picked(register) {
                    self.edit(None);
                }
            }
            (None, Ok(data)) => match register.from_bus(&data) {
                Some(raw) => *held = Held { raw: Some(raw), ..Held::default() },
                None => held.refused = Some(format!("not read: the chip answered {} bytes", data.len())),
            },
        }
    }

    /// Says that no request waits for an answer any more: one still under way got none.
    pub fn lost(&mut self) {
        for step in self.steps.end_any() {
            self.finish(step, Err("no answer came".to_owned()));
        }
    }

    /// Whether the registers of the group `at` show: as the person chose, else those of a group something was read or
    /// picked of. All do while a filter is set, and those of a chip that has one group.
    pub(crate) fn is_open(&self, at: usize) -> bool {
        if !self.filter.trim().is_empty() || self.shelves.len() < 2 {
            return true;
        }
        let is_used = |place: &usize| {
            let register = self.map.registers.get(*place);
            register.is_some_and(|register| self.held.contains_key(&register.address) || self.is_picked(register))
        };
        let is_used = || self.shelves.get(at).is_some_and(|shelf| shelf.places.iter().any(is_used));
        self.folds.get(&at).copied().unwrap_or_else(is_used)
    }

    /// Shows or folds the registers of the group `at`.
    pub(crate) fn set_open(&mut self, at: usize, is_open: bool) {
        self.folds.insert(at, is_open);
    }

    /// Asks for a read of `register`, unless it waits for one already.
    pub(crate) fn read(&mut self, register: &ChipRegister) {
        self.steps.ask(Step::read(register));
    }

    /// Asks for a read of every register, neighbours together where the chip moves on by itself.
    pub(crate) fn read_all(&mut self) {
        for register in &self.map.registers {
            self.steps.ask(Step::read_in_run(register));
        }
    }

    /// Asks for a write of `raw` to `register`.
    pub(crate) fn write(&mut self, register: &ChipRegister, raw: u32) {
        self.steps.ask(Step::write(register, raw));
    }

    /// Shows the fields of `register`; a change not written to the one picked before is dropped.
    pub(crate) fn pick(&mut self, register: &ChipRegister) {
        if !self.is_picked(register) {
            self.picked = Some(register.address);
            self.edit(None);
        }
    }

    /// Whether the fields of `register` show.
    pub(crate) fn is_picked(&self, register: &ChipRegister) -> bool {
        self.picked == Some(register.address)
    }

    /// Makes `draft` the value to write; `None` goes back to the value in the chip.
    pub(crate) fn edit(&mut self, draft: Option<u32>) {
        self.draft = draft;
        self.mistyped = None;
    }

    /// The value of `register` as last read.
    pub(crate) fn raw(&self, register: &ChipRegister) -> Option<u32> {
        self.held.get(&register.address).and_then(|held| held.raw)
    }

    /// Why the last read or write of `register` failed.
    pub(crate) fn refused(&self, register: &ChipRegister) -> Option<&str> {
        self.held.get(&register.address).and_then(|held| held.refused.as_deref())
    }

    /// How many registers wait to be read or written, the ones under way included.
    pub(crate) fn left(&self) -> usize {
        self.steps.left()
    }

    /// The value a write starts from: the one read without its reserved bits, or no bit for a register whose written
    /// bits are cleared.
    pub(crate) fn start(&self, register: &ChipRegister) -> Option<u32> {
        self.raw(register).map(|raw| {
            if register.access == Access::ClearBits {
                0
            } else {
                raw & register.known_bits()
            }
        })
    }

    /// The bits the person changed in `register`, the one picked, each a 1.
    pub(crate) fn changed(&self, register: &ChipRegister) -> u32 {
        match (self.draft, self.start(register)) {
            (Some(draft), Some(start)) => draft ^ start,
            _ => 0,
        }
    }

    /// What `register`, the one picked, holds once the change is written: a changed bit has its other value, or is
    /// cleared where a written 1 clears it. Without a change, what was read.
    pub(crate) fn after(&self, register: &ChipRegister) -> Option<u32> {
        let changed = self.changed(register);
        self.raw(register).map(|raw| {
            if register.access == Access::ClearBits {
                raw & !changed
            } else {
                raw ^ changed
            }
        })
    }

    /// Changes the bits `mask` of the value to write to `register`, the one picked.
    pub(crate) fn flip(&mut self, register: &ChipRegister, mask: u32) {
        if let Some(value) = self.draft.or_else(|| self.start(register)) {
            self.edit(Some(value ^ (mask & register.known_bits())));
        }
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
    pub(crate) fn control_state(&self, register: &ChipRegister) -> State {
        match self.steps.of(register.address) {
            Some(Step { write: Some(_), .. }) => State::busy("writing"),
            Some(Step { write: None, .. }) => State::busy("reading"),
            None => self.chip_state(),
        }
    }

    /// The state of the value of `register`.
    pub(crate) fn value_state(&self, register: &ChipRegister) -> State {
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
    pub(crate) fn edit_state(&self, register: &ChipRegister) -> State {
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
    pub(crate) fn write_state(&self, register: &ChipRegister) -> State {
        match self.edit_state(register) {
            State::Ready if self.changed(register) == 0 => State::not_now(if register.access == Access::ClearBits {
                "Click the bits to clear first"
            } else {
                "Change the value first"
            }),
            state => state,
        }
    }

    /// The state of Take back. It sends nothing, so it works without the chip too.
    pub(crate) fn take_back_state(&self, register: &ChipRegister) -> State {
        if matches!(self.steps.of(register.address), Some(Step { write: Some(_), .. })) {
            State::busy("writing")
        } else if self.changed(register) == 0 && self.mistyped.is_none() {
            State::not_now("Nothing was changed")
        } else {
            State::Ready
        }
    }
}

/// The registers of `map` by group, then the ones in no group; a group without a register is left out.
fn shelves(map: &ChipMap) -> Vec<Shelf> {
    let mut rest = Vec::new();
    let mut grouped: Vec<Vec<usize>> = vec![Vec::new(); map.groups.len()];
    for (place, register) in map.registers.iter().enumerate() {
        match map.groups.iter().zip(&mut grouped).find(|(group, _)| group.holds(register)) {
            Some((_, places)) => places.push(place),
            None => rest.push(place),
        }
    }
    let rest_title = if map.groups.is_empty() { "Registers" } else { "In no group" };
    let titles = map.groups.iter().map(|group| group.name.as_ref().to_owned()).chain([rest_title.to_owned()]);
    let shelves = titles.zip(grouped.into_iter().chain([rest])).filter(|(_, places)| !places.is_empty());
    shelves.map(|(title, places)| Shelf { title, places }).collect()
}

#[cfg(test)]
mod tests;
