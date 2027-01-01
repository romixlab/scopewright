//! Arranging by hand: each grid and each free area of a panel is a board, and its parts are the blocks.
//!
//! A board holds places alone. A change is told as the new places of the parts, goes into the text of the file, and comes
//! back as the panel that the file writes then. So the file stays the one truth, also for an undo.

use crate::view::PanelView;
use egui::Id;
use std::collections::BTreeMap;
use sw_panel_files::{Count, Index, KindOwned, NodeIndex, NodeOwned, PanelOwned, Position};
use ve_board::{Area, Block, Board, Event, Frame, Free, Grid, Kind, Kinds, Place, Pt, Size};
use ve_board_ui::{BoardView, Editor, Style};

/// A grid narrower than this, in points, shows half its columns, and one of half this width a quarter.
const GRID_WIDTH_MIN: f32 = 360.0;

/// Why the widgets of a panel do not act while its parts are arranged.
pub(crate) const ARRANGING: &str = "The parts are being arranged: switch Arrange off to use them";

/// Why a panel without a grid and a free area has nothing to arrange.
const NO_PLACES: &str = "This panel has no grid and no free area: its parts stand in the order of its text";

/// New places of parts by their ids: what one step of the person changed.
pub(crate) type Places = Vec<(String, Position)>;

/// Whether the parts of a panel can be moved now, and its boards. None of it is saved: a panel opens locked.
#[derive(Default)]
pub(crate) struct Arranging {
    is_on: bool,
    has_places: bool,
    /// Why the file takes no places now.
    trouble: Option<String>,
    pub(crate) boards: Boards,
    /// What was moved since [Self::take_moved].
    moved: Vec<Places>,
}

impl Arranging {
    /// The same for `panel`, which its file writes now in place of `before`.
    pub(crate) fn renewed(self, panel: &PanelOwned, is_same_but_places: bool) -> Self {
        let has_places = panel.nodes.iter().any(|node| is_board(&node.kind));
        let boards = if is_same_but_places {
            Boards { is_behind: true, ..self.boards }
        } else {
            Boards::default()
        };
        Self { has_places, is_on: self.is_on && has_places, boards, ..self }
    }

    pub(crate) const fn is_on(&self) -> bool {
        self.is_on
    }

    /// Why nothing can be arranged now.
    pub(crate) fn why_not(&self) -> Option<&str> {
        self.trouble.as_deref().or((!self.has_places).then_some(NO_PLACES))
    }

    /// Says why the file takes no places now, if so: arranging ends then.
    pub(crate) fn set_trouble(&mut self, trouble: Option<String>) {
        self.is_on &= trouble.is_none();
        self.trouble = trouble;
    }

    /// The person clicked the lock.
    pub(crate) fn switch(&mut self) {
        self.is_on = !self.is_on && self.why_not().is_none();
    }

    /// The person moved parts.
    pub(crate) fn moved(&mut self, places: Places) {
        self.moved.push(places);
        self.boards.is_behind = true;
    }

    /// What was moved since the last call, step by step.
    pub(crate) fn take_moved(&mut self) -> Vec<Places> {
        core::mem::take(&mut self.moved)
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
    /// Lets the person move its blocks, or ends that.
    pub(crate) fn set_editing(&mut self, is_on: bool) {
        // each call lets go of the block in the hand
        if self.view.is_editing() != is_on {
            self.view.set_editing(&mut self.editor, is_on);
        }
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
        let (title, style) = match &board {
            Board::Grid(grid) => ("Grid", grid_style(grid.columns)),
            Board::Free(_) => ("Free area", Style::default()),
        };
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

const fn is_board(kind: &KindOwned) -> bool {
    matches!(kind, KindOwned::Grid { .. } | KindOwned::Free { .. })
}

fn grid_style(columns: u32) -> Style {
    let columns = u16::try_from(columns).unwrap_or(u16::MAX).max(1);
    Style {
        cell_min: GRID_WIDTH_MIN / f32::from(columns),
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
    let name = if part.label.is_empty() { &part.id } else { &part.label };
    Kind::new(part.id.as_str(), name.as_str(), at).about(part.help.as_str()).without_settings()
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
    use super::{Arranging, NO_PLACES, area, frame, is_same_but_places, places_of, position};
    use sw_panel_files::file::PanelFile;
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
    fn a_panel_without_places_says_so() {
        let plain = panel("panel p title=\"P\" words=1 {\n    text t says=\"Hello\"\n}\n");
        let arranging = Arranging::default().renewed(&plain, false);
        assert_eq!(arranging.why_not(), Some(NO_PLACES));
    }
}
