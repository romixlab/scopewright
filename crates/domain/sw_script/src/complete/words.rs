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
const WORDS: [Word; 83] = [
    word(None, After::Nothing, "q", "(text)", "A number with its unit: q(\"3.3 V\")."),
    word(None, After::Nothing, "print", "(value)", "Writes a line to the output."),
    word(None, After::Nothing, "xor", "(data)", "The bytes of a text, or bytes, combined by exclusive or."),
    word(None, After::Nothing, "sum8", "(data)", "The sum of the bytes, its lowest 8 bits."),
    word(None, After::Nothing, "crc8", "(data)", "The CRC-8 of bytes or a text."),
    word(None, After::Nothing, "crc16_modbus", "(data)", "The CRC-16 of Modbus."),
    word(None, After::Nothing, "crc16_ccitt", "(data)", "The CRC-16 of CCITT."),
    word(None, After::Nothing, "crc32", "(data)", "The CRC-32 of bytes or a text."),
    word(
        None,
        After::Nothing,
        "crc",
        "(data, shape)",
        "Any other CRC: crc(data, #{ width: 16, poly: 0x8005 }), also with init, reflect and xor_out.",
    ),
    word(None, After::Nothing, "hex", "(data)", "The hex digits of bytes."),
    word(None, After::Nothing, "text", "(data)", "Bytes as a text."),
    word(
        None,
        After::Nothing,
        "from_hex",
        "(text)",
        "The bytes of hex digits, as in the answer of a command.",
    ),
    word(None, After::Variable, "take_lines", "()", "Takes the whole lines out of bytes and leaves the rest."),
    word(
        None,
        After::Variable,
        "take",
        "(count)",
        "Takes so many bytes off the front, () when there are fewer.",
    ),
    word(None, After::Variable, "take_until", "(byte)", "Takes the bytes up to one, () when it is not there."),
    word(
        None,
        After::Variable,
        "find",
        "(wanted)",
        "Where a byte, bytes or a text is first; `find(wanted, from)` starts later, -1 is none.",
    ),
    word(None, After::Variable, "bits", "(at, from, width)", "The number in some bits of bytes."),
    word(None, After::Variable, "cobs_decode", "()", "The data of a COBS frame, () when it is broken."),
    word(None, After::Variable, "slip_decode", "()", "The data of a SLIP frame, () when it is broken."),
    word(None, After::Variable, "value", "(unit)", "The number of a quantity in another unit, such as `mV`."),
    word(None, After::Variable, "number", "", "The number of a quantity in its own unit."),
    word(None, After::Variable, "unit", "()", "The symbol of a quantity's unit."),
    word(None, After::Variable, "u8", "(at)", "The byte at a place as a whole number without a sign."),
    word(None, After::Variable, "i8", "(at)", "The byte at a place as a whole number with a sign."),
    word(
        None,
        After::Variable,
        "u16_le",
        "(at)",
        "The 2 bytes at a place as a whole number without a sign, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "u16_be",
        "(at)",
        "The 2 bytes at a place as a whole number without a sign, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "i16_le",
        "(at)",
        "The 2 bytes at a place as a whole number with a sign, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "i16_be",
        "(at)",
        "The 2 bytes at a place as a whole number with a sign, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "u32_le",
        "(at)",
        "The 4 bytes at a place as a whole number without a sign, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "u32_be",
        "(at)",
        "The 4 bytes at a place as a whole number without a sign, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "i32_le",
        "(at)",
        "The 4 bytes at a place as a whole number with a sign, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "i32_be",
        "(at)",
        "The 4 bytes at a place as a whole number with a sign, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "i64_le",
        "(at)",
        "The 8 bytes at a place as a whole number with a sign, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "i64_be",
        "(at)",
        "The 8 bytes at a place as a whole number with a sign, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "f32_le",
        "(at)",
        "The 4 bytes at a place as a number with a point, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "f32_be",
        "(at)",
        "The 4 bytes at a place as a number with a point, the high byte first.",
    ),
    word(
        None,
        After::Variable,
        "f64_le",
        "(at)",
        "The 8 bytes at a place as a number with a point, the low byte first.",
    ),
    word(
        None,
        After::Variable,
        "f64_be",
        "(at)",
        "The 8 bytes at a place as a number with a point, the high byte first.",
    ),
    word(PROGRAM, After::Nothing, "now", "()", "The time of the session."),
    word(PROGRAM, After::Nothing, "sleep", "(time)", "Waits for a time: sleep(q(\"100 ms\"))."),
    word(PROGRAM, After::Nothing, "sleep_until", "(at)", "Waits until a time of the session."),
    word(PROGRAM, After::Nothing, "progress", "(done, of)", "Fills the bar of the run."),
    word(
        PROGRAM,
        After::Nothing,
        "random",
        "(seed)",
        "Random numbers, the same for a seed each time: `.next()` is 0 to 1, `.next(count)` a list.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "noise",
        "(seed, points, hop)",
        "Noise in frames of so many samples; `.next(amplitudes)` gives the next `hop` samples, as loud at each of points / 2 frequencies as told.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "fill_outline",
        "(rings, columns, rows)",
        "A drawing by its outline, rings of `x, y, x, y`, as a picture; `.cells(column)` is how much of each cell it covers.",
    ),
    word(
        PROGRAM,
        After::Variable,
        "next_column",
        "(picture, column, low, loud, quiet)",
        "The next block of a noise as loud as a column of a picture, its lowest row at the frequency `low`.",
    ),
    word(
        None,
        After::Nothing,
        "rows_of",
        "(columns)",
        "A list of maps from a map of lists of one length; a value that is no list is the same in each.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "evenly",
        "(from, apart, count)",
        "So many times from one on, each so long after the one before.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "scaled",
        "(numbers, factor, offset)",
        "Each number times a factor, and an offset added, in single precision.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "nearest_points",
        "(a, b)",
        "Which point of a list and which of another are nearest: two places, from 0.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "points_along",
        "(path, count)",
        "So many points along a path, evenly spaced: `x` and `y`.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "straight_between",
        "(numbers, steps)",
        "So many numbers from each to the next, in a straight line.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "pulse_width",
        "(period)",
        "A PWM output of so many samples a period; `.next(duties)` gives its levels, a byte a sample.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "low_pass",
        "(cutoff, rate, held)",
        "A low-pass filter, in Hz; `.next(levels, every, first)` gives one of so many samples.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "on_end",
        "(function)",
        "Runs a function when the script ends, fails or is stopped.",
    ),
    word(
        PROGRAM,
        After::Nothing,
        "safe",
        "(values)",
        "Values the app sets when the script ends, fails, hangs or dies; it comes first in the script.",
    ),
    word(
        PROGRAM,
        After::Variable,
        "next",
        "(within)",
        "The next item of a stream or of a track, () when none came within the time.",
    ),
    word(
        PROGRAM,
        After::Name("session"),
        "wait_error",
        "(role, at_most)",
        "The next error of a device, a source or a track, () when none came within the time.",
    ),
    word(
        PROGRAM,
        After::Name("data"),
        "table",
        "(name, columns)",
        "Makes a table of the project; the end of the script finishes it.",
    ),
    word(
        PROGRAM,
        After::Name("data"),
        "column",
        "(table, name)",
        "The values of a column, () for a missing one.",
    ),
    word(
        PROGRAM,
        After::Name("data"),
        "tables",
        "()",
        "The paths of the tables; `tables(folder)` lists one folder.",
    ),
    word(
        PROGRAM,
        After::Name("data"),
        "run_recipe",
        "(recipe, table, path)",
        "Runs a recipe on a table, waits, and gives the paths of what it made.",
    ),
    word(
        PROGRAM,
        After::Name("data"),
        "run_recipe_on_each",
        "(recipe, tables, path)",
        "Runs a recipe on many tables, waits, and gives one summary with a row for each.",
    ),
    word(
        PROGRAM,
        After::Variable,
        "row",
        "(cells)",
        "Adds a row to a table: a cell for each column, or a map by names.",
    ),
    word(PROGRAM, After::Variable, "rows", "(rows)", "Adds many rows to a table in few calls."),
    word(PROGRAM, After::Variable, "column", "(name)", "The values of a column of a table."),
    word(
        PROGRAM,
        After::Variable,
        "plot",
        "(across, curves)",
        "Opens a plot of a table; `plot()` chooses the columns.",
    ),
    word(
        PROGRAM,
        After::Variable,
        "cells",
        "(column)",
        "How much a drawing covers of each cell of a column of its picture.",
    ),
    word(PROGRAM, After::Variable, "finish", "()", "Ends a table: no row is added after it."),
    word(ANALYSIS, After::Nothing, "track", "(name, unit)", "Makes a track; without a unit it holds items."),
    word(ANALYSIS, INPUT, "mean", "(from, to)", "The mean over a span."),
    word(ANALYSIS, INPUT, "min", "(from, to)", "The least value in a span."),
    word(ANALYSIS, INPUT, "max", "(from, to)", "The greatest value in a span."),
    word(ANALYSIS, INPUT, "edges", "(from, to, level)", "Where the values cross a level."),
    word(ANALYSIS, INPUT, "start", "", "The time of the first value."),
    word(ANALYSIS, INPUT, "end", "", "The time after the last value."),
    word(ANALYSIS, INPUT, "unit", "", "The symbol of the values' unit."),
    word(ANALYSIS, After::Variable, "put", "(at, value)", "Adds a value to a track."),
    word(
        ANALYSIS,
        After::Variable,
        "average",
        "(input, from, to)",
        "Adds the mean over a span, with its spread.",
    ),
    word(ANALYSIS, After::Variable, "item", "(from, to, title, values)", "Adds an item to a track."),
    word(DECODER, After::Variable, "start", "", "The time a chunk starts."),
    word(DECODER, After::Variable, "end", "", "The time a chunk ends."),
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
