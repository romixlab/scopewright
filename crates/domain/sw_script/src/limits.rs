//! What one script may use. A script is untrusted input: every engine is made with a [Limits], none without.

use sw_script_api::{LINE_MAX, OUTPUT_LINES_MAX};
use ww_si::units::{Byte, Item, Line, Step};
use ww_si::{Count, Millis};

/// Steps of the language's machine.
pub type Steps = Count<Step, u64>;

/// Most memory a script's process takes for the script.
const MEMORY_MAX: Count<Byte, u64> = Count::new(256_000_000);
/// Most bytes the output of one run takes on the disk.
const OUTPUT_FILE_MAX: Count<Byte, u64> = Count::new(100_000_000);

/// The limits of one script.
///
/// A program may run for a day, so its steps are counted anew from each command and each wait. A call of an analysis or
/// of a decoder has neither, so there they bound the whole call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most steps between two commands or waits.
    pub steps_max: Steps,
    /// Deepest call of a function in a function.
    pub calls_max: Count<Item, u32>,
    /// Longest text.
    pub text_max: Count<Byte, u32>,
    /// Longest list, and longest run of bytes: Rhai counts bytes as the items of a list.
    pub list_max: Count<Item, u32>,
    /// Most entries of a map.
    pub map_max: Count<Item, u32>,
    /// Most variables at once.
    pub variables_max: Count<Item, u32>,
    /// Most memory of the process of the script, beside what the process takes itself. The system holds it to that, not
    /// the language: a language that runs in the app has no such limit.
    pub memory_max: Count<Byte, u64>,
    /// Most functions in a text.
    pub functions_max: Count<Item, u32>,
    /// Deepest nesting of an expression.
    pub nesting_max: Count<Item, u32>,
    /// Most lines of output kept.
    pub lines_max: Count<Line, u32>,
    /// Longest file of the lines no longer kept.
    pub output_file_max: Count<Byte, u64>,
    /// Longest line of output.
    pub line_max: Count<Byte, u32>,
    /// Longest an `on_end` runs.
    pub end_max: Millis<u32>,
}

impl Default for Limits {
    fn default() -> Self {
        const fn bound(value: usize) -> u32 {
            // the bounds of the contract are far below u32's
            value as u32
        }
        Self {
            steps_max: Count::new(20_000_000_000),
            calls_max: Count::new(32),
            text_max: Count::new(1_000_000),
            list_max: Count::new(100_000),
            map_max: Count::new(10_000),
            variables_max: Count::new(256),
            memory_max: MEMORY_MAX,
            functions_max: Count::new(256),
            nesting_max: Count::new(48),
            lines_max: Count::new(bound(OUTPUT_LINES_MAX)),
            output_file_max: OUTPUT_FILE_MAX,
            line_max: Count::new(bound(LINE_MAX)),
            end_max: Millis::new(5_000),
        }
    }
}

impl Limits {
    /// The limits of a start page, which runs without a click (SCR-13): its scene is small, and it says little. Its output
    /// goes to no file. How much of the processor it takes is its [Pace](crate::Pace).
    #[must_use]
    pub fn of_a_start_page(self) -> Self {
        // about 2 s of work without a command or a wait
        const STEPS_MAX: Steps = Steps::new(200_000_000);
        const MEMORY_MAX: Count<Byte, u64> = Count::new(64_000_000);
        const START_LINES_MAX: Count<Line, u32> = Count::new(1_000);
        Self {
            steps_max: self.steps_max.min(STEPS_MAX),
            memory_max: self.memory_max.min(MEMORY_MAX),
            lines_max: self.lines_max.min(START_LINES_MAX),
            output_file_max: Count::new(0),
            ..self
        }
    }

    /// The limits of one analysis, which has no command and no wait to start over at.
    #[must_use]
    pub fn of_an_analysis(self) -> Self {
        const STEPS_MAX: Steps = Steps::new(2_000_000_000);
        Self { steps_max: self.steps_max.min(STEPS_MAX), ..self }
    }

    /// The limits of the settings an analysis names: a command waits for them, and no one can stop it.
    ///
    /// One step can work through a whole value, so both the steps are few and the values small.
    #[must_use]
    pub fn of_settings(self) -> Self {
        const STEPS_MAX: Steps = Steps::new(10_000);
        Self {
            steps_max: self.steps_max.min(STEPS_MAX),
            text_max: self.text_max.min(Count::new(65_536)),
            list_max: self.list_max.min(Count::new(1_000)),
            map_max: self.map_max.min(Count::new(1_000)),
            ..self
        }
    }

    /// The limits of a decoder for one item: it ends by itself before its host takes it for one that hangs.
    #[must_use]
    pub fn of_an_item(self) -> Self {
        const STEPS_MAX: Steps = Steps::new(100_000_000);
        Self { steps_max: self.steps_max.min(STEPS_MAX), ..self }
    }

    /// The limits of a look for one item (SCR-12): a lane that comes into view asks for hundreds at once, and the person
    /// waits. Its values are small as those of [Self::of_settings], but for the bytes of an item.
    #[must_use]
    pub fn of_a_look(self) -> Self {
        const STEPS_MAX: Steps = Steps::new(50_000);
        const MEMORY_MAX: Count<Byte, u64> = Count::new(64_000_000);
        // the bytes of the largest item, and the items of a group, are one list each
        let list_max = u32::try_from(eventfull_show_api::ITEM_BYTES_MAX).unwrap_or(u32::MAX);
        Self {
            steps_max: self.steps_max.min(STEPS_MAX),
            text_max: self.text_max.min(Count::new(65_536)),
            list_max: self.list_max.min(Count::new(list_max)),
            map_max: self.map_max.min(Count::new(1_000)),
            memory_max: self.memory_max.min(MEMORY_MAX),
            ..self
        }
    }

    /// The limits of a look for the summary of a group: it goes over hundreds of items.
    #[must_use]
    pub fn of_a_summary(self) -> Self {
        const STEPS_MAX: Steps = Steps::new(500_000);
        Self { steps_max: self.steps_max.min(STEPS_MAX), ..self.of_a_look() }
    }
}
