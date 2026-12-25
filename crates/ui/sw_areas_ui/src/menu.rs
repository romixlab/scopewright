//! What a drawing offers: Comment, Send to agent, Prepare a bug report, Copy picture (PLAT-79).

use sw_agent::TileId;

/// The submenu with an entry for each of several agents.
const SEND: &str = "Send to agent";

/// What the person chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Write a comment on it.
    Comment,
    /// The agent in this tile gets it.
    Give(TileId),
    /// A tile to start an agent in opens, and the drawing waits for it.
    StartAgent,
    /// The report window opens with it.
    Report,
    /// Its picture goes to the clipboard.
    CopyPicture,
}

/// What can be done with a drawing now. A reason in place of a yes stands on the entry's card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The agents of its project, each with its name; the reason when none can get it.
    pub agents: Result<Vec<(TileId, String)>, String>,
    /// Whether it takes a comment.
    pub comment: Result<(), String>,
    /// Whether a report can be made.
    pub report: Result<(), String>,
    /// Whether its picture is there.
    pub picture: Result<(), String>,
}

/// An entry of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What choosing it does.
    pub choice: Choice,
    /// Its text.
    pub label: String,
    /// What it does, for its card.
    pub about: String,
    /// The submenu it is in.
    pub menu: Option<&'static str>,
    /// Why it cannot be used.
    pub off: Option<String>,
}

impl Entry {
    fn new(choice: Choice, label: impl Into<String>, about: &str, can: &Result<(), String>) -> Self {
        Self {
            choice,
            label: label.into(),
            about: about.to_owned(),
            menu: None,
            off: can.as_ref().err().cloned(),
        }
    }
}

/// The entries of the menu for `offer`, in their order.
pub fn entries(offer: &Offer) -> Vec<Entry> {
    let comment = Entry::new(Choice::Comment, "Comment", "Writes a comment on it, saved in the project", &offer.comment);
    let mut entries = vec![comment];
    entries.extend(agents(&offer.agents));
    entries.push(Entry::new(
        Choice::Report,
        "Prepare a bug report",
        "Opens a report about the app with it. Nothing leaves before you send it",
        &offer.report,
    ));
    entries.push(Entry::new(Choice::CopyPicture, "Copy picture", "Puts its picture on the clipboard", &offer.picture));
    entries
}

/// The entries that hand it to an agent: one with the name of the only agent, one for each of several in a submenu, or
/// one that starts an agent.
fn agents(agents: &Result<Vec<(TileId, String)>, String>) -> Vec<Entry> {
    const GIVES: &str = "Puts a link to it on the agent's prompt; you add the question and press Enter";
    match agents.as_deref() {
        Err(why) => vec![Entry::new(Choice::StartAgent, SEND, GIVES, &Err(why.clone()))],
        Ok([]) => {
            let about = "Opens a tile to start an agent in. It gets a link to this once its prompt is ready";
            vec![Entry::new(Choice::StartAgent, "Start an agent", about, &Ok(()))]
        }
        Ok([(tile, name)]) => vec![Entry::new(Choice::Give(*tile), format!("Send to {name}"), GIVES, &Ok(()))],
        Ok(several) => {
            let one = |(tile, name): &(TileId, String)| Entry {
                menu: Some(SEND),
                ..Entry::new(Choice::Give(*tile), name, GIVES, &Ok(()))
            };
            several.iter().map(one).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(agents: &[(u64, &str)]) -> Offer {
        let agents = agents.iter().map(|(tile, name)| (TileId(*tile), (*name).to_owned())).collect();
        Offer {
            agents: Ok(agents),
            comment: Ok(()),
            report: Ok(()),
            picture: Ok(()),
        }
    }

    fn labels(offer: &Offer) -> Vec<String> {
        entries(offer).into_iter().map(|entry| entry.label).collect()
    }

    #[test]
    fn the_entry_for_agents_goes_by_how_many_there_are() {
        assert_eq!(labels(&offer(&[]))[1], "Start an agent");
        assert_eq!(labels(&offer(&[(1, "Claude")]))[1], "Send to Claude");
        let several = entries(&offer(&[(1, "Claude"), (2, "Codex")]));
        let menu: Vec<_> = several.iter().filter(|entry| entry.menu == Some(SEND)).map(|entry| entry.choice).collect();
        assert_eq!(menu, [Choice::Give(TileId(1)), Choice::Give(TileId(2))]);
    }

    #[test]
    fn an_entry_that_cannot_be_used_stays_and_says_why() {
        let why = "Open or record a project first: a comment is saved in it".to_owned();
        let without = Offer {
            comment: Err(why.clone()),
            agents: Err("no project".to_owned()),
            ..offer(&[])
        };
        let entries = entries(&without);
        assert_eq!(entries.len(), 4, "every entry stays");
        assert_eq!(entries[0].off, Some(why));
        assert_eq!(entries[1].off.as_deref(), Some("no project"));
    }
}
