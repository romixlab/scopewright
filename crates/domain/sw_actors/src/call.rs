//! A call the gate asks the actors about.

use crate::policy::Device;
use crate::project::Named;
use crate::registry::Connection;
use crate::texts::fit;
use std::path::Path;
use sw_api_types::{Effects, INSTRUCTION_FILES_MAX, INSTRUCTION_PATH_MAX, InstructionFileOwned};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// A call the gate asks about.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    /// The connection it came on.
    pub connection: Connection,
    /// The app, or the device it reaches.
    pub device: Device<'a>,
    /// Its dotted path, as the approval shows it.
    pub path: &'a str,
    /// Its arguments, read as text once an approval shows them.
    pub args: &'a dyn ArgsShown,
    /// The project it runs in; `None` for a call for none.
    pub project: Option<Named<'a>>,
    /// Whether a yes to it counts for the calls like it that its caller makes later.
    pub once: bool,
    /// The effects it declares; [crate::counted] decides what they count as.
    pub effects: Effects,
    /// How it touches the actors' rights, which decides whether the policy is asked at all.
    pub rights: Rights,
    /// The whole paths of the files it writes that an agent's program follows as instructions; with any, a call of
    /// anyone but a person asks as [Rights::Asks] does.
    pub instructions: &'a [String],
    /// The file outside the app's folders, its links resolved, that it reads for an agent on another PC: it asks unless a
    /// kept grant covers the reading of files, whatever else lets the call run.
    pub reads: Option<&'a Path>,
    /// What it asks in words, for the approval; empty where the path and the arguments say it all.
    pub says: &'a str,
}

/// The arguments of a call as an approval shows them. The gate asks for them only as it holds a call for a person: a
/// call may carry thousands of values, and most calls run at once.
pub trait ArgsShown: core::fmt::Debug {
    /// Their text, or why there is none.
    fn text(&self) -> &str;

    /// How much of them the text leaves out, or that they cannot be read; anything but 0 can only be refused.
    fn hidden(&self) -> Bytes<u32>;
}

/// A text, and how much it leaves out.
impl ArgsShown for (&str, Bytes<u32>) {
    fn text(&self) -> &str {
        self.0
    }

    fn hidden(&self) -> Bytes<u32> {
        self.1
    }
}

/// How a call touches what actors may do. The hard rules for the `actors` commands come before the policy, so no
/// policy can lock the person out of answering, granting, resuming or editing it, nor anyone out of a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rights {
    /// An ordinary call: the policy decides.
    Policy,
    /// It changes who may do what (set a policy, grant, answer, resume): a person's runs, anyone else's is refused.
    Gives,
    /// It reaches past the caller's own project: it asks a person even where the policy allows it, and each time: no grant
    /// covers it. A person's asks where the caller shows its own questions, such as a panel, and is ruled as any call elsewhere.
    Asks,
    /// It sends something out or loses it, by a program that is not the app's (DATA-26): it asks as [Self::Asks] does, and a person's
    /// asks too. Where the question of a person's would show nowhere, the call is refused: it never runs unasked.
    AsksAnyone,
    /// A setting of the person says when it asks, and it does not ask now, or it is a harmless one: where a rule of the
    /// built-in policy asks before it for these effects alone, it runs. A rule a person wrote holds, and so does a refusal
    /// and a question for any other effect or for a file of instructions. A script's call is ruled as under [Self::Policy].
    Settled(Effects),
    /// It only takes rights away (stop, revoke): it runs for any actor, a stopped one too.
    TakesAway,
}

impl Call<'_> {
    /// Whether it asks each time, so no grant covers it.
    pub(crate) fn asks_each_time(&self) -> bool {
        matches!(self.rights, Rights::Asks | Rights::AsksAnyone) || !self.instructions.is_empty()
    }

    /// What an approval shows of the file it `reads`, and how many bytes it leaves out where that is no text or too long.
    pub(crate) fn shown_file(&self) -> (Option<MaxLen<String, INSTRUCTION_PATH_MAX>>, usize) {
        let Some(file) = self.reads else { return (None, 0) };
        let shown = file.to_str().and_then(fit);
        let hidden = if shown.is_some() { 0 } else { file.as_os_str().len().max(1) };
        (shown, hidden)
    }

    /// What an approval shows of its `instructions`, and how many bytes of them it leaves out.
    pub(crate) fn shown_instructions(&self) -> (InstructionFiles, usize) {
        let fits = |file: &&String| file.len() <= INSTRUCTION_PATH_MAX;
        let (shown, over): (Vec<&String>, Vec<&String>) = self.instructions.iter().partition(fits);
        let (shown, more) = shown.split_at(shown.len().min(INSTRUCTION_FILES_MAX));
        let texts = shown
            .iter()
            .filter_map(|file| MaxLen::new((*file).clone()).ok())
            .map(InstructionFileOwned)
            .collect();
        let hidden = over.iter().chain(more).map(|file| file.len()).sum();
        (MaxLen::new(texts).expect("cut to INSTRUCTION_FILES_MAX"), hidden)
    }
}

/// The files an approval names in `instructions`.
type InstructionFiles = MaxLen<Vec<InstructionFileOwned>, INSTRUCTION_FILES_MAX>;
