//! What a drawing offers: Comment, Send to agent, Prepare a bug report, Copy picture (PLAT-79),
//! Record video (PLAT-82), Copy link (PLAT-86).
//!
//! [entries] is the one list of it. [beside] draws the list next to a drawing; the menu of a timeline's selection takes
//! the same entries, and names their choices by [Choice::id].

use egui::containers::menu::menu_style;
use egui::{Align, Area, AreaState, Button, Context, Frame, Id, Key, Layout, Modifiers, Order, Popup, Rect, Response, Ui, Vec2};
use sw_agent::TileId;
use ve_theme::{Tip, UiExt as _};

/// The submenu with an entry for each of several agents.
const SEND: &str = "Send to agent";

/// The submenu that copies a link, and its entries: what each does, its text and its card. A lane's menu has them too.
pub const COPY_LINK: (&str, [(Choice, &str, &str); 2]) = (
    "Copy link",
    [
        (
            Choice::CopyLink,
            "Without the path",
            "Copies a link that opens this place in the project wherever it lies, by its id. It has the project's name, no folder",
        ),
        (
            Choice::CopyLinkHere,
            "With the path on this PC",
            "Copies a link that also says where the project lies on this PC. Who gets it sees that path",
        ),
    ],
);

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
    /// Its place is filmed as it shows from now on.
    RecordVideo,
    /// A link to it goes to the clipboard, without the project's path.
    CopyLink,
    /// A link to it goes to the clipboard, with the project's path on this PC.
    CopyLinkHere,
}

/// What stands before the number of the tile in the id of [Choice::Give].
const GIVE: &str = "give.";

impl Choice {
    /// Its name for a menu that knows its entries by text, such as a timeline's.
    pub fn id(self) -> String {
        match self {
            Self::Comment => "comment".to_owned(),
            Self::Give(tile) => format!("{GIVE}{}", tile.0),
            Self::StartAgent => "start_agent".to_owned(),
            Self::Report => "report".to_owned(),
            Self::CopyPicture => "copy_picture".to_owned(),
            Self::RecordVideo => "record_video".to_owned(),
            Self::CopyLink => "copy_link".to_owned(),
            Self::CopyLinkHere => "copy_link_here".to_owned(),
        }
    }

    /// The choice [named](Self::id) `id`; none for another text.
    pub fn of_id(id: &str) -> Option<Self> {
        let tile = |id: &str| id.strip_prefix(GIVE)?.parse().ok().map(TileId);
        let fixed = [
            Self::Comment,
            Self::StartAgent,
            Self::Report,
            Self::CopyPicture,
            Self::RecordVideo,
            Self::CopyLink,
            Self::CopyLinkHere,
        ];
        fixed.into_iter().find(|choice| choice.id() == id).or_else(|| tile(id).map(Self::Give))
    }
}

/// How the menu ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuEnd {
    /// The person chose this.
    Chosen(Choice),
    /// Esc, or a click elsewhere: nothing is done with the drawing.
    Closed,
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
    /// Whether its place can be filmed.
    pub video: Result<(), String>,
    /// Whether a link leads to it.
    pub link: Result<(), String>,
    /// Whether such a link can have the project's path on this PC.
    pub link_here: Result<(), String>,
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
    let films = "Films this place as it shows from now on, until you stop it";
    entries.push(Entry::new(Choice::RecordVideo, "Record video", films, &offer.video));
    let (menu, links) = COPY_LINK;
    let links = links.into_iter().zip([&offer.link, &offer.link_here]);
    entries.extend(links.map(|((choice, label, about), can)| Entry { menu: Some(menu), ..Entry::new(choice, label, about, can) }));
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

/// The menu of this window as its last pass left it.
#[derive(Debug, Clone, Copy)]
struct Open {
    /// The pass that drew it last.
    pass: u64,
    /// Its area: another one once its entries change.
    area: Id,
    /// What had the keyboard before it opened.
    before: Option<Id>,
}

/// Draws the menu of what `offer` holds beside `drawing`, without covering it where the window has room; `head` says over
/// the entries what they are about. Call it in each frame while the menu is open; none while it stays open.
///
/// It takes the keyboard as it opens: the arrows go through its entries, Enter chooses. Esc and a click elsewhere close
/// it. The keyboard then goes back to what had it, but for a click, which gives it to what was clicked.
pub fn beside(ctx: &Context, drawing: Rect, head: &str, offer: &Offer) -> Option<MenuEnd> {
    let entries = entries(offer);
    let labels: Vec<&str> = entries.iter().map(|entry| entry.label.as_str()).collect();
    // an area keeps the width it first had, so other entries get another area
    let id = Id::unique(("sw_areas_ui::menu", ctx.viewport_id(), head, labels));
    let (is_new, before) = follow_open(ctx, id);
    // an open submenu takes the Esc and the click that close it
    let has_submenu = Popup::is_any_open(ctx);

    let size = AreaState::load(ctx, id).and_then(|state| state.size);
    let at = ve_picture::beside(drawing, size.unwrap_or(Vec2::ZERO), ctx.content_rect());
    let shown = Area::new(id).order(Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
        let framed = Frame::popup(ui.style()).show(ui, |ui| {
            menu_style(ui.style_mut());
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                ui.muted_label(head);
                rows(ui, &entries, is_new)
            })
            .inner
        });
        framed.inner
    });
    if AreaState::load(ctx, id).and_then(|state| state.size) != size {
        // it was placed by the size of the frame before
        ctx.request_repaint();
    }

    let give_back = || {
        if let Some(before) = before {
            ctx.memory_mut(|memory| memory.request_focus(before));
        }
    };
    if let Some(choice) = shown.inner {
        give_back();
        return Some(MenuEnd::Chosen(choice));
    }
    if has_submenu {
        return None;
    }
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        give_back();
        return Some(MenuEnd::Closed);
    }
    (!is_new && shown.response.clicked_elsewhere()).then_some(MenuEnd::Closed)
}

/// Notes that this pass draws the menu in `area`: whether it was not there in the pass before, and what had the keyboard
/// before the menu opened.
fn follow_open(ctx: &Context, area: Id) -> (bool, Option<Id>) {
    let key = Id::unique(("sw_areas_ui::menu open", ctx.viewport_id()));
    let (pass, focused) = (ctx.cumulative_pass_nr(), ctx.memory(|memory| memory.focused()));
    let last = ctx.data(|data| data.get_temp::<Open>(key)).filter(|last| last.pass + 1 >= pass);
    let before = last.map_or(focused, |last| last.before);
    ctx.data_mut(|data| data.insert_temp(key, Open { pass, area, before }));
    (last.is_none_or(|last| last.area != area), before)
}

/// The entries, those of one submenu under its button; the one chosen. The first that can be used gets the keyboard
/// while `is_new`.
fn rows(ui: &mut Ui, entries: &[Entry], is_new: bool) -> Option<Choice> {
    let mut chosen = None;
    let mut wants_keyboard = is_new;
    for group in entries.chunk_by(|a, b| a.menu.is_some() && a.menu == b.menu) {
        let Some(first) = group.first() else { continue };
        let button = if let Some(menu) = first.menu {
            submenu(ui, (menu, group), &mut chosen)
        } else {
            let button = row(ui, first);
            if button.clicked() {
                chosen = Some(first.choice);
            }
            button
        };
        // not `button.enabled()`: egui measures the first pass with every widget off
        let is_on = first.menu.is_some() || first.off.is_none();
        if is_on && core::mem::take(&mut wants_keyboard) {
            button.request_focus();
        }
    }
    chosen
}

/// The button of the submenu `menu` with the entries of its `group` under it; one that is clicked becomes `chosen`.
fn submenu(ui: &mut Ui, (menu, group): (&str, &[Entry]), chosen: &mut Option<Choice>) -> Response {
    let opened = ui.menu_button(menu, |ui| {
        for entry in group {
            if row(ui, entry).clicked() {
                *chosen = Some(entry.choice);
            }
        }
    });
    let about = if menu == SEND {
        "Pick the agent that gets it"
    } else {
        "A link to this place, for a later session too"
    };
    Tip::new(menu).text(about).show(opened.response)
}

/// An entry as a button with its card; one that is off stays and says why.
fn row(ui: &mut Ui, entry: &Entry) -> Response {
    let button = ui.add_enabled(entry.off.is_none(), Button::new(entry.label.as_str()));
    Tip::new(entry.label.as_str())
        .text(entry.about.as_str())
        .off_because(entry.off.as_deref())
        .show(button)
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
            video: Ok(()),
            link: Ok(()),
            link_here: Ok(()),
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
        assert_eq!(entries.len(), 7, "every entry stays");
        assert_eq!(entries[0].off, Some(why));
        assert_eq!(entries[1].off.as_deref(), Some("no project"));
    }

    #[test]
    fn a_choice_is_found_again_by_its_id() {
        let all = [
            Choice::Comment,
            Choice::Give(TileId(7)),
            Choice::Give(TileId(u64::MAX)),
            Choice::StartAgent,
            Choice::Report,
            Choice::CopyPicture,
            Choice::RecordVideo,
            Choice::CopyLink,
            Choice::CopyLinkHere,
        ];
        for choice in all {
            assert_eq!(Choice::of_id(&choice.id()), Some(choice));
        }
        for other in ["", "give.", "give.x", "give.-1", "Comment"] {
            assert_eq!(Choice::of_id(other), None, "{other:?} is no choice");
        }
    }
}
