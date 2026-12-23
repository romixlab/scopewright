//! The card of a device panel, whose foot also says what the panel's last request came to.

use egui::Ui;
use ve_device::{PanelCard, PanelShown, State};
use ve_theme::segments::Picture;

/// The card a panel of a device draws in, from [DevicePanel::card](crate::DevicePanel::card).
///
/// Its foot holds one note of the panel, which stands as long as the panel gives it, and after it what the last request
/// did or why it was refused.
#[must_use = "draw it with `show`"]
pub struct DeviceCard<'a> {
    card: PanelCard<'a>,
    foot: Foot<'a>,
    last: Option<&'a Result<String, String>>,
}

/// What the foot says: the matter in the colour of its kind, then what follows from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Foot<'a> {
    kind: Kind,
    matter: &'a str,
    then: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Quiet,
    Warning,
    Trouble,
}

impl<'a> DeviceCard<'a> {
    pub(crate) fn new(card: PanelCard<'a>, last: Option<&'a Result<String, String>>) -> Self {
        Self { card, foot: Foot::default(), last }
    }

    /// How the device stands, as [PanelCard::state].
    pub fn state(self, state: State) -> Self {
        Self { card: self.card.state(state), ..self }
    }

    /// A button of the head, as [PanelCard::action].
    pub fn action(self, sign: Picture, name: &'a str, about: &'a str) -> Self {
        Self { card: self.card.action(sign, name, about), ..self }
    }

    /// What this device never offers, as [PanelCard::not_here].
    pub fn not_here(self, what: &'a str, why: &'a str) -> Self {
        Self { card: self.card.not_here(what, why), ..self }
    }

    /// The panel's note at the foot in quiet words. The last of the notes given stands.
    pub fn note(self, text: &'a str) -> Self {
        self.with(Kind::Quiet, "", text)
    }

    /// The panel's note at the foot about something to look at: `matter` in amber, then what follows or what helps.
    pub fn warning(self, matter: &'a str, then: &'a str) -> Self {
        self.with(Kind::Warning, matter, then)
    }

    /// The panel's note at the foot about something that went wrong: `matter` in the red of trouble, then what follows
    /// or what helps.
    pub fn trouble(self, matter: &'a str, then: &'a str) -> Self {
        self.with(Kind::Trouble, matter, then)
    }

    fn with(self, kind: Kind, matter: &'a str, then: &'a str) -> Self {
        Self { foot: Foot { kind, matter, then }, ..self }
    }

    /// Draws the card as wide as the room given, as [PanelCard::show].
    pub fn show<R>(self, ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> PanelShown<R> {
        let (kind, matter, then) = joined(self.foot, self.last);
        let card = match kind {
            Kind::Quiet if then.is_empty() => self.card,
            Kind::Quiet => self.card.note(&then),
            Kind::Warning => self.card.warning(&matter, &then),
            Kind::Trouble => self.card.trouble(&matter, &then),
        };
        card.show(ui, body)
    }
}

/// The foot with the last request in it. A refusal comes first unless the panel itself has trouble to tell; what was
/// done comes last.
fn joined(foot: Foot<'_>, last: Option<&Result<String, String>>) -> (Kind, String, String) {
    let sentences = |parts: [&str; 2]| parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    match last {
        Some(Err(why)) if foot.kind != Kind::Trouble => (Kind::Trouble, why.clone(), sentences([foot.matter, foot.then])),
        Some(Ok(said) | Err(said)) => (foot.kind, foot.matter.to_owned(), sentences([foot.then, said])),
        None => (foot.kind, foot.matter.to_owned(), foot.then.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(foot: Foot<'_>, last: Result<&str, &str>) -> (Kind, String, String) {
        joined(foot, Some(&last.map(str::to_owned).map_err(str::to_owned)))
    }

    #[test]
    fn what_was_done_follows_the_panels_own_note() {
        let done = Ok("The pull-ups are on.");
        assert_eq!(text(Foot::default(), done), (Kind::Quiet, String::new(), "The pull-ups are on.".into()));
        let held = Foot { then: "SBU pins: UART.", ..Foot::default() };
        assert_eq!(text(held, done), (Kind::Quiet, String::new(), "SBU pins: UART. The pull-ups are on.".into()));
        let cut = Foot { kind: Kind::Trouble, matter: "Cut at 1.4 A.", then: "" };
        assert_eq!(text(cut, done), (Kind::Trouble, "Cut at 1.4 A.".into(), "The pull-ups are on.".into()));
    }

    #[test]
    fn a_refusal_is_trouble_and_hides_nothing() {
        let refused = Err("In use by the meter.");
        let held = Foot { then: "SBU pins: UART.", ..Foot::default() };
        assert_eq!(text(held, refused), (Kind::Trouble, "In use by the meter.".into(), "SBU pins: UART.".into()));
        let cut = Foot {
            kind: Kind::Trouble,
            matter: "Cut at 1.4 A.",
            then: "Lower the load.",
        };
        let both = (Kind::Trouble, "Cut at 1.4 A.".into(), "Lower the load. In use by the meter.".into());
        assert_eq!(text(cut, refused), both);
    }
}
