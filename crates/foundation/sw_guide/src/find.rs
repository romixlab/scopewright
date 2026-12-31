//! The search over what the app can do: it counts the words of a job in each line, and a rare word weighs more.
//!
//! Plain counting without a model or an index file: the same words give the same answer each time.

use crate::ability::{AREAS, Ability, Area};
use crate::commands::{Command, Commands};
use crate::topics::{TOPICS, Topic};
use crate::words::{Can, Word, words};
use core::cmp::Reverse;

/// Most lines of an answer.
const LINES_MAX: usize = 8;

/// Most commands among them, which no line of an ability names.
const COMMANDS_MAX: usize = 3;

/// Most topics an answer sends to.
const TOPICS_MAX: usize = 3;

/// Most words of a job that are looked for; the rest of a longer text is left out.
const WORDS_MAX: usize = 32;

/// The weight of a word in the sentence of a line or among its other words.
const SAID: u32 = 2;

/// The weight of a word in the path of a command, the name of an area or a heading.
const NAMED: u32 = 1;

/// A line is told when its score is more than this part of the best one.
const LINE_PART: u32 = 3;

/// A command that no line names, or a topic, is told when its score is more than this part of the best one.
const OTHER_PART: u32 = 2;

/// What the search found for the words of a job.
#[derive(Debug)]
pub(crate) struct Found<'a> {
    /// The words that were looked for, as they were written.
    pub(crate) sought: Vec<String>,
    /// Those of them that stand in no line, no command and no topic.
    pub(crate) unknown: Vec<String>,
    /// The abilities, the best first.
    pub(crate) abilities: Vec<&'a Ability>,
    /// The commands that no ability of the answer names.
    pub(crate) commands: Vec<&'a Command>,
    /// The topics with worked calls.
    pub(crate) topics: Vec<&'static str>,
}

impl<'a> Found<'a> {
    /// Whether nothing fits the job.
    pub(crate) fn is_empty(&self) -> bool {
        self.abilities.is_empty() && self.commands.is_empty()
    }

    /// Leaves out the line that fits least; whether there was one.
    pub(crate) fn shorten(&mut self) -> bool {
        self.commands.pop().is_some() || self.abilities.pop().is_some()
    }

    /// The abilities under their areas, the area with the best line first.
    pub(crate) fn by_area(&self) -> Vec<(&'static Area, Vec<&'a Ability>)> {
        by_area(&self.abilities)
    }
}

/// The words of one line, command or topic, each with its weight there.
struct Text(Vec<(String, u32)>);

impl Text {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn with(mut self, text: &str, can: Can, weight: u32) -> Self {
        self.0.extend(words(text, can).into_iter().map(|word| (word.stem, weight)));
        self
    }

    fn of_ability(ability: &Ability) -> Self {
        let text = Self::new().with(ability.can, Can::Verb, SAID).with(ability.area, Can::Bus, NAMED);
        let text = ability.words.iter().fold(text, |text, other| text.with(other, Can::Bus, SAID));
        ability.reach.iter().fold(text, |text, reach| text.with(&apart(reach), Can::Bus, NAMED))
    }

    fn of_command(command: &Command) -> Self {
        Self::new()
            .with(&command.path.replace('_', " "), Can::Bus, NAMED)
            .with(&command.about, Can::Verb, NAMED)
    }

    fn of_topic(topic: &Topic) -> Self {
        let headings = topic.text.lines().filter(|line| line.starts_with('#'));
        let text = Self::new().with(topic.name, Can::Bus, SAID).with(topic.about, Can::Verb, SAID);
        headings.fold(text, |text, heading| text.with(heading, Can::Verb, NAMED))
    }

    /// What the word `stem` weighs here; 0 where it is not.
    fn weight_of(&self, stem: &str) -> u32 {
        self.0.iter().filter(|(known, _)| known == stem).map(|(_, weight)| *weight).max().unwrap_or(0)
    }
}

/// `reach` with the words of a name apart: `open_widget#HeatMap` as `open widget#Heat Map`.
fn apart(reach: &str) -> String {
    let mut out = String::with_capacity(reach.len());
    let mut was_small = false;
    for letter in reach.chars() {
        if letter == '_' || (was_small && letter.is_uppercase()) {
            out.push(' ');
        }
        if letter != '_' {
            out.push(letter);
        }
        was_small = letter.is_lowercase();
    }
    out
}

/// The words of a job, each with how rare it is.
struct Sought(Vec<(Word, u32)>);

impl Sought {
    /// Weighs each word of `job` by how few of `texts` have it; one that none has weighs nothing.
    fn new(job: &str, texts: &[&Text]) -> Self {
        let mut all = words(job, Can::Asked);
        all.truncate(WORDS_MAX);
        let weigh = |word: Word| {
            let having = texts.iter().filter(|text| text.weight_of(&word.stem) > 0).count();
            let rarity = texts.len().checked_div(having).and_then(usize::checked_ilog2);
            (word, rarity.map_or(0, |rarity| rarity.saturating_add(1)))
        };
        Self(all.into_iter().map(weigh).collect())
    }

    fn score(&self, text: &Text) -> u32 {
        self.0
            .iter()
            .map(|(word, rarity)| rarity.saturating_mul(text.weight_of(&word.stem)))
            .fold(0, u32::saturating_add)
    }

    /// Those of `all` that fit, the best first; of two alike the one that came first.
    fn ranked<'t, T>(&self, all: impl Iterator<Item = (&'t T, Text)>) -> Vec<(&'t T, u32)> {
        let mut ranked: Vec<(&T, u32)> = all.map(|(one, text)| (one, self.score(&text))).filter(|(_, score)| *score > 0).collect();
        ranked.sort_by_key(|(_, score)| Reverse(*score));
        ranked
    }
}

/// What of `abilities` and `commands` fits `job`.
pub(crate) fn find<'a>(job: &str, abilities: &'a [Ability], commands: &'a Commands) -> Found<'a> {
    let by_ability: Vec<(&Ability, Text)> = abilities.iter().map(|one| (one, Text::of_ability(one))).collect();
    let by_command: Vec<(&Command, Text)> = commands.all().iter().map(|one| (one, Text::of_command(one))).collect();
    let by_topic: Vec<(&Topic, Text)> = TOPICS.iter().map(|one| (one, Text::of_topic(one))).collect();
    let mut texts: Vec<&Text> = by_ability.iter().map(|(_, text)| text).collect();
    texts.extend(by_command.iter().map(|(_, text)| text));
    texts.extend(by_topic.iter().map(|(_, text)| text));
    let sought = Sought::new(job, &texts);

    let lines = sought.ranked(by_ability.into_iter());
    let others = sought.ranked(by_command.into_iter());
    let topics = sought.ranked(by_topic.into_iter());
    let best = [lines.first().map(|(_, score)| *score), others.first().map(|(_, score)| *score)];
    let best = best.into_iter().flatten().max().unwrap_or(0);

    let mut abilities = above(lines, best, LINE_PART);
    abilities.truncate(LINES_MAX);
    let mut commands = above(others, best, OTHER_PART);
    commands.retain(|command| !abilities.iter().any(|ability| names(ability, &command.path)));
    commands.truncate(COMMANDS_MAX.min(LINES_MAX.saturating_sub(abilities.len())));
    Found {
        unknown: sought.0.iter().filter(|(_, rarity)| *rarity == 0).map(|(word, _)| word.written.clone()).collect(),
        sought: sought.0.into_iter().map(|(word, _)| word.written).collect(),
        topics: topics_of(&by_area(&abilities), &above(topics, best, OTHER_PART)),
        abilities,
        commands,
    }
}

/// Those of `ranked` whose score is more than the `part` of the `best`.
fn above<T>(ranked: Vec<(&T, u32)>, best: u32, part: u32) -> Vec<&T> {
    ranked
        .into_iter()
        .filter(|(_, score)| score.saturating_mul(part) > best)
        .map(|(one, _)| one)
        .collect()
}

/// Whether `ability` names the command at `path`, or a prefix of it.
fn names(ability: &Ability, path: &str) -> bool {
    ability.reach.iter().any(|reach| {
        let command = reach.split('#').next().unwrap_or(reach);
        path.strip_prefix(command).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
    })
}

/// `abilities`, the best first, under their areas.
fn by_area<'a>(abilities: &[&'a Ability]) -> Vec<(&'static Area, Vec<&'a Ability>)> {
    let mut out: Vec<(&'static Area, Vec<&'a Ability>)> = Vec::new();
    for &ability in abilities {
        if let Some((_, known)) = out.iter_mut().find(|(area, _)| area.name == ability.area) {
            known.push(ability);
        } else if let Some(area) = AREAS.iter().find(|area| area.name == ability.area) {
            out.push((area, vec![ability]));
        }
    }
    out
}

/// The topics to read: the first one of each of `areas`, then those of `ranked` that fit best themselves.
fn topics_of(areas: &[(&Area, Vec<&Ability>)], ranked: &[&Topic]) -> Vec<&'static str> {
    let of_areas = areas.iter().filter_map(|(area, _)| area.topics.first().copied());
    let mut out: Vec<&'static str> = Vec::new();
    for name in of_areas.chain(ranked.iter().map(|topic| topic.name)) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out.truncate(TOPICS_MAX);
    out
}

#[cfg(test)]
mod tests {
    use super::apart;

    #[test]
    fn the_words_of_a_name_come_apart() {
        assert_eq!(apart("session.analyses.start#HeatMap"), "session.analyses.start#Heat Map");
        assert_eq!(apart("layouts.open_widget#can-bus"), "layouts.open widget#can-bus");
    }
}
