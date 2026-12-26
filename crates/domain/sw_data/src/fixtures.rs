//! What the tests of data share.

/// Names that no entry and no file taken out may have, each with why.
pub const HOSTILE_NAMES: &[(&str, &str)] = &[
    ("", "it is empty"),
    (".", "it is the folder itself"),
    ("..", "it is the folder above"),
    ("a/b", "it holds a separator"),
    ("..\\up", "it holds a separator of Windows"),
    ("C:evil", "it names a drive of Windows"),
    ("photo.jpg:hidden", "it names a hidden stream of a file of Windows"),
    ("a\0b", "it holds a zero"),
    ("two\nlines", "it holds a line end"),
    ("\u{1b}[31mred", "it steers a terminal"),
    ("gpj.\u{202e}exe", "it turns the direction of the text, which hides its end"),
    ("a\u{2066}b", "it turns the direction of the text"),
    ("a\u{3164}b", "it holds a letter that shows nothing"),
    ("a\u{ad}b", "it holds a hyphen that shows nothing"),
    ("CON", "it is a device of Windows"),
    ("nul.txt", "it is a device of Windows"),
    ("Com1.log", "it is a device of Windows"),
    ("LPT\u{b9}", "it is a device of Windows"),
    ("name.", "Windows drops its last dot"),
    ("name ", "Windows drops its last space"),
];

/// Names in many scripts that are fine.
pub const GOOD_NAMES: &[&str] = &[
    "efficiency",
    "setup photo 3.JPG",
    ".gitignore",
    "Wirkungsgrad \u{fc}ber Last.csv",
    "\u{6e2c}\u{5b9a} 12.png",
    "console.txt",
    "com10",
    "a..b",
    "\u{1f50b}.md",
];
