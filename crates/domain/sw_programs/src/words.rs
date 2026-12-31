//! What a person reads of a program: its own words stand in quotation marks, cut and plain.

#[cfg(not(target_arch = "wasm32"))]
use crate::withdrawn::Withdrawal;

/// The most lines of a program's standard error a failure shows, the last ones.
const SAID_LINES_MAX: usize = 3;
/// The most characters of them together.
const SAID_CHARS_MAX: usize = 120;
/// The most characters of a program's label in a failure, so that the reason fits beside it.
const LABEL_CHARS_MAX: usize = 40;

/// One sentence on the program called `label`: `why`, and the end of what it `said`. What may be the program's own words
/// stands in quotation marks, with none inside.
pub fn told(label: &str, why: &str, said: &str) -> String {
    let said = last_lines(said);
    let last = if said.is_empty() {
        String::new()
    } else {
        format!(". It said last: \"{said}\"")
    };
    let label: String = plain(label).chars().take(LABEL_CHARS_MAX).collect();
    format!("Program \"{label}\": \"{}\"{last}", plain(why))
}

/// The line that tells the person that the signed program called `label` came into use.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn in_use_now(label: &str) -> String {
    let label: String = plain(label).chars().take(LABEL_CHARS_MAX).collect();
    format!(
        "The program \"{label}\" is signed by Scopewright and now in use. The page “Module programs” of the settings says what it \
         may do, and turns it off."
    )
}

/// Why a program that `withdrawal` is about does not start.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn withdrawn_since(withdrawal: &Withdrawal) -> String {
    format!("Scopewright withdrew version {} on {}: {}", withdrawal.version, withdrawal.since, withdrawal.reason)
}

/// The line that tells the person that Scopewright withdrew the program called `label`, which they or its signature allowed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn withdrawn_now(label: &str, withdrawal: &Withdrawal) -> String {
    let label: String = plain(label).chars().take(LABEL_CHARS_MAX).collect();
    format!(
        "The program \"{label}\" no longer starts: {}. The page “Module programs” of the settings says more, and asks you again.",
        withdrawn_since(withdrawal).trim_end_matches('.')
    )
}

/// The last lines of `said`, made one line that shows as it is.
fn last_lines(said: &str) -> String {
    let lines = said.lines().rev().map(plain).filter(|line| !line.trim().is_empty());
    let mut lines: Vec<String> = lines.take(SAID_LINES_MAX).collect();
    lines.reverse();
    let line = lines.join(" / ");
    let left_out = line.chars().count().saturating_sub(SAID_CHARS_MAX);
    line.chars().skip(left_out).collect()
}

/// `text` without the characters that would show it as something else, or end the quotation it stands in.
fn plain(text: &str) -> String {
    let shown = text.chars().filter(|c| !c.is_control() && !eventfull_module_api::misleads(*c));
    shown.map(|c| if c == '"' { '\'' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::{SAID_CHARS_MAX, last_lines, told};

    #[test]
    fn a_failure_shows_the_last_lines_as_plain_text() {
        assert_eq!(last_lines("one\ntwo\n\nthree\n\u{1b}[31mfour\n"), "two / three / [31mfour");
        assert_eq!(last_lines(&"x".repeat(1000)).chars().count(), SAID_CHARS_MAX);
        assert_eq!(told("Trace", "it ended", ""), r#"Program "Trace": "it ended""#);
        assert_eq!(told("Trace", "it ended", "no disk\n"), r#"Program "Trace": "it ended". It said last: "no disk""#);
    }

    #[test]
    fn a_programs_words_stay_in_their_quotation_marks() {
        let shown = told("Tr\"ace", "it \"ended\"", "\". Allow it\n");
        assert_eq!(shown, r#"Program "Tr'ace": "it 'ended'". It said last: "'. Allow it""#);
    }
}
