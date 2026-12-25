//! A drawing on its way to what takes it: its picture, what was picked, and what the person chose.

use im_promise::{Failure, Promise};
use sw_api::sw_api_types::SessionId;
use sw_areas_ui::menu::Choice;
use sw_commands::{AreaHold, AreaPictures, Commands};

use super::asks::AskId;
use super::board::{DrawingId, Spot};
use super::kept::area_of;
use crate::context::Under;
use crate::scene::Shown;

/// The picture of a drawing.
pub(super) enum Photo {
    /// It is on its way.
    Coming(Promise<AreaPictures, String>),
    /// It is there; what the widgets tell is still to come.
    Taken(AreaPictures),
    /// The area is kept.
    Kept(AreaHold),
    /// There is none, and why.
    Failed(String),
}

/// A drawing until something takes its area.
pub(super) struct Selection {
    pub(super) id: DrawingId,
    pub(super) spot: Spot,
    pub(super) session: SessionId,
    /// What was picked, in one line.
    pub(super) head: String,
    pub(super) photo: Photo,
    /// What the widgets under it were asked.
    pub(super) ask: AskId,
    /// No timeline takes it as its own selection.
    pub(super) is_area: bool,
    pub(super) has_menu: bool,
    /// What the person chose, until the area is kept.
    pub(super) chosen: Option<Choice>,
    /// The person selected something else since: it does not come back as the selection.
    pub(super) is_left: bool,
}

impl Selection {
    /// Whether the area is still on its way.
    pub(super) fn is_waiting(&self) -> bool {
        matches!(self.photo, Photo::Coming(_) | Photo::Taken(_))
    }

    /// Another one on the same area, for `choice`; `None` while the area is on its way.
    pub(super) fn again(&self, choice: Choice) -> Option<Self> {
        let photo = match &self.photo {
            Photo::Kept(area) => Photo::Kept(area.clone()),
            Photo::Failed(why) => Photo::Failed(why.clone()),
            Photo::Coming(_) | Photo::Taken(_) => return None,
        };
        Some(Self {
            id: self.id,
            spot: self.spot.clone(),
            session: self.session,
            head: self.head.clone(),
            photo,
            ask: self.ask,
            is_area: self.is_area,
            has_menu: false,
            chosen: Some(choice),
            is_left: self.is_left,
        })
    }

    /// Takes the picture once it is there.
    pub(super) fn develop(&mut self) {
        if let Photo::Coming(coming) = &mut self.photo
            && let Some(taken) = coming.take()
        {
            self.photo = match taken {
                Ok(pictures) => Photo::Taken(pictures),
                Err(why) => Photo::Failed(text(why)),
            };
        }
    }

    /// Keeps the area with its picture and with what lay `under` it.
    pub(super) fn keep(&mut self, commands: &Commands, under: Under) {
        let photo = core::mem::replace(&mut self.photo, Photo::Failed(String::new()));
        let Photo::Taken(pictures) = photo else {
            self.photo = photo;
            return;
        };
        if let Some(head) = head_of(&under) {
            self.head = head;
        }
        let area = area_of(&self.spot.outline, Some(self.session), (&pictures.shown.about, under));
        self.photo = match commands.keep_area(area, pictures) {
            Ok(area) => Photo::Kept(area),
            Err(why) => Photo::Failed(why.to_string()),
        };
    }
}

/// What the widgets `under` a drawing say was picked, in one line: "Event table: 3 rows, 2 columns".
fn head_of(under: &Under) -> Option<String> {
    let first = under.widgets.iter().find(|widget| !widget.title.as_str().is_empty())?;
    let (title, line) = (first.title.as_str(), first.line.as_str());
    let head = if line.is_empty() {
        title.to_owned()
    } else {
        format!("{title}: {line}")
    };
    let told = u32::try_from(under.widgets.len()).unwrap_or(u32::MAX);
    match told.saturating_add(under.left_out.get()).saturating_sub(1) {
        0 => Some(head),
        1 => Some(format!("{head}, and 1 more widget")),
        more => Some(format!("{head}, and {more} more widgets")),
    }
}

/// What a call that failed says.
pub(super) fn text(why: Failure<String>) -> String {
    match why {
        Failure::Failed { error, .. } => error,
        failed => failed.to_string(),
    }
}

/// Whether what `spot` was drawn on is shown in one of `windows`.
pub(super) fn is_shown(spot: &Spot, windows: &[Shown]) -> bool {
    let window = windows.iter().find(|shown| shown.id == spot.window);
    window.is_some_and(|shown| shown.page == spot.ground || shown.tiles.iter().any(|tile| tile.ground() == Some(spot.ground)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{Holds, WidgetContextOwned, cut_list, cut_text};
    use ww_si::Count;

    fn widget(title: &str, line: &str) -> WidgetContextOwned {
        WidgetContextOwned {
            tile: None,
            kind: cut_text("event table"),
            title: cut_text(title),
            source: None,
            holds: Holds::Recorded,
            line: cut_text(line),
            fields: cut_list([]),
            cells: None,
        }
    }

    fn head(widgets: Vec<WidgetContextOwned>, left_out: u32) -> Option<String> {
        head_of(&Under { widgets, left_out: Count::new(left_out), time: None })
    }

    #[test]
    fn the_head_says_what_was_picked_in_one_line() {
        let table = || widget("Event table", "3 rows, 2 columns");
        assert_eq!(head(vec![table()], 0).as_deref(), Some("Event table: 3 rows, 2 columns"));
        assert_eq!(head(vec![widget("Devices", "")], 0).as_deref(), Some("Devices"));
        let several = head(vec![table(), widget("Devices", "")], 1);
        assert_eq!(several.as_deref(), Some("Event table: 3 rows, 2 columns, and 2 more widgets"));
        assert_eq!(head(Vec::new(), 0), None, "the tile's title stays");
    }
}
