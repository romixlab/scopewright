//! One entry a lane's menu offers ([Offer]), as each analysis builds its own.

/// The submenu of analyses on a track's lane.
pub const ANALYSE: &str = "Analyse";
/// The submenu of what makes a track of a series lane (TL-283).
pub const OPERATORS: &str = "Operators";

/// One entry a track's lane offers: a command of the session, or a result's own setting, ticked where it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The host's name of the command, reported back when it is chosen.
    pub id: String,
    /// What the entry says, a verb first.
    pub label: String,
    /// What it does, shown on hover.
    pub hover: String,
    /// Why it does nothing now and what would let it; `None`: it can be chosen.
    pub off: Option<String>,
    /// The submenus it sits in, outermost first (`["Analyse"]`); empty: the menu itself.
    pub menu: Vec<String>,
    /// For a choice among others, whether it holds now: shown ticked; `None`: a command.
    pub checked: Option<bool>,
}

/// The entry `id` of a result's own menu that removes it: what it says, and on hover.
pub(crate) fn remove(id: &str, (label, hover): (&str, &str)) -> Offer {
    Offer {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    }
}

/// An entry of submenu `menu` that is ticked when `holds`.
pub(crate) fn choice(id: String, label: String, hover: String, (menu, holds): (&str, bool)) -> Offer {
    Offer {
        id,
        label,
        hover,
        off: None,
        menu: vec![menu.to_owned()],
        checked: Some(holds),
    }
}
