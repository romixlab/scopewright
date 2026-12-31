//! A frame of the panel: what was read is taken in, drawn, and what comes next is asked for.

use crate::fields::Fields;
use crate::lane::LaneMaker;
use crate::link::Link;
use crate::model::{LINES_MAX, PacketList, Reach};
use crate::selected::Selected;
use crate::{bytes, list, tree};
use egui::{Frame, Margin, Ui};
use sw_api::sw_api_types::TrackRef;
use sw_api::sw_capture_api::ItemPlace;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_filter_ui::{Asking, FilterLine};
use sw_net::{Asked, Filter};
use sw_panels::{Api, Changes};
use ve_basics::calls::Trigger as _;
use ve_theme::split::{Split, SplitAxis, SplitState};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// The share of the panel's height that the list of packets takes while one is selected, until the person sets another.
const LIST_SHARE: f32 = 0.45;
/// The share of the tree beside or above the bytes.
const TREE_SHARE: f32 = 0.5;

/// What the line of the filter says of itself.
const ABOUT: &str = "Shows the packets that pass, by the field names of Wireshark: udp.port == 53. Enter applies it; empty shows all. Tab writes the name offered first, the arrow keys choose another, Ctrl+Space offers names again.";

/// How the room is shared; saved with the layout.
#[derive(Clone, Copy, Default)]
pub(crate) struct Shares {
    /// The list, above the packet selected.
    pub(crate) list: SplitState,
    /// The tree, before the bytes.
    pub(crate) tree: SplitState,
}

/// The packets of one track.
pub(crate) struct PacketsPanel {
    api: Api,
    changes: Changes,
    line: FilterLine,
    fields: Fields,
    list: PacketList,
    selected: Selected,
    link: Link,
    lane: LaneMaker,
    /// The packet selected elsewhere, which the list is to scroll to.
    reveals: Option<ItemPlace>,
    pub(crate) shares: Shares,
}

impl PacketsPanel {
    /// The packets of `track` that pass the filter `asked`, read through `api`, and linked with the timeline of `commands`.
    pub(crate) fn new((api, commands): (Api, Commands), (track, asked): (TrackRef, Asked), shares: Shares) -> Self {
        let Asked { filter, asks } = asked;
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Tapes | ChangeKind::Items { .. });
        Self {
            changes: sw_panels::change_feed(api.clone(), shows),
            line: FilterLine::new(filter.clone(), asks),
            fields: Fields::read(&api),
            list: PacketList::new(track, filter),
            selected: Selected::default(),
            link: Link::new(commands, track),
            lane: LaneMaker::default(),
            reveals: None,
            shares,
            api,
        }
    }

    /// The filter in force.
    pub(crate) fn filter(&self) -> &str {
        self.list.filter()
    }

    /// How many packets show.
    pub(crate) fn shown(&self) -> usize {
        self.list.lines().len()
    }

    /// A frame: takes what was read, draws it, and asks for what the person chose.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let drawing = self.link.draws(ui.ctx());
        if self.changes.start(ui.ctx()) {
            self.list.changed();
            self.changes.done(ui.ctx());
        }
        self.list.poll(ui.ctx());
        self.selected.poll();
        self.fields.poll();
        self.lane.poll();
        if let Some(packet) = self.link.look(ui.ctx()) {
            self.selected.select(&self.api, packet);
            self.reveals = Some(packet);
        }
        let entered = self.filter_line(ui);
        if let Some(filter) = entered.filter(|filter| filter != self.list.filter()) {
            self.list = PacketList::new(self.list.track(), filter);
        }
        self.state(ui);
        let drawn = self.parts(ui);
        if let Some(packet) = drawn.picked {
            self.selected.select(&self.api, packet);
            self.link.tell(packet);
        }
        self.list.read_on(&self.api, ui.ctx(), drawn.near_end);
        drawing.end(ui.ctx());
    }

    /// The line of the filter with the button for a lane of it; the filter that Enter applies.
    fn filter_line(&mut self, ui: &mut Ui) -> Option<String> {
        let Self { api, line, fields, list, lane, .. } = self;
        let asking = Asking {
            label: "Packet filter",
            hint: "Filter, as udp.port == 53",
            about: ABOUT,
            names: fields.names(),
            unread: fields.failed(),
            check: &|text| Filter::parse(text).map(drop),
        };
        let entered = line.ui(ui, &asking, |ui, typed| lane.button(ui, api, (list.track(), list.filter(), typed)));
        lane.failure(ui);
        entered
    }

    /// How many packets pass and how far they were read, or why they are not.
    fn state(&self, ui: &mut Ui) {
        if let Some(why) = self.list.failed() {
            ve_theme::props::notice(ui, Tone::Crit, format!("The packets could not be read: {why}"));
        }
        let (shown, looked_at) = (self.shown(), self.list.looked_at().get());
        let text = match self.list.reach() {
            Reach::Nothing => return,
            _ if self.list.is_full() => format!("The list holds its most, {LINES_MAX} packets. A filter narrows it."),
            Reach::End if looked_at == 0 => "The capture has no packets.".to_owned(),
            Reach::End if shown == 0 => "No packet passes the filter.".to_owned(),
            Reach::End => format!("{shown} of {looked_at} packets pass."),
            Reach::Part => format!("{shown} of the first {looked_at} packets pass. The list reads on as it is scrolled."),
        };
        let state = inset(ui, |ui| ui.muted_label(text));
        Tip::new("Packets")
            .text("How many packets pass the filter, of those that were looked at.")
            .show(state);
    }

    /// The list, and below it the packet selected. The room is shared before one is, so the list never jumps.
    fn parts(&mut self, ui: &mut Ui) -> list::Drawn {
        let Self { list, selected, fields, shares, reveals, .. } = self;
        let packet = selected.packet();
        // before the first page there is no row to scroll to
        let revealed = if list.lines().is_empty() { None } else { reveals.take() };
        let mut drawn = None;
        Split::vertical("packets and packet")
            .names("the list", "the packet")
            .default_ratio(LIST_SHARE)
            .show(
                ui,
                &mut shares.list,
                |ui| drawn = Some(list::draw(ui, list, (packet, revealed))),
                |ui| detail(ui, selected, fields, &mut shares.tree),
            );
        drawn.unwrap_or(list::Drawn { picked: None, near_end: false })
    }
}

/// Draws `add` as far from the left and right edge as the texts of the list stand.
fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = Margin::symmetric(Tokens::of_ui(ui).space.s as i8, 0);
    Frame::new().inner_margin(margin).show(ui, add).inner
}

/// The selected packet: its tree, and its bytes beside it, or below where the panel is narrow.
fn detail(ui: &mut Ui, selected: &mut Selected, fields: &Fields, share: &mut SplitState) {
    let is_selected = selected.packet().is_some();
    let Some((shown, look)) = selected.parts() else {
        let text = if is_selected {
            "The packet is being read."
        } else {
            "A click on a packet shows its fields and its bytes here."
        };
        inset(ui, |ui| ui.muted_label(text));
        return;
    };
    let detail = match shown {
        Ok(detail) => detail,
        Err(why) => {
            ve_theme::props::notice(ui, Tone::Crit, format!("The packet could not be read: {why}. A click on it reads it again."));
            return;
        }
    };
    let is_wide = ui.available_width() * (1.0 - TREE_SHARE) > bytes::width(ui) + 2.0 * Tokens::of_ui(ui).space.s;
    let axis = if is_wide { SplitAxis::Horizontal } else { SplitAxis::Vertical };
    // both parts change how the packet is looked at, one after the other
    let look = std::cell::RefCell::new(look);
    Split::new("tree and bytes", axis).names("the fields", "the bytes").default_ratio(TREE_SHARE).show(
        ui,
        share,
        |ui| inset(ui, |ui| tree::draw(ui, detail, &mut look.borrow_mut(), fields)),
        |ui| inset(ui, |ui| bytes::draw(ui, detail, &mut look.borrow_mut())),
    );
}
