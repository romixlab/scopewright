//! What the app and the process of one script say to each other (SCR-1).
//!
//! A script runs in a process of its own, which knows the language and nothing of the app. The app says [ToScript], the
//! process [FromScript], each message in shrink_wrap bytes. They need no pipe: whatever carries whole messages in order,
//! both ways, carries them, a web worker too. Over a byte stream each is one [frame](crate::frame).
//!
//! - The app opens with [ToScript::Start]; the process answers [FromScript::Ready] or [FromScript::Refused].
//! - The script asks one thing at a time, [FromScript::Ask], and waits for its [ToScript::Answer]. Each ask carries where
//!   in the text the script is. All else goes one way.
//! - [ToScript::Stop], [ToScript::Over] and [ToScript::Hold] come at any time, also while the script computes: the process
//!   reads them on a thread of its own into flags, and each look of the script reads only those.
//! - A look answers each [ToScript::Show] and [ToScript::Sum] with a [FromScript::Look], and keeps nothing between two.
//! - A program and an analysis end with [FromScript::Ended]. A process that goes without it died: that is a fault too.
//!
//! The app trusts nothing the process says. The limits here hold for one message; the app checks the rights of each
//! command, and counts what a run opens and makes.

mod message;
mod value;

pub use message::{
    ARGS_MAX, Answer, AnswerOwned, Arguments, ArgumentsOwned, Ask, AskOwned, BadScript, BadScriptOwned, Badness, Crossing, EDGES_MAX,
    FromScript, FromScriptOwned, Holds, HoldsOwned, LookSaid, LookSaidOwned, MADE_MAX, MadeItem, MadeItemOwned, NAMES_MAX, Name, NameKind,
    NameOwned, Names, NamesOwned, Op, OpOwned, POINTS_MAX, PRINT_MAX, Point, Purpose, PurposeOwned, ScriptLimits, SpreadPoint, Summary,
    TEXT_MAX, ToScript, ToScriptOwned, UNIT_MAX, WHY_MAX, Within,
};
pub use value::{End, Flat, FlatOwned, NODES_MAX, Node, NodeOwned, Number, NumberOwned, Scale, ScaleOwned, Stored, Unit, UnitOwned};

/// The version of these messages. Both sides are of one release, so another one is refused, not translated.
pub const VERSION: u32 = 4;
