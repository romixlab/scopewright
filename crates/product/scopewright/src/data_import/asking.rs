//! The question about the size of what is taken in, between the button of an import window and the import (DATA-1).

use eframe::egui::Context;
use sw_data_ui::{SizeAnswer, size_ui};
use sw_imports::{FileBytes as _, Many, Picked, Running, Weighs};
use ww_si::Index;
use ww_si::units::Item;

/// What the person wants taken in, whose size is being looked at.
pub(super) struct Asking<T> {
    new: T,
    /// What the card calls the file.
    name: String,
    stage: Stage,
}

enum Stage {
    Weighing(Running<Weighs>),
    /// The card shows, in the place of the window.
    Card(Weighs),
}

/// What a frame of the question came to.
pub(super) enum Asked<T> {
    /// Nothing the person sees: nothing is asked, or the size is not known yet.
    No,
    /// The card is there, or waits for its project to come to the front.
    Shows,
    /// It is taken in: it is small enough, or the person said so.
    TakeIn(T),
    /// It is not, for this reason.
    Not(String),
}

impl<T> Asking<T> {
    /// Looks at the size of `picked`, of which `new` is taken in.
    pub(super) fn new(picked: &Picked, new: T) -> Self {
        let name = picked.file().name();
        let name = if name.is_empty() { "the pasted text" } else { name };
        Self {
            new,
            name: name.to_owned(),
            stage: Stage::Weighing(picked.weigh()),
        }
    }
}

impl<T> Asking<Vec<(Index<Item, u32>, T)>> {
    /// Looks at the size of those files of `many` that `new` names, all together.
    pub(super) fn of_many(many: &Many, new: Vec<(Index<Item, u32>, T)>) -> Self {
        let files: Vec<_> = new.iter().map(|(at, _)| *at).collect();
        let name = match files.as_slice() {
            [_] => "1 file".to_owned(),
            files => format!("{} files", files.len()),
        };
        Self { new, name, stage: Stage::Weighing(many.weigh(&files)) }
    }
}

impl<T> Asking<T> {
    /// A frame of the question `held`, if there is one, which goes once it is answered. The card is drawn where its project is
    /// `shown`; `let_fill` is called where the person gives the room that is kept free. Never waits.
    pub(super) fn frame_of(held: &mut Option<Self>, (ctx, shown): (&Context, bool), let_fill: impl FnOnce()) -> Asked<T> {
        let Some(mut asking) = held.take() else { return Asked::No };
        if let Stage::Weighing(weighing) = &mut asking.stage {
            match weighing.poll() {
                None => {
                    *held = Some(asking);
                    return Asked::No;
                }
                Some(Ok(weighs)) if weighs.asks() => asking.stage = Stage::Card(weighs),
                Some(Ok(_)) => return Asked::TakeIn(asking.new),
                Some(Err(error)) => return Asked::Not(error.to_string()),
            }
        }
        let answer = match &asking.stage {
            Stage::Card(weighs) if shown => size_ui(ctx, &asking.name, weighs).map(|answer| (answer, weighs.fills())),
            _ => None,
        };
        match answer {
            None => {
                *held = Some(asking);
                Asked::Shows
            }
            Some((SizeAnswer::TakeIn, fills)) => {
                if fills {
                    let_fill();
                }
                Asked::TakeIn(asking.new)
            }
            Some((SizeAnswer::Back, _)) => Asked::Not("its size was asked about, and the answer was Back".to_owned()),
        }
    }
}
