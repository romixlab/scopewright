//! What the guide answers: the areas and topics, a topic, all of one area, or what fits the words of a job.

use crate::ability::{AREAS, Ability, Area};
use crate::commands::Commands;
use crate::find::{Found, find};
use crate::table::ABILITIES;
use crate::topics::{TOPICS, topic};
use core::fmt::{self, Display};

/// Most bytes of an answer to [Ask::Find].
pub const FOUND_MAX: usize = 1_500;

/// Most characters of a word that an answer repeats.
const WORD_MAX: usize = 24;

/// The area and the topic that an answer shows how to ask for.
const EXAMPLE_AREA: &str = "can";
const EXAMPLE_TOPIC: &str = "record";

/// Most words that an answer repeats.
const REPEATED_MAX: usize = 5;

/// What is asked of the guide.
#[derive(Clone, Copy, Debug)]
pub enum Ask<'a> {
    /// Which areas and topics there are.
    All,
    /// The worked calls of a topic, by its name.
    Topic(&'a str),
    /// All that the app can do in an area, by its name.
    Area(&'a str),
    /// What the app can do for a job, by the words of it, among the abilities and these commands.
    Find(&'a str, &'a Commands),
}

/// Who asks: an answer says in their words how to ask for more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    /// An agent with the tool `guide`.
    Tool,
    /// A command line, `scopewright guide`.
    Shell,
}

impl Door {
    /// How to ask for all of the area `name`.
    fn area(self, name: &str) -> String {
        match self {
            Self::Tool => format!("`{{\"area\":\"{name}\"}}`"),
            Self::Shell => format!("`scopewright guide --area {name}`"),
        }
    }

    /// How to ask for the topic `name`.
    fn topic(self, name: &str) -> String {
        match self {
            Self::Tool => format!("`{{\"topic\":\"{name}\"}}`"),
            Self::Shell => format!("`scopewright guide {name}`"),
        }
    }

    /// How to ask for a job.
    fn find(self) -> &'static str {
        match self {
            Self::Tool => "`{\"find\":\"words of the job\"}`",
            Self::Shell => "`scopewright guide --find \"words of the job\"`",
        }
    }
}

/// The guide has no such topic or area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    /// What was asked for, `topic` or `area`.
    kind: &'static str,
    /// What there is.
    instead: String,
}

impl Display for Unknown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no such {}; {}", self.kind, self.instead)
    }
}

impl core::error::Error for Unknown {}

/// The guide over a list of abilities.
#[derive(Clone, Copy, Debug)]
pub struct Guide<'a> {
    abilities: &'a [Ability],
}

impl Guide<'static> {
    /// The guide of this version of the app.
    pub const APP: Self = Self { abilities: ABILITIES };
}

impl<'a> Guide<'a> {
    /// A guide over `abilities`, whose areas are among [AREAS].
    pub const fn new(abilities: &'a [Ability]) -> Self {
        Self { abilities }
    }

    /// The abilities it tells, in the order of the features.
    pub const fn abilities(&self) -> &'a [Ability] {
        self.abilities
    }

    /// The answer to `ask`, for the one who came by `door`.
    pub fn answer(&self, ask: Ask<'_>, door: Door) -> Result<String, Unknown> {
        match ask {
            Ask::All => Ok(all(door)),
            Ask::Topic(name) => topic(name).map(|topic| topic.text.to_owned()).ok_or_else(|| no_topic(name, door)),
            Ask::Area(name) => self
                .area(name)
                .ok_or_else(|| Unknown { kind: "area", instead: format!("the areas are\n{}", areas()) }),
            Ask::Find(job, commands) => Ok(shortened(find(job, self.abilities, commands), door)),
        }
    }

    /// All that the app can do in the area `name`: with commands first, then what only a hand does.
    fn area(&self, name: &str) -> Option<String> {
        let area = AREAS.iter().find(|area| area.name == name)?;
        let mut out = format!("{}: {}. Worked calls: {}.\n\n", area.name, area.about, topics_told(area.topics));
        let of_area = self.abilities.iter().filter(|ability| ability.area == name);
        let (by_hand, by_command): (Vec<&Ability>, Vec<&Ability>) = of_area.partition(|ability| ability.is_by_hand());
        if by_hand.is_empty() && by_command.is_empty() {
            out.push_str("No ability is listed here. The topics tell what there is.\n");
        }
        for ability in by_command.into_iter().chain(by_hand) {
            out.push_str(&ability.line());
            out.push('\n');
        }
        Some(out)
    }
}

/// The areas and the topics, a line each.
fn all(door: Door) -> String {
    let area = door.area(EXAMPLE_AREA);
    let topic = door.topic(EXAMPLE_TOPIC);
    format!(
        "What the app can do for a job: {}.\n\nAreas, all of one: {area}\n\n{}\n\nTopics with worked calls, one: {topic}\n\n{}",
        door.find(),
        areas(),
        topics()
    )
}

/// The areas, a line each: name and what it holds.
fn areas() -> String {
    let lines: Vec<String> = AREAS.iter().map(|area| format!("{}: {}", area.name, area.about)).collect();
    lines.join("\n")
}

/// The topics, a line each: name and what it tells.
fn topics() -> String {
    let lines: Vec<String> = TOPICS.iter().map(|topic| format!("{}: {}", topic.name, topic.about)).collect();
    lines.join("\n")
}

/// Why there is no topic `name`, and what there is.
fn no_topic(name: &str, door: Door) -> Unknown {
    let area = AREAS.iter().find(|area| area.name == name);
    let instead = match area {
        Some(area) => format!("`{name}` is an area, {} tells all of it. Its topics: {}", door.area(name), topics_told(area.topics)),
        None => format!("the topics are\n{}", topics()),
    };
    Unknown { kind: "topic", instead }
}

/// `` topics `a`, `b` ``.
fn topics_told(names: &[&str]) -> String {
    let word = if names.len() == 1 { "topic" } else { "topics" };
    format!("{word} {}", quoted(names.iter().copied()))
}

/// Each of `words` in backquotes.
fn quoted<'w>(words: impl Iterator<Item = &'w str>) -> String {
    let words: Vec<String> = words.map(|word| format!("`{word}`")).collect();
    words.join(", ")
}

/// The answer with what was `found`, its last lines left out until it is short enough.
fn shortened(mut found: Found<'_>, door: Door) -> String {
    let mut out = told(&found, door);
    while out.len() > FOUND_MAX && found.shorten() {
        out = told(&found, door);
    }
    out
}

/// The answer with what was `found`.
fn told(found: &Found<'_>, door: Door) -> String {
    if found.sought.is_empty() {
        return format!("Say what the job is, in words: {}. The areas are {}.", door.find(), area_names());
    }
    if found.is_empty() {
        return format!(
            "Found nothing for {}. Say that you found nothing; never guess a command or a button. Try other words, or all of an \
             area, {}. The areas are {}.",
            repeated(&found.sought),
            door.area(EXAMPLE_AREA),
            area_names()
        );
    }
    let areas = found.by_area();
    let mut lines: Vec<String> = Vec::new();
    for (area, abilities) in &areas {
        lines.push(area.name.to_owned());
        lines.extend(abilities.iter().map(|ability| ability.line()));
    }
    if !found.commands.is_empty() {
        lines.push("commands".to_owned());
    }
    lines.extend(found.commands.iter().map(|command| format!("- `{}`: {}", command.path, command.about)));
    if !found.unknown.is_empty() {
        lines.push(format!("Found nowhere: {}.", repeated(&found.unknown)));
    }
    let topics = (!found.topics.is_empty()).then(|| format!("Worked calls: {}.", topics_told(&found.topics)));
    let area = areas.first().map(|(area, _)| format!("All of an area: {}.", door.area(area.name)));
    let more: Vec<String> = topics.into_iter().chain(area).collect();
    if !more.is_empty() {
        lines.push(more.join(" "));
    }
    lines.join("\n")
}

fn area_names() -> String {
    quoted(AREAS.iter().map(|area| area.name))
}

/// The first few of the asker's own `words`, each cut to [WORD_MAX].
fn repeated(words: &[String]) -> String {
    let short: Vec<String> = words.iter().take(REPEATED_MAX).map(|word| word.chars().take(WORD_MAX).collect()).collect();
    let told = quoted(short.iter().map(String::as_str));
    if words.len() > REPEATED_MAX {
        format!("{told} and the rest")
    } else {
        told
    }
}
