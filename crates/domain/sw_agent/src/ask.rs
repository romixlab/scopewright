//! The line that hands something of the timeline to an agent.

/// Most bytes of a line handed over.
pub const LINE_MAX: usize = 256;

/// `link` and what it is, as one line for an agent's prompt: `[sw:14 I2C1, 12.4 to 13.1 ms, 38 transfers]`. Text of a
/// device or a file may stand in `what`: control characters are left out, and past [LINE_MAX] it is cut at a character.
/// The person presses Enter, never the app.
pub fn line_of(link: &str, what: &str) -> String {
    let clean = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
    let mut line = format!("[{} {}", clean(link), clean(what));
    let room = LINE_MAX - 1;
    if line.len() > room {
        line.truncate(line.floor_char_boundary(room));
    }
    line.push(']');
    line
}

#[cfg(test)]
mod tests {
    use super::{LINE_MAX, line_of};

    #[test]
    fn a_line_holds_no_control_character_and_is_bounded() {
        assert_eq!(line_of("sw:14", "I2C1,\r\n 12.4 ms\x1b[31m"), "[sw:14 I2C1, 12.4 ms[31m]");
        let long = line_of("sw:1", &"µ".repeat(400));
        assert!(long.len() <= LINE_MAX && long.ends_with("µ]"), "{long}");
    }
}
