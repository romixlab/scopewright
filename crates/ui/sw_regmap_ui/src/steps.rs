//! The reads and writes the editor still has to send, in their order, and the ones under way.
//!
//! Registers that follow each other go out as one read, a run, where [ChipMap::step] is [AddressStep::Byte]: such a
//! chip moves on by itself after each byte. A run the chip refuses is read again register by register.
//!
//! Where the next address is the next register, each is read alone: a chip that stays at its register would answer a
//! run with wrong values and no error.

use std::collections::VecDeque;
use sw_regmap::{AddressStep, ChipMap, ChipRegister};

/// Most bytes of one run: what the smallest I2C adapters take in a transfer.
pub(crate) const RUN_BYTES_MAX: usize = 32;

/// A read or a write of one register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step {
    /// The register's address.
    pub register: u16,
    /// The value to write; `None` for a read.
    pub write: Option<u32>,
    /// Whether it goes out as a transfer of its own.
    is_alone: bool,
}

impl Step {
    /// A read of `register` alone.
    pub(crate) const fn read(register: &ChipRegister) -> Self {
        Self { register: register.address, write: None, is_alone: true }
    }

    /// A read of `register`, in a run with its neighbours where they are asked for as well.
    pub(crate) const fn read_in_run(register: &ChipRegister) -> Self {
        Self { register: register.address, write: None, is_alone: false }
    }

    /// A write of `raw` to `register`.
    pub(crate) const fn write(register: &ChipRegister, raw: u32) -> Self {
        Self { register: register.address, write: Some(raw), is_alone: true }
    }
}

/// What was sent as one transfer and is not answered yet.
#[derive(Debug)]
struct Sent {
    ticket: u64,
    /// One step, or the reads of a run.
    steps: Vec<Step>,
}

/// The steps in the order they go out, one transfer at a time.
#[derive(Debug, Default)]
pub(crate) struct Steps {
    /// Not sent yet, oldest first; at most one per register of the map.
    waiting: VecDeque<Step>,
    under_way: Option<Sent>,
    /// The ticket of the last transfer.
    ticket: u64,
}

impl Steps {
    /// Puts `step` last, unless its register has one already.
    pub(crate) fn ask(&mut self, step: Step) {
        if self.of(step.register).is_none() {
            self.waiting.push_back(step);
        }
    }

    /// Puts `step` before all that wait.
    pub(crate) fn ask_next(&mut self, step: Step) {
        self.waiting.push_front(step);
    }

    /// The step of the register at `address` that is under way or waits.
    pub(crate) fn of(&self, address: u16) -> Option<Step> {
        let under_way = self.under_way.iter().flat_map(|sent| &sent.steps);
        under_way.chain(&self.waiting).find(|step| step.register == address).copied()
    }

    /// How many registers wait to be read or written, the ones under way included.
    pub(crate) fn left(&self) -> usize {
        self.waiting.len() + self.under_way.as_ref().map_or(0, |sent| sent.steps.len())
    }

    /// Takes the next transfer: its ticket and its steps, registers of `map`. `None` while one is under way.
    pub(crate) fn send(&mut self, map: &ChipMap) -> Option<(u64, Vec<Step>)> {
        if self.under_way.is_some() {
            return None;
        }
        let first = self.waiting.pop_front()?;
        let steps = self.run_from(first, map);
        self.ticket = self.ticket.saturating_add(1);
        self.under_way = Some(Sent { ticket: self.ticket, steps: steps.clone() });
        Some((self.ticket, steps))
    }

    /// `first`, and the steps that wait right behind it and can go out in the same read.
    fn run_from(&mut self, first: Step, map: &ChipMap) -> Vec<Step> {
        let mut steps = vec![first];
        let Some(mut last) = map.register(first.register).filter(|_| !first.is_alone) else {
            return steps;
        };
        let mut room = RUN_BYTES_MAX.saturating_sub(last.width.bytes());
        while let Some(&next) = self.waiting.front()
            && let Some(register) = follower(map, last, next)
            && register.width.bytes() <= room
        {
            self.waiting.pop_front();
            steps.push(next);
            room -= register.width.bytes();
            last = register;
        }
        steps
    }

    /// Ends the transfer `ticket`; its steps, or `None` when it is not the one under way.
    pub(crate) fn end(&mut self, ticket: u64) -> Option<Vec<Step>> {
        self.under_way.take_if(|sent| sent.ticket == ticket).map(|sent| sent.steps)
    }

    /// Ends the transfer under way, whichever it is; its steps.
    pub(crate) fn end_any(&mut self) -> Vec<Step> {
        self.under_way.take().map(|sent| sent.steps).unwrap_or_default()
    }

    /// Asks for each of `steps` once more, now as transfers of their own, before all that wait.
    pub(crate) fn again_alone(&mut self, steps: Vec<Step>) {
        for step in steps.into_iter().rev() {
            self.waiting.push_front(Step { is_alone: true, ..step });
        }
    }

    /// Drops what was not sent yet.
    pub(crate) fn drop_waiting(&mut self) {
        self.waiting.clear();
    }
}

/// The register of `next`, when a read that ends with `last` goes on into it.
fn follower<'a>(map: &'a ChipMap, last: &ChipRegister, next: Step) -> Option<&'a ChipRegister> {
    let after = last.address.checked_add(map.addresses_of(last))?;
    if map.step != AddressStep::Byte || next.is_alone || next.register != after {
        return None;
    }
    map.register(next.register)
}

/// The answer `data` to the run `steps`, cut into the bytes of each register; `None` when it is longer or shorter.
pub(crate) fn cut(map: &ChipMap, steps: &[Step], data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut rest = data;
    let mut parts = Vec::with_capacity(steps.len());
    for step in steps {
        let (part, after) = rest.split_at_checked(map.register(step.register)?.width.bytes())?;
        parts.push(part.to_vec());
        rest = after;
    }
    rest.is_empty().then_some(parts)
}
