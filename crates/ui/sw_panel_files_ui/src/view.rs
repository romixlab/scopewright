//! A panel as it works: its devices, its settings, its values, and what the person asked of it.

use crate::allowed::{Allowance, NOT_ALLOWED};
use crate::arrange::{ARRANGING, Arranging, is_same_but_places};
use crate::ask::Ask;
use crate::draw::Drawing;
use crate::entries::{Entries, Revision};
use crate::palette::Palette;
use crate::parts::{Part, Sources};
use crate::seats::{Opening, Seats};
use crate::settings::ProjectSettings;
use crate::{course, leaves};
use egui::Ui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_commands::Commands;
use sw_panel_files::add::Addition;
use sw_panel_files::step::Step;
use sw_panel_files::{NodeIndex, NodeOwned, PanelOwned};
use sw_panels::{Api, LaneLooks};
use ve_device::State;

/// What the person chose in a panel and the layout keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Chosen {
    /// The role of each device of the panel that the person picked, by the panel's name for it.
    pub(crate) roles: BTreeMap<String, String>,
    /// The page in front of each group of tabs, by the id of the group.
    pub(crate) pages: BTreeMap<String, usize>,
}

/// A panel with everything it shows.
pub(crate) struct PanelView {
    pub(crate) panel: Arc<PanelOwned>,
    pub(crate) seats: Seats,
    pub(crate) settings: ProjectSettings,
    entries: Entries,
    parts: Vec<Part>,
    /// The nodes of each node, in order; first those of no node.
    roots: Vec<NodeIndex>,
    children: Vec<Vec<NodeIndex>>,
    pub(crate) allowance: Allowance,
    pub(crate) arranging: Arranging,
    /// The list of the parts that can be added.
    palette: Palette,
    now: Revision,
}

impl PanelView {
    /// The panel `panel` of the file `name`. `before` is the view of its text before, whose devices go on.
    pub(crate) fn new(
        (commands, api): (Commands, Api),
        (name, panel): (&str, Arc<PanelOwned>),
        looks: &LaneLooks,
        before: Option<Self>,
    ) -> Self {
        course::give_spans(&panel, before.as_ref().map(|before| &*before.panel), looks);
        let is_moved = before.as_ref().is_some_and(|before| is_same_but_places(&before.panel, &panel));
        let (seats, now, (arranging, palette), kept) = match before {
            Some(Self { mut seats, now, arranging, palette, parts, .. }) => {
                seats.renew(&panel);
                // the same parts in other places keep their values and their courses
                (seats, now, (arranging, palette), is_moved.then_some(parts))
            }
            None => (
                Seats::new(api.clone(), &panel),
                Revision::default(),
                (Arranging::default(), Palette::default()),
                None,
            ),
        };
        let (roots, children) = tree(&panel);
        Self {
            seats,
            settings: ProjectSettings::new(commands.clone(), api.clone()),
            entries: Entries::of(&panel),
            parts: kept.unwrap_or_else(|| panel.nodes.iter().map(|_| Part::default()).collect()),
            roots,
            children,
            allowance: Allowance::new(commands, api, (name, &panel)),
            arranging: arranging.renewed(&panel, is_moved),
            palette,
            panel,
            now,
        }
    }

    /// Where the values of the parts come from.
    pub(crate) fn sources(&self) -> Sources<'_> {
        Sources {
            panel: &self.panel,
            seats: &self.seats,
            settings: &self.settings,
            entries: &self.entries,
        }
    }

    /// The node `at` and what it shows.
    pub(crate) fn node(&self, at: NodeIndex) -> Option<(&NodeOwned, &Part)> {
        let at = usize::from(at.get());
        self.panel.nodes.get(at).zip(self.parts.get(at))
    }

    /// The nodes in the node `of`.
    pub(crate) fn children(&self, of: NodeIndex) -> &[NodeIndex] {
        self.children.get(usize::from(of.get())).map_or(&[], Vec::as_slice)
    }

    /// The nodes in no other.
    pub(crate) fn roots(&self) -> &[NodeIndex] {
        &self.roots
    }

    /// The state of the widget of `node`, which shows `part`.
    pub(crate) fn state(&self, node: &NodeOwned, part: &Part) -> State {
        let may_set = if self.arranging.is_on() {
            Err(ARRANGING)
        } else if self.allowance.is_allowed() {
            Ok(())
        } else {
            Err(NOT_ALLOWED)
        };
        part.state(node, self.sources(), may_set)
    }

    /// Takes what came since the last frame; it never blocks.
    fn refresh(&mut self, ctx: &egui::Context, opening: &Opening<'_>, chosen: &Chosen) {
        self.now = self.now.next();
        self.seats.is_list_wanted = self.arranging.is_on();
        self.seats.poll(ctx, self.now, opening, &chosen.roles);
        if self.entries.has_settings() {
            self.settings.poll(self.now);
        }
        self.allowance.poll();
        self.entries.refresh(self.now, &self.seats, &self.settings);
        let from = Sources {
            panel: &self.panel,
            seats: &self.seats,
            settings: &self.settings,
            entries: &self.entries,
        };
        for (node, part) in self.panel.nodes.iter().zip(&mut self.parts) {
            part.refresh(node, self.now, from);
        }
    }

    /// Has the boards show the places of the panel, once the file has every step of the person.
    pub(crate) fn settle(&mut self) {
        let mut boards = core::mem::take(&mut self.arranging.boards);
        boards.follow(self);
        self.arranging.boards = boards;
    }

    /// A frame of the panel in the room `ui` has.
    pub(crate) fn ui(&mut self, ui: &mut Ui, opening: &Opening<'_>, chosen: &mut Chosen) {
        self.refresh(ui.ctx(), opening, chosen);
        let mut boards = core::mem::take(&mut self.arranging.boards);
        let mut palette = core::mem::take(&mut self.palette);
        palette.poll(&self.seats);
        let mut drawing = Drawing {
            view: self,
            pages: &chosen.pages,
            boards: &mut boards,
            palette: &mut palette,
            is_over_board: false,
            asks: Vec::new(),
        };
        drawing.panel(ui);
        let asks = drawing.asks;
        self.arranging.boards = boards;
        self.palette = palette;
        for ask in asks {
            self.carry_out(ask, chosen);
        }
        for seat in self.seats.iter_mut() {
            // one that cannot ask has its dangerous parts off, each with the reason
            if let Some(device) = seat.device.as_mut().filter(|device| device.cannot_ask().is_none()) {
                // two devices may ask at once, each by its own name
                ui.push_id(&seat.entry.id, |ui| device.question(ui));
            }
        }
    }

    fn carry_out(&mut self, ask: Ask, chosen: &mut Chosen) {
        match ask {
            Ask::Page { tabs, page } => chosen.pages.extend(self.node(tabs).map(|(node, _)| (node.id.clone(), page))),
            Ask::Role { device, role } => chosen.roles.extend(self.seats.of(device).map(|seat| (seat.entry.id.clone(), role))),
            Ask::Allow => self.allowance.allow(),
            Ask::Arrange | Ask::Step(_) | Ask::Add { .. } | Ask::Pick(_) | Ask::Inside(_) => self.arrange(ask, chosen),
            // drawn before the permission went, as the project changed: nothing is sent
            Ask::Set { .. } | Ask::Call { .. } | Ask::Setting { .. } if !self.allowance.is_allowed() => {}
            Ask::Setting { key, text } => self.settings.set(key, &text),
            Ask::Set { device, .. } | Ask::Call { device, .. } | Ask::Refuse { device, .. } => {
                if let Some(device) = self.seats.of_mut(device).and_then(|seat| seat.device.as_mut()) {
                    leaves::send(device, ask);
                }
            }
        }
    }

    /// Carries out what the person asked of the parts themselves.
    fn arrange(&mut self, ask: Ask, chosen: &mut Chosen) {
        match ask {
            Ask::Arrange => self.arranging.switch(),
            Ask::Step(step) => self.arranging.step(step),
            Ask::Add { new, role } => self.add(new, role, chosen),
            Ask::Pick(id) => self.arranging.pick(id),
            Ask::Inside(board) => self.arranging.go_inside(board),
            _ => {}
        }
    }

    /// Adds the part `new`. Where its device is one of several with the same API, the panel works with that of `role`.
    fn add(&mut self, new: Box<Addition>, role: Option<String>, chosen: &mut Chosen) {
        if let Some((item, role)) = new.item.as_ref().zip(role) {
            let devices = self.seats.connected().unwrap_or_default();
            let is_one_of_several = devices.iter().filter(|device| device.api == item.api).count() > 1;
            if is_one_of_several {
                chosen.roles.insert(item.device.clone(), role);
            }
        }
        self.arranging.step(Step::Add(new));
    }
}

/// The nodes of no node and the nodes of each, in the order of the text.
fn tree(panel: &PanelOwned) -> (Vec<NodeIndex>, Vec<Vec<NodeIndex>>) {
    let mut roots = Vec::new();
    let mut children = vec![Vec::new(); panel.nodes.len()];
    for (at, node) in (0..=u16::MAX).map(NodeIndex::new).zip(&panel.nodes) {
        match node.parent.and_then(|parent| children.get_mut(usize::from(parent.get()))) {
            Some(of) => of.push(at),
            None => roots.push(at),
        }
    }
    (roots, children)
}
