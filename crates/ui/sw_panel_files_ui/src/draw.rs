//! The groups of a panel: its card, its sections, pages and rows, and the devices it works with.

use crate::arrange::{Boards, places_of};
use crate::ask::Ask;
use crate::hands::rest;
use crate::palette::{self, Palette};
use crate::seats::Seat;
use crate::view::PanelView;
use egui::{Label, ScrollArea, Ui};
use std::collections::BTreeMap;
use sw_panel_files::step::Step;
use sw_panel_files::{KindOwned, NodeIndex, NodeOwned};
use ve_device::{Choice, Number, PanelCard, Section, State, Value, block, row, sign};
use ve_theme::props::hint;

/// Where a part stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Room {
    /// Under the part before it: it has the whole width.
    Column,
    /// Beside the part before it.
    Row,
    /// Alone in its place on a grid or a free area, which is this high in points.
    Cell { height: f32 },
}

/// What the button that unlocks the parts is called.
const ARRANGE: &str = "Arrange";

/// One frame of a panel, and what the person asks for in it.
pub(crate) struct Drawing<'a> {
    pub(crate) view: &'a PanelView,
    /// The page in front of each group of tabs.
    pub(crate) pages: &'a BTreeMap<String, usize>,
    /// The boards of the grids and free areas.
    pub(crate) boards: &'a mut Boards,
    /// The list of the parts that can be added.
    pub(crate) palette: &'a mut Palette,
    /// The item that is dragged is over a board, which takes it.
    pub(crate) is_over_board: bool,
    pub(crate) asks: Vec<Ask>,
}

impl Drawing<'_> {
    /// The whole panel: what it may set while that is not allowed, then its card.
    pub(crate) fn panel(&mut self, ui: &mut Ui) {
        let view = self.view;
        view.allowance.ui(ui, &mut self.asks);
        let foot = self.foot();
        let card = PanelCard::new(&view.panel.title, &view.panel.help).state(stands(view));
        let card = lock(card, view);
        let card = match &foot {
            Some(Ok(done)) => card.note(done),
            Some(Err(why)) => card.trouble("Not done:", why),
            None => card,
        };
        let shown = card.show(ui, |ui| {
            if view.arranging.is_on() {
                block(ui, |ui| palette::ui(ui, self.palette, view, &mut self.asks));
            }
            if view.seats.iter().next().is_some() {
                block(ui, |ui| self.devices(ui));
            }
            let is_section = |at: &NodeIndex| view.node(*at).is_some_and(|(node, _)| matches!(node.kind, KindOwned::Section));
            for run in view.roots().chunk_by(|a, b| is_section(a) == is_section(b)) {
                if run.iter().all(is_section) {
                    self.nodes(ui, run, Room::Column);
                } else {
                    block(ui, |ui| self.nodes(ui, run, Room::Column));
                }
            }
        });
        // the lock is the only button of the head
        if shown.action.is_some() {
            self.asks.push(Ask::Arrange);
        }
        self.drop_on_panel(ui, shown.response.rect);
    }

    /// What the last requests came to: a refusal first.
    fn foot(&self) -> Option<Result<String, String>> {
        let of_device = |seat: &Seat| {
            let last = seat.device.as_ref()?.last()?;
            let id = &seat.entry.id;
            Some(last.as_ref().map(|done| format!("{id}: {done}")).map_err(|why| format!("{id}: {why}")))
        };
        let all = self.view.seats.iter().filter_map(of_device).chain(self.view.settings.last().cloned());
        let mut all: Vec<_> = all.collect();
        let refused = all.iter().position(Result::is_err).unwrap_or(0);
        (!all.is_empty()).then(|| all.swap_remove(refused))
    }

    /// The devices of the panel, each with the one it stands for.
    fn devices(&mut self, ui: &mut Ui) {
        for seat in self.view.seats.iter() {
            ui.push_id(&seat.entry.id, |ui| row(ui, &seat.entry.id, |ui| self.device(ui, seat)));
        }
    }

    fn device(&mut self, ui: &mut Ui, seat: &Seat) {
        let entry = &seat.entry;
        let about = format!("{}\nA device with the API {}", entry.help, entry.api);
        let (about, state) = (about.trim_start(), seat.stands());
        if seat.offers.len() < 2 {
            let role = Number::text(seat.role(), "");
            ui.add(Value::new(&entry.id, about, role).state(state.clone()));
        } else {
            let picked = seat.offers.iter().position(|role| Some(role.as_str()) == seat.role());
            let offers = seat.offers.iter().fold(Choice::new(&entry.id, about, picked), |choice, role| {
                choice.item(role, "The panel works with this device")
            });
            if let Some(role) = offers.show(ui).wanted.and_then(|at| seat.offers.get(at)) {
                self.asks.push(Ask::Role { device: entry.entry, role: role.clone() });
            }
        }
        if let Some(why) = state.why() {
            hint(ui, why);
        }
    }

    fn nodes(&mut self, ui: &mut Ui, nodes: &[NodeIndex], room: Room) {
        for at in nodes {
            ui.push_id(at.get(), |ui| {
                if self.is_in_hand(ui, room) {
                    self.in_order(ui, *at, room);
                } else {
                    self.node(ui, *at, room);
                }
            });
        }
    }

    /// The node `at` with all in it. The groups nest no deeper than the check of the text allows.
    pub(crate) fn node(&mut self, ui: &mut Ui, at: NodeIndex, room: Room) {
        let view = self.view;
        let Some((node, part)) = view.node(at) else { return };
        if part.never().is_some() {
            self.leaf(ui, (node, part), room);
            // a group of a newer version: what it holds stands in order, as in a section
            return self.nodes(ui, view.children(at), Room::Column);
        }
        match &node.kind {
            KindOwned::Section => Section::new(sign::CHIP, &node.label).show(ui, |ui| {
                self.help(ui, node);
                self.nodes(ui, view.children(at), Room::Column);
            }),
            KindOwned::Tabs => self.tabs(ui, at, node),
            KindOwned::Row => drop(ui.horizontal_wrapped(|ui| self.nodes(ui, view.children(at), Room::Row))),
            KindOwned::Grid { .. } | KindOwned::Free { .. } => self.placed(ui, at),
            KindOwned::Text { text } => drop(ui.add(Label::new(text.as_str()).wrap())),
            _ => self.leaf(ui, (node, part), room),
        }
    }

    fn help(&self, ui: &mut Ui, node: &NodeOwned) {
        if !node.help.is_empty() {
            hint(ui, node.help.as_str());
        }
    }

    /// One page at a time, its name in sight with those of the others.
    fn tabs(&mut self, ui: &mut Ui, at: NodeIndex, node: &NodeOwned) {
        let view = self.view;
        let pages = view.children(at);
        let Some(last) = pages.len().checked_sub(1) else { return };
        let front = self.pages.get(&node.id).copied().unwrap_or(0).min(last);
        let names = pages.iter().filter_map(|page| view.node(*page)).map(|(page, _)| page);
        let name = if node.label.is_empty() { "Pages" } else { node.label.as_str() };
        let choice = names.fold(Choice::new(name, &node.help, Some(front)), |choice, page| {
            choice.item(
                if page.label.is_empty() {
                    page.id.as_str()
                } else {
                    page.label.as_str()
                },
                &page.help,
            )
        });
        if let Some(page) = choice.show(ui).wanted {
            self.asks.push(Ask::Page { tabs: at, page });
        }
        let Some(page) = pages.get(front) else { return };
        // the page is named already: a section in front is its content alone
        let is_section = view.node(*page).is_some_and(|(node, _)| matches!(node.kind, KindOwned::Section));
        let nodes = if is_section {
            view.children(*page)
        } else {
            core::slice::from_ref(page)
        };
        self.nodes(ui, nodes, Room::Column);
    }

    /// The nodes of a grid or a free area, each in its place. One with a place of a newer version has them under each
    /// other.
    fn placed(&mut self, ui: &mut Ui, at: NodeIndex) {
        let view = self.view;
        let Some(open) = self.boards.take(view, at, ui.scope_id()) else {
            return self.nodes(ui, view.children(at), Room::Column);
        };
        // a board in a part of another one is moved with it: its own parts rest until the person goes inside
        let mut open = open.editing(view.is_arranged(at) && ui.is_enabled());
        let is_resting = view.arranging.is_on() && !open.view.is_editing();
        let shown = open.view.show(ui, &mut open.editor, |ui, part| {
            // the board around what is arranged: its other parts do not act either
            if is_resting && !view.is_way_inside(*part.data) {
                rest(ui);
            }
            let room = Room::Cell { height: part.rect.height() };
            // a part higher than its place scrolls there: none of it is out of reach
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.nodes(ui, core::slice::from_ref(part.data), room);
            });
        });
        if !shown.events.is_empty() {
            // without a place that a file can hold it is a step of nothing: the parts go back
            self.asks.push(Ask::Step(Step::Place(places_of(&shown.events).unwrap_or_default())));
        }
        self.blocks(ui, at, &open.view);
        self.drop_on_board(ui, at, (&open, shown.response.rect));
        self.boards.put(at, open);
    }
}

/// `card` with the lock on its head, which lets the person move, add and remove parts.
fn lock<'a>(card: PanelCard<'a>, view: &PanelView) -> PanelCard<'a> {
    if let Some(why) = view.arranging.why_not() {
        return card.action_off(sign::LOCKED, ARRANGE, why);
    }
    let is_on = view.arranging.is_on();
    let (sign, about) = if is_on {
        (sign::UNLOCKED, "A click locks the parts in their places, and they act again.")
    } else {
        (
            sign::LOCKED,
            "A click unlocks the parts and lists those that can be added. Drag a part to move it, its edges to resize it, or \
             use the arrow keys; Delete removes it. An item of a device's panel is dropped here to add it. The file of the \
             panel gets each step, and an undo takes it back. The parts do not act meanwhile.",
        )
    };
    card.action_switch(sign, (ARRANGE, about), is_on)
}

/// How the panel stands: the first of its devices that is not there.
fn stands(view: &PanelView) -> State {
    view.seats.iter().map(Seat::stands).find(|state| *state != State::Ready).unwrap_or_default()
}
