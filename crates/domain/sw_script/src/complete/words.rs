//! The functions of the language a script may use beside the commands.

use sw_script_api::ScriptUse;

/// What a function is written after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Nothing: it stands alone.
    Nothing,
    /// The parameter of this name.
    Name(&'static str),
    /// A variable of any name.
    Variable,
}

/// A function of the language.
#[derive(Debug, Clone, Copy)]
pub struct Word {
    /// What it is written after.
    pub after: After,
    /// Its name.
    pub name: &'static str,
    /// Its arguments, as in a call.
    pub arguments: &'static str,
    /// What it does.
    pub about: &'static str,
    /// The only use of a script that has it; `None` for all.
    only: Option<ScriptUse>,
}

const fn word(only: Option<ScriptUse>, after: After, name: &'static str, arguments: &'static str, about: &'static str) -> Word {
    Word { after, name, arguments, about, only }
}

const PROGRAM: Option<ScriptUse> = Some(ScriptUse::Program);
const ANALYSIS: Option<ScriptUse> = Some(ScriptUse::Analysis);
const DECODER: Option<ScriptUse> = Some(ScriptUse::Decoder);
const INPUT: After = After::Name("input");

/// The functions and properties `sw_script_rhai` gives a script.
const WORDS: [Word; 22] = [
    word(None, After::Nothing, "q", "(text)", "A number with its unit: q(\"3.3 V\")."),
    word(None, After::Nothing, "print", "(value)", "Writes a line to the output."),
    word(None, After::Nothing, "xor", "(bytes)", "The bytes of a text, or bytes, combined by exclusive or."),
    word(None, After::Variable, "take_lines", "()", "Takes the whole lines out of bytes and leaves the rest."),
    word(PROGRAM, After::Nothing, "now", "()", "The time of the session."),
    word(PROGRAM, After::Nothing, "sleep", "(time)", "Waits for a time: sleep(q(\"100 ms\"))."),
    word(PROGRAM, After::Nothing, "sleep_until", "(at)", "Waits until a time of the session."),
    word(PROGRAM, After::Nothing, "progress", "(done, of)", "Fills the bar of the run."),
    word(
        PROGRAM,
        After::Nothing,
        "on_end",
        "(function)",
        "Runs a function when the script ends, fails or is stopped.",
    ),
    word(
        PROGRAM,
        After::Variable,
        "next",
        "(within)",
        "The next item of a stream, () when none came within the time.",
    ),
    word(ANALYSIS, After::Nothing, "track", "(name, unit)", "Makes a track; without a unit it holds items."),
    word(ANALYSIS, INPUT, "mean", "(from, to)", "The mean over a span."),
    word(ANALYSIS, INPUT, "min", "(from, to)", "The least value in a span."),
    word(ANALYSIS, INPUT, "max", "(from, to)", "The greatest value in a span."),
    word(ANALYSIS, INPUT, "edges", "(from, to, level)", "Where the values cross a level."),
    word(ANALYSIS, INPUT, "start", "", "The time of the first value."),
    word(ANALYSIS, INPUT, "end", "", "The time after the last value."),
    word(ANALYSIS, INPUT, "unit", "", "The symbol of the values' unit."),
    word(ANALYSIS, After::Variable, "put", "(at, value)", "Adds a value to a track."),
    word(ANALYSIS, After::Variable, "item", "(from, to, title, values)", "Adds an item to a track."),
    word(DECODER, After::Name("out"), "put", "(chunk, title, values)", "Writes an item over a chunk."),
    word(
        DECODER,
        After::Name("out"),
        "put",
        "(from, to, title, values)",
        "Writes an item from one chunk to another.",
    ),
];

/// The functions a script used as `used_as` may use.
pub fn words(used_as: ScriptUse) -> impl Iterator<Item = &'static Word> {
    WORDS.iter().filter(move |word| word.only.is_none_or(|only| only == used_as))
}
