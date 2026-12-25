//! The selections of the timelines, which show their menus themselves. Each has its picture and what lay under it from
//! the release that made it: a live timeline has moved on once the person chooses something.

use sw_across::WindowId;
use sw_areas_ui::menu::Choice;

use super::drawing::{Photo, Selection};

/// A selection a release made.
struct Made {
    /// Its number, as its timeline names it.
    number: u64,
    drawing: Selection,
    /// What the person chose for it and is not done yet.
    wanted: Vec<Choice>,
}

/// The last selection a release made, and those before it that something is still to be done with.
#[derive(Default)]
pub(super) struct MadeList(Vec<Made>);

impl MadeList {
    /// Takes in `drawing`, which its timeline names `number`.
    pub(super) fn add(&mut self, number: u64, drawing: Selection) {
        self.let_go();
        self.0.push(Made { number, drawing, wanted: Vec::new() });
    }

    /// Lets go of the selections nothing is to be done with.
    pub(super) fn let_go(&mut self) {
        self.0.retain(|made| !made.wanted.is_empty());
    }

    /// Lets go of those whose window is not among `open`, unless something is to be done with them.
    pub(super) fn keep_windows(&mut self, open: &[WindowId]) {
        self.0.retain(|made| !made.wanted.is_empty() || open.contains(&made.drawing.spot.window));
    }

    /// Whether the selection `number` has a picture, or will have one.
    pub(super) fn has(&self, number: u64) -> bool {
        self.0.iter().any(|made| made.number == number && !matches!(made.drawing.photo, Photo::Failed(_)))
    }

    /// Notes that `choice` is to be done with the selection `number`.
    pub(super) fn want(&mut self, number: u64, choice: Choice) {
        let made = self.0.iter_mut().find(|made| made.number == number);
        if let Some(made) = made.filter(|made| !made.wanted.contains(&choice)) {
            made.wanted.push(choice);
        }
    }

    /// How many choices are not done yet.
    pub(super) fn wanted(&self) -> usize {
        self.0.iter().map(|made| made.wanted.len()).sum()
    }

    /// Every selection, for what its widgets are asked.
    pub(super) fn all(&self) -> impl Iterator<Item = &Selection> {
        self.0.iter().map(|made| &made.drawing)
    }

    /// Every selection, to take its picture once it is there.
    pub(super) fn all_mut(&mut self) -> impl Iterator<Item = &mut Selection> {
        self.0.iter_mut().map(|made| &mut made.drawing)
    }

    /// Those whose area is to be kept: nothing is kept that the person chose nothing for.
    pub(super) fn wanted_mut(&mut self) -> impl Iterator<Item = &mut Selection> {
        self.0.iter_mut().filter(|made| !made.wanted.is_empty()).map(|made| &mut made.drawing)
    }

    /// What can be done now, each choice once.
    pub(super) fn take_ready(&mut self) -> Vec<Selection> {
        let mut ready = Vec::new();
        for made in &mut self.0 {
            let done = made.wanted.extract_if(.., |choice| match made.drawing.again(*choice) {
                Some(drawing) => {
                    ready.push(drawing);
                    true
                }
                None => false,
            });
            done.for_each(drop);
        }
        ready
    }
}
