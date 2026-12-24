//! What happened to a script since the person last ran it: which lines an agent changed or took away, and whether the
//! person saw what the script does.

use crate::effects;
use crate::output::clipped;
use std::collections::BTreeSet;
use sw_api_types::ActorId;

/// Most lines kept of those an agent took away, and most said of those it wrote.
const LINES_MAX: usize = 5;
/// Longest text kept of such a line, in bytes.
const LINE_MAX: usize = 64;

/// What happened to a script since the person last ran it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Since {
    /// Per line of the text, the agent that changed it.
    lines: Vec<Option<ActorId>>,
    /// The first lines an agent changed or took away, as they were.
    gone: Vec<String>,
    /// Whether more went than `gone` holds.
    is_cut: bool,
    /// The risky commands the person saw and ran it with.
    seen: BTreeSet<String>,
    /// Whether an agent changed the text after the person saw what it does. The commands say nothing of their
    /// arguments, so the person looks again also when the same ones are called.
    is_unshown: bool,
}

impl Since {
    /// A script of the text `text`, which `agent` wrote; `None` for a person, or when it is not known.
    pub(crate) fn new(text: &str, agent: Option<ActorId>) -> Self {
        Self {
            lines: vec![agent; text.lines().count()],
            is_unshown: agent.is_some(),
            ..Self::default()
        }
    }

    /// The same after its text `was` became `now`, by `agent`; `None` for a person, who knows their own change.
    pub(crate) fn changed(mut self, (was, now): (&str, &str), agent: Option<ActorId>) -> Self {
        let compared = crate::edit::compared((was, self.lines.as_slice()), now, agent);
        if agent.is_some() {
            self.is_unshown = true;
            for line in compared.gone.into_iter().map(str::trim).filter(|line| !line.is_empty()) {
                if self.gone.len() < LINES_MAX {
                    self.gone.push(clipped(line, LINE_MAX).to_owned());
                } else {
                    self.is_cut = true;
                }
            }
        }
        self.lines = compared.authors;
        self
    }

    /// Per line of the text, the agent that changed it.
    pub(crate) fn lines(&self) -> &[Option<ActorId>] {
        &self.lines
    }

    /// What agents did to the script of the text `text`, in words: a sentence of the lines that went, one of those that
    /// came. None where it is as the person ran it.
    pub(crate) fn by_agents(&self, text: &str) -> Vec<String> {
        let mut marked = text.lines().zip(&self.lines).filter(|(_, agent)| agent.is_some());
        let mut came = marked.by_ref().map(|(line, _)| line.trim()).filter(|line| !line.is_empty());
        let first: Vec<_> = came.by_ref().take(LINES_MAX).map(|line| clipped(line, LINE_MAX)).collect();
        let went = said(
            "an agent changed or took away lines since the person last ran the script",
            (&self.gone, self.is_cut),
        );
        let is_cut = came.next().is_some();
        let came = said("an agent wrote these lines since then, or took away what stood before them", (&first, is_cut));
        went.into_iter().chain(came).collect()
    }

    /// Whether the person saw that it does `now`. What only reads needs no look.
    pub(crate) fn saw(&self, now: &BTreeSet<String>) -> bool {
        now.is_empty() || !(self.is_unshown || effects::grew(&self.seen, now))
    }

    /// Notes that the person saw that it does `now`.
    pub(crate) fn sees(&mut self, now: BTreeSet<String>) {
        self.seen = now;
        self.is_unshown = false;
    }

    /// Notes that the person runs it: no line of it is an agent's change since. A run without a look at what it does
    /// is no look.
    pub(crate) fn runs(&mut self) {
        self.lines.fill(None);
        self.gone.clear();
        self.is_cut = false;
    }
}

/// The sentence `what` with `lines` quoted, and that there are more where `is_cut`; `None` for no line.
fn said(what: &str, (lines, is_cut): (&[impl AsRef<str>], bool)) -> Option<String> {
    let quoted: Vec<_> = lines.iter().map(|line| format!("`{}`", line.as_ref())).collect();
    let more = if is_cut { " and more" } else { "" };
    (!quoted.is_empty()).then(|| format!("{what}: {}{more}", quoted.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENT: Option<ActorId> = Some(ActorId(2));

    /// A script of `text` whose one command the person saw and ran.
    fn ran(text: &str) -> Since {
        let mut since = Since::new(text, None);
        since.sees(does());
        since.runs();
        since
    }

    fn does() -> BTreeSet<String> {
        BTreeSet::from(["supply.set".to_owned()])
    }

    #[test]
    fn an_argument_an_agent_changed_is_to_be_seen() {
        let (was, now) = ("supply.set(3.3)", "supply.set(20)");
        let since = ran(was);
        assert!(since.saw(&does()), "the person saw it");
        let mut since = since.changed((was, now), AGENT);
        assert!(!since.saw(&does()), "the same command does something else");
        assert!(since.saw(&BTreeSet::new()), "what only reads needs no look");
        since = since.changed((now, "supply.set(20) "), None);
        assert!(!since.saw(&does()), "the person's own edit is no look at the agent's");
        since.runs();
        assert!(!since.saw(&does()), "nor is a run that showed nothing");
        since.sees(does());
        assert!(since.saw(&does()), "now they saw it");
    }

    #[test]
    fn a_persons_own_edit_needs_no_look() {
        let since = ran("supply.set(3.3)").changed(("supply.set(3.3)", "supply.set(5)"), None);
        assert!(since.saw(&does()), "they wrote it");
        assert!(since.by_agents("supply.set(5)").is_empty(), "and they know what they wrote");
    }

    #[test]
    fn a_line_an_agent_took_away_is_said_until_the_person_runs_it() {
        let (was, now) = ("on_end(off);\n\nsupply.on();", "supply.on();");
        let mut since = ran(was).changed((was, now), AGENT);
        let said = since.by_agents(now);
        assert!(
            said[0].contains("`on_end(off);`") && !said[0].contains("``"),
            "the line, and no blank one: {said:?}"
        );
        assert_eq!(since.lines(), [AGENT], "the line after it is marked");
        since.runs();
        assert_eq!((since.by_agents(now), since.lines()), (Vec::new(), &[None][..]), "the person ran it");
    }

    #[test]
    fn what_is_said_of_a_long_change_is_short_and_says_that_there_is_more() {
        let was: String = (0..100).map(|line| format!("{line}{}\n", "x".repeat(1_000))).collect();
        let went = ran(&was).changed((&was, ""), AGENT).by_agents("");
        let came = ran("").changed(("", &was), AGENT).by_agents(&was);
        for said in [went, came] {
            let [said] = said.as_slice() else {
                panic!("one sentence: {said:?}")
            };
            assert!(said.len() <= sw_script_api::MESSAGE_MAX, "{} bytes fit a finding", said.len());
            assert!(said.ends_with("and more"), "{said}");
        }
    }

    #[test]
    fn a_line_an_agent_only_added_is_said() {
        let (was, now) = ("supply.on();", "let limit = 20;\n\nsupply.on();");
        let mut since = ran(was).changed((was, now), AGENT);
        let said = since.by_agents(now);
        assert!(
            matches!(said.as_slice(), [came] if came.ends_with(": `let limit = 20;`")),
            "that line alone: {said:?}"
        );
        since.runs();
        assert!(since.by_agents(now).is_empty(), "the person ran it with that line");
    }
}
