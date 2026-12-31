//! The steps of a filter's tree.

use super::{Compare, Of, Size, Test, Tree};
use crate::FilterStep;

/// Loads 4, 2 and 1 bytes from a fixed place, and 2 bytes from a place that the index is added to.
const LOAD_WORD: u16 = 0x20;
const LOAD_HALF: u16 = 0x28;
const LOAD_BYTE: u16 = 0x30;
const LOAD_HALF_INDEXED: u16 = 0x48;
/// The number at hand and `value`, its bits moved up by `value`, and it as the index.
const AND: u16 = 0x54;
const SHIFT_LEFT: u16 = 0x64;
const MOVE_TO_X: u16 = 0x07;
/// Jumps.
const JUMP: u16 = 0x05;
const JUMP_EQUAL: u16 = 0x15;
const JUMP_AT_LEAST: u16 = 0x35;
/// The end, with the bytes kept of the packet.
const KEEP: u16 = 0x06;

/// Where the kernel tells the kind of what a packet carries (`SKF_AD_OFF`, `SKF_AD_PROTOCOL`).
const KIND: u32 = 0xffff_f000;
/// Where what a packet carries begins, whatever its link (`SKF_NET_OFF`).
const NET: u32 = 0xfff0_0000;

/// Where a test goes on, as the number of a place that is known once all steps are.
#[derive(Clone, Copy)]
struct Place(usize);

/// A step, with a jump still to a place.
enum Draft {
    Step(FilterStep),
    To(Place),
}

/// Steps being written.
#[derive(Default)]
struct Writer {
    drafts: Vec<Draft>,
    /// The step each place stands before.
    places: Vec<usize>,
}

/// The program that keeps the packets `tree` holds for.
pub(super) fn steps(tree: &Tree) -> Vec<FilterStep> {
    let mut writer = Writer::default();
    let (yes, no) = (writer.place(), writer.place());
    writer.tree(tree, yes, no);
    writer.here(yes);
    writer.step(KEEP, u32::MAX);
    writer.here(no);
    writer.step(KEEP, 0);
    writer.done()
}

impl Writer {
    /// A place that is not known yet.
    fn place(&mut self) -> Place {
        self.places.push(0);
        Place(self.places.len().saturating_sub(1))
    }

    /// `place` is before the next step.
    fn here(&mut self, place: Place) {
        if let Some(at) = self.places.get_mut(place.0) {
            *at = self.drafts.len();
        }
    }

    fn step(&mut self, code: u16, value: u32) {
        self.drafts.push(Draft::Step(FilterStep { code, jump_true: 0, jump_false: 0, value }));
    }

    /// Goes to `yes` where `tree` holds, else to `no`.
    fn tree(&mut self, tree: &Tree, yes: Place, no: Place) {
        match tree {
            Tree::All(trees) => {
                for tree in trees {
                    let next = self.place();
                    self.tree(tree, next, no);
                    self.here(next);
                }
                self.drafts.push(Draft::To(yes));
            }
            Tree::Any(trees) => {
                for tree in trees {
                    let next = self.place();
                    self.tree(tree, yes, next);
                    self.here(next);
                }
                self.drafts.push(Draft::To(no));
            }
            Tree::Not(tree) => self.tree(tree, no, yes),
            Tree::Is(test) => self.test(test, yes, no),
        }
    }

    fn test(&mut self, test: &Test, yes: Place, no: Place) {
        match test.of {
            Of::Kind => self.step(LOAD_WORD, KIND),
            Of::Net { at, size } => {
                let code = match size {
                    Size::Byte => LOAD_BYTE,
                    Size::Half => LOAD_HALF,
                    Size::Word => LOAD_WORD,
                };
                self.step(code, NET.saturating_add(at));
            }
            Of::Behind { at } => {
                // the header's length in words, in the lower half of its first byte
                self.step(LOAD_BYTE, NET);
                self.step(AND, 0x0f);
                self.step(SHIFT_LEFT, 2);
                self.step(MOVE_TO_X, 0);
                self.step(LOAD_HALF_INDEXED, NET.saturating_add(at));
            }
        }
        if test.mask != u32::MAX {
            self.step(AND, test.mask);
        }
        let code = match test.compare {
            Compare::Equal => JUMP_EQUAL,
            Compare::AtLeast => JUMP_AT_LEAST,
        };
        // a test jumps 255 steps at most, so two jumps of any length follow it
        self.drafts.push(Draft::Step(FilterStep { code, jump_true: 0, jump_false: 1, value: test.to }));
        self.drafts.push(Draft::To(yes));
        self.drafts.push(Draft::To(no));
    }

    /// The steps, each jump with its length.
    fn done(self) -> Vec<FilterStep> {
        let Self { drafts, places } = self;
        let steps = drafts.into_iter().enumerate().map(|(at, draft)| match draft {
            Draft::Step(step) => step,
            Draft::To(place) => {
                let to = places.get(place.0).copied().unwrap_or(0);
                // every place lies ahead: a tree only goes on
                let over = u32::try_from(to.saturating_sub(at.saturating_add(1))).unwrap_or(u32::MAX);
                FilterStep { code: JUMP, jump_true: 0, jump_false: 0, value: over }
            }
        });
        steps.collect()
    }
}
