//! Arranging by hand: each grid and each free area of a panel is a board, and its parts are the blocks.
//!
//! A board holds places alone. A change is told as the new places of the parts, goes into the text of the file, and comes
//! back as the panel that the file writes then. So the file stays the one truth, also for an undo.

use crate::nest::name_of;
use crate::view::PanelView;
use egui::Id;
use std::collections::BTreeMap;
use sw_panel_files::step::Step;
use sw_panel_files::{Count, Index, KindOwned, NodeIndex, NodeOwned, PanelOwned, Position};
use ve_board::{Area, Block, Board, Event, Frame, Free, Grid, Kind, Kinds, Place, Pt, Size};
use ve_board_ui::{BoardView, Editor, Style};

/// A grid narrower than this, in points, shows half its columns, and one of half this width a quarter.
const GRID_WIDTH_MIN: f32 = 360.0;

/// The same for each column of a grid whose parts are arranged: they are moved over the columns of the file, also where the
/// grid has only a part of the width of another one.
const ARRANGED_COLUMN_MIN: f32 = 24.0;

/// Why the widgets of a panel do not act while its parts are arranged.
pub(crate) const ARRANGING: &str = "The parts are being arranged: switch Arrange off to use them";

/// New places of parts by their ids: what one step of the person changed.
pub(crate) type Places = Vec<(String, Position)>;

/// Whether the parts of a panel are unlocked, its boards, and what the person has in hand. None of it is saved: a panel opens
/// locked.
#[derive(Default)]
pub(crate) struct Arranging {
    is_on: bool,
    /// Why the file takes no steps now.
    trouble: Option<String>,
    pub(crate) boards: Boards,
    /// The part picked last, by its id: a text that changed may number it anew.
    picked: Option<String>,
    /// What is arranged inside a part of a board now: another board, or a section.
    inside: Option<String>,
    /// What was asked since [Self::take_steps].
    steps: Vec<Step>,
    /// The parts whose removal is on its way into the file: a key held down asks once.
    leaving: Vec<String>,
}

impl Arranging {
    /// The same for `panel`, which its file writes now in place of `before`.
    pub(crate) fn renewed(self, panel: &PanelOwned, is_same_but_places: bool) -> Self {
        let boards = if is_same_but_places {
            Boards { is_behind: true, ..self.boards }
        } else {
            Boards::default()
        };
        let is_there = |id: &String| panel.nodes.iter().any(|node| node.id == *id);
        Self {
            boards,
            picked: self.picked.filter(is_there),
            inside: self.inside.filter(is_there),
            ..self
        }
    }

    pub(crate) const fn is_on(&self) -> bool {
        self.is_on
    }

    /// Why nothing can be arranged now.
    pub(crate) fn why_not(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// Says why the file takes no steps now, if so: arranging ends then.
    pub(crate) fn set_trouble(&mut self, trouble: Option<String>) {
        self.is_on &= trouble.is_none();
        self.trouble = trouble;
    }

    /// The person clicked the lock.
    pub(crate) fn switch(&mut self) {
        self.is_on = !self.is_on && self.why_not().is_none();
        (self.picked, self.inside) = (None, None);
    }

    /// The id of the part picked last.
    pub(crate) fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub(crate) fn pick(&mut self, id: String) {
        self.picked = Some(id);
    }

    /// The id of the board inside a part of another one that is arranged now.
    pub(crate) fn inside(&self) -> Option<&str> {
        self.inside.as_deref()
    }

    /// Goes to the board `inside` a part of another one, or back to those of the panel.
    pub(crate) fn go_inside(&mut self, inside: Option<String>) {
        self.picked.clone_from(&inside);
        self.inside = inside;
    }

    /// The person asked for `step`.
    pub(crate) fn step(&mut self, step: Step) {
        if let Step::Remove(id) = &step {
            if self.leaving.contains(id) {
                return;
            }
            self.leaving.push(id.clone());
        }
        self.steps.push(step);
        self.boards.is_behind = true;
    }

    /// What was asked since the last call, step by step.
    pub(crate) fn take_steps(&mut self) -> Vec<Step> {
        core::mem::take(&mut self.steps)
    }

    /// The file has every step, or refused it.
    pub(crate) fn settled(&mut self) {
        self.leaving.clear();
    }
}

/// The boards of a panel that were drawn, by the node of each.
#[derive(Default)]
pub(crate) struct Boards {
    open: BTreeMap<NodeIndex, OpenBoard>,
    /// The boards may differ from the panel: something was moved, or the file changed.
    is_behind: bool,
}

/// A board and how the person has it.
pub(crate) struct OpenBoard {
    pub(crate) view: BoardView,
    pub(crate) editor: Editor<NodeIndex>,
}

impl OpenBoard {
    /// The sizes that the board is drawn with.
    pub(crate) fn view_style(&self) -> Style {
        style_of(self.editor.board(), self.view.is_editing())
    }

    /// The board with its blocks in the hand of the person, or at rest.
    pub(crate) fn editing(self, is_on: bool) -> Self {
        // each change lets go of the block in the hand
        if self.view.is_editing() == is_on {
            return self;
        }
        let Self { view, mut editor } = self;
        let mut view = view.style(style_of(editor.board(), is_on));
        view.set_editing(&mut editor, is_on);
        Self { view, editor }
    }
}

impl Boards {
    /// The board of the node `at`, out of these until [Self::put]; a new one gets the id `salt`. `None` where a part has no
    /// place that is known here.
    pub(crate) fn take(&mut self, panel: &PanelView, at: NodeIndex, salt: Id) -> Option<OpenBoard> {
        if let Some(open) = self.open.remove(&at) {
            return Some(open);
        }
        let (kinds, board) = board_of(panel, at)?;
        let title = match &board {
            Board::Grid(_) => "Grid",
            Board::Free(_) => "Free area",
        };
        let style = style_of(&board, false);
        let label = panel.node(at).map(|(node, _)| node.label.as_str()).filter(|label| !label.is_empty());
        let view = BoardView::new(salt)
            .title(label.unwrap_or(title))
            .style(style)
            .places_only()
            .undo_of_app()
            .listed_order()
            .inline();
        // every part has a place the check of the text allowed, so nothing is put right
        let (editor, _) = Editor::open(kinds, board);
        Some(OpenBoard { view, editor: editor.rising() })
    }

    /// Puts the board back that [Self::take] gave.
    pub(crate) fn put(&mut self, at: NodeIndex, open: OpenBoard) {
        self.open.insert(at, open);
    }

    /// Takes the places of `panel` where they are others: after an undo, an edit of the text, or a move that was refused.
    /// A block in the hand is never taken away: the boards wait until it is let go.
    pub(crate) fn follow(&mut self, panel: &PanelView) {
        if !self.is_behind || self.open.values().any(|open| open.view.is_dragging()) {
            return;
        }
        self.is_behind = false;
        for (at, open) in &mut self.open {
            if let Some((kinds, board)) = board_of(panel, *at)
                && *open.editor.board() != board
            {
                open.editor.reopen(kinds, board);
            }
        }
    }
}

/// The new places that `events` tell; `None` when one is no place a file can hold.
pub(crate) fn places_of(events: &[Event]) -> Option<Places> {
    let placed = events.iter().filter_map(|event| match event {
        Event::Placed { id, to, .. } => Some((id, *to)),
        _ => None,
    });
    placed.map(|(id, to)| Some((id.as_str().to_owned(), position(to)?))).collect()
}

/// Whether `a` and `b` differ in the places of their parts alone.
pub(crate) fn is_same_but_places(a: &PanelOwned, b: &PanelOwned) -> bool {
    let without = |panel: &PanelOwned| {
        let mut panel = panel.clone();
        for node in &mut panel.nodes {
            node.position = None;
        }
        panel
    };
    without(a) == without(b)
}

pub(crate) const fn is_board(kind: &KindOwned) -> bool {
    matches!(kind, KindOwned::Grid { .. } | KindOwned::Free { .. })
}

fn style_of(board: &Board<NodeIndex>, is_arranged: bool) -> Style {
    let Board::Grid(grid) = board else {
        return Style::default();
    };
    let columns = u16::try_from(grid.columns).unwrap_or(u16::MAX).max(1);
    let shared = GRID_WIDTH_MIN / f32::from(columns);
    Style {
        cell_min: if is_arranged { shared.min(ARRANGED_COLUMN_MIN) } else { shared },
        ..Style::default()
    }
}

/// The node `at` of `panel` as a board with the kinds of its blocks: each part is a kind of its own, named as the part is.
fn board_of(panel: &PanelView, at: NodeIndex) -> Option<(Kinds<NodeIndex>, Board<NodeIndex>)> {
    let (node, _) = panel.node(at)?;
    let parts = panel.children(at).iter().map(|at| Some((*at, panel.node(*at)?.0)));
    let parts: Vec<(NodeIndex, &NodeOwned)> = parts.collect::<Option<_>>()?;
    match &node.kind {
        KindOwned::Grid { columns } => {
            let columns = u32::from(columns.get());
            let placed: Vec<_> = parts.into_iter().map(|(at, part)| Some((at, part, area(part)?))).collect::<Option<_>>()?;
            let kinds = placed.iter().map(|(at, part, area)| {
                let least = Least::of(&part.kind);
                kind(*at, part).least(columns.div_ceil(least.share).min(area.w), least.rows.min(area.h))
            });
            let kinds = Kinds::new(kinds);
            let blocks = placed.iter().map(|(at, part, area)| Block::new(part.id.as_str(), part.id.as_str(), *area, *at));
            let blocks = blocks.collect();
            Some((kinds, Board::Grid(Grid { columns, blocks, ..Grid::default() })))
        }
        KindOwned::Free { width, height } => {
            let placed: Vec<_> = parts.into_iter().map(|(at, part)| Some((at, part, frame(part)?))).collect::<Option<_>>()?;
            let kinds = placed.iter().map(|(at, part, frame)| {
                let least = Least::of(&part.kind).size;
                let least = Size { w: least.w.min(frame.w), h: least.h.min(frame.h) };
                kind(*at, part).points(least, Size { w: frame.w, h: frame.h })
            });
            let kinds = Kinds::new(kinds);
            let mut free = Free::new(Size { w: points(width.get()), h: points(height.get()) });
            let blocks = placed.iter().map(|(at, part, frame)| Block::new(part.id.as_str(), part.id.as_str(), *frame, *at));
            free.blocks = blocks.collect();
            Some((kinds, Board::Free(free)))
        }
        _ => None,
    }
}

fn kind(at: NodeIndex, part: &NodeOwned) -> Kind<NodeIndex> {
    Kind::new(part.id.as_str(), name_of(part), at).about(part.help.as_str()).without_settings()
}

/// How small a part may be made by hand. A file may make it smaller.
struct Least {
    /// It takes one of this many shares of the width of a grid.
    share: u32,
    /// Its rows in a grid.
    rows: u32,
    /// Its size in a free area.
    size: Size,
}

impl Least {
    fn of(kind: &KindOwned) -> Self {
        let is_large = is_board(kind)
            || matches!(
                kind,
                KindOwned::Section | KindOwned::Tabs | KindOwned::Row | KindOwned::Chart { .. } | KindOwned::Table { .. }
            );
        if is_large {
            Self { share: 4, rows: 2, size: Size { w: Pt(160), h: Pt(72) } }
        } else {
            Self { share: 6, rows: 1, size: Size { w: Pt(64), h: Pt(32) } }
        }
    }
}

fn points(points: u16) -> Pt {
    Pt(i32::from(points))
}

/// The cells of `part` in its grid.
fn area(part: &NodeOwned) -> Option<Area> {
    let Some(Position::Cell { column, row, columns, rows }) = part.position else {
        return None;
    };
    Some(Area::new(
        u32::from(column.get()),
        u32::from(row.get()),
        u32::from(columns.get()),
        u32::from(rows.get()),
    ))
}

/// The place of `part` in its free area.
fn frame(part: &NodeOwned) -> Option<Frame> {
    let Some(Position::Points { x, y, width, height }) = part.position else {
        return None;
    };
    Some(Frame {
        x: points(x.get()),
        y: points(y.get()),
        w: points(width.get()),
        h: points(height.get()),
    })
}

/// `place` as a panel has it; `None` past the numbers of a panel.
fn position(place: Place) -> Option<Position> {
    Some(match place {
        Place::Cells(area) => Position::Cell {
            column: Index::new(u8::try_from(area.x).ok()?),
            row: Index::new(u16::try_from(area.y).ok()?),
            columns: Count::new(u8::try_from(area.w).ok()?),
            rows: Count::new(u16::try_from(area.h).ok()?),
        },
        Place::Points(frame) => Position::Points {
            x: Count::new(u16::try_from(frame.x.0).ok()?),
            y: Count::new(u16::try_from(frame.y.0).ok()?),
            width: Count::new(u16::try_from(frame.w.0).ok()?),
            height: Count::new(u16::try_from(frame.h.0).ok()?),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::{Arranging, area, frame, is_same_but_places, places_of, position};
    use sw_panel_files::file::PanelFile;
    use sw_panel_files::step::Step;
    use sw_panel_files::{NodeOwned, PanelOwned};
    use ve_board::{Event, Place};

    const PANEL: &str = "panel p title=\"P\" words=1 {
    grid g columns=12 {
        text a says=\"A\" column=3 row=2 column-span=4
    }
    free f area-width=300 area-height=200 {
        text b says=\"B\" x=8 y=16 width=120 height=40
    }
}
";

    fn panel(text: &str) -> PanelOwned {
        let mut file = PanelFile::default();
        file.take(text.as_bytes());
        assert_eq!(file.trouble(), None);
        PanelOwned::clone(file.panel().expect("a good panel"))
    }

    fn part<'a>(panel: &'a PanelOwned, id: &str) -> &'a NodeOwned {
        panel.nodes.iter().find(|node| node.id == id).expect("the part is there")
    }

    #[test]
    fn a_place_goes_to_the_board_and_back_unchanged() {
        let panel = panel(PANEL);
        let (a, b) = (part(&panel, "a"), part(&panel, "b"));
        let cells = area(a).expect("a cell");
        assert_eq!((cells.x, cells.y, cells.w, cells.h), (2, 1, 4, 1), "a board counts from 0");
        assert_eq!(position(Place::Cells(cells)), a.position);
        assert_eq!(position(Place::Points(frame(b).expect("points"))), b.position);
        assert!(area(b).is_none());
        assert!(frame(a).is_none());
    }

    #[test]
    fn a_step_tells_the_new_places_alone() {
        let panel = panel(PANEL);
        let a = part(&panel, "a");
        let to = Place::Cells(area(a).expect("a cell"));
        let events = [Event::Placed { id: "a".into(), from: to, to }, Event::Removed { id: "b".into() }];
        assert_eq!(places_of(&events), a.position.map(|place| vec![("a".to_owned(), place)]));
    }

    #[test]
    fn panels_that_differ_in_places_alone_are_told() {
        let before = panel(PANEL);
        assert!(is_same_but_places(&before, &panel(&PANEL.replace("column=3", "column=5"))));
        assert!(!is_same_but_places(&before, &panel(&PANEL.replace("\"A\"", "\"C\""))));
    }

    #[test]
    fn trouble_ends_arranging_and_it_stays_off_after() {
        let mut arranging = Arranging::default().renewed(&panel(PANEL), false);
        assert!(!arranging.is_on(), "a panel opens locked");
        arranging.switch();
        assert!(arranging.is_on());
        arranging.set_trouble(Some("line 2".to_owned()));
        assert!(!arranging.is_on());
        assert_eq!(arranging.why_not(), Some("line 2"));
        arranging.switch();
        assert!(!arranging.is_on(), "not with an error in the file");
        arranging.set_trouble(None);
        assert!(!arranging.is_on(), "only the person switches it on");
    }

    #[test]
    fn a_panel_without_places_is_unlocked_too() {
        let plain = panel("panel p title=\"P\" words=1 {\n    text t says=\"Hello\"\n}\n");
        let mut arranging = Arranging::default().renewed(&plain, false);
        assert_eq!(arranging.why_not(), None);
        arranging.switch();
        assert!(arranging.is_on(), "parts are added to it and removed");
    }

    #[test]
    fn a_part_that_is_gone_is_neither_picked_nor_open() {
        let mut arranging = Arranging::default().renewed(&panel(PANEL), false);
        arranging.switch();
        arranging.go_inside(Some("g".to_owned()));
        assert_eq!((arranging.picked(), arranging.inside()), (Some("g"), Some("g")));
        arranging.pick("a".to_owned());
        let without = PANEL.replace("        text a says=\"A\" column=3 row=2 column-span=4\n", "");
        let arranging = arranging.renewed(&panel(&without), false);
        assert_eq!((arranging.picked(), arranging.inside()), (None, Some("g")));
        assert!(arranging.is_on(), "a step does not lock the parts");
    }

    #[test]
    fn a_part_is_removed_once_until_the_file_answers() {
        let mut arranging = Arranging::default();
        let remove = || Step::Remove("a".to_owned());
        arranging.step(remove());
        arranging.step(remove());
        assert_eq!(arranging.take_steps(), [remove()]);
        arranging.settled();
        arranging.step(remove());
        assert_eq!(arranging.take_steps(), [remove()], "it was refused, or came back by an undo");
    }
}
