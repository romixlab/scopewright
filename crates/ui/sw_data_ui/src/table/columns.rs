//! Which columns are shown, how wide, and which fold away.

use super::form::{self, Form};
use egui::{DragAndDrop, Rect, Ui};
use egui_tabular::{ColumnInfo, ColumnUid, TableViewConfig};
use eventfull_dataset::{ColumnIndex, Columns};
use std::collections::{BTreeMap, BTreeSet};
use sw_api::sw_api_types::DataRefOwned;
use sw_fields_ui::{self as field, DraggedField};

/// The column of the rows' numbers. No table has so many columns that one of them gets this.
pub(super) const ROW: ColumnUid = ColumnUid(u32::MAX);
/// What its head says.
const ROW_TITLE: &str = "row";
/// What stands beside the number of a row that is outside a limit.
pub(super) const OUTSIDE: &str = "outside";
/// The most columns shown at once, however wide the window.
const SHOWN_MAX: usize = 256;

/// The column of the table that `uid` is, but for [ROW].
pub(super) fn index(uid: ColumnUid) -> Option<ColumnIndex> {
    (uid != ROW).then_some(ColumnIndex::new(uid.0))
}

/// The heads of a table and what the person made of them.
pub(super) struct Heads {
    /// Every column from the left, the rows' numbers first.
    pub(super) infos: Vec<(ColumnUid, ColumnInfo)>,
    /// What the table widget reads and changes.
    pub(super) config: TableViewConfig,
    /// Hidden by the person.
    hidden: BTreeSet<ColumnUid>,
    /// Asked for in the list of columns, the last one first: they have room before the others.
    asked: Vec<ColumnUid>,
    /// Widths dragged by the person, points.
    dragged: BTreeMap<ColumnUid, f32>,
    /// The room there was for each column shown when its turn came, points: wider, it would fold itself.
    most: BTreeMap<ColumnUid, f32>,
    /// The columns shown, from the left.
    shown: Vec<ColumnUid>,
}

impl Heads {
    /// All of `columns`, in their order.
    pub(super) fn new(columns: &Columns) -> Self {
        let number = ColumnInfo::new(ROW_TITLE, Some(form::number_type()))
            .description("The place of the row in the table, 1 the first.")
            .sortable(false);
        let uids = columns.places().into_iter().map(|at| ColumnUid(at.get()));
        let heads = uids.zip(columns).map(|(uid, column)| (uid, form::head(column)));
        let infos = std::iter::once((ROW, number)).chain(heads);
        Self {
            infos: infos.collect(),
            config: TableViewConfig {
                use_heterogeneous_row_heights: false,
                ..TableViewConfig::default()
            },
            hidden: BTreeSet::new(),
            asked: Vec::new(),
            dragged: BTreeMap::new(),
            most: BTreeMap::new(),
            shown: Vec::new(),
        }
    }

    /// What the head of `uid` shows.
    pub(super) fn title(&self, uid: ColumnUid) -> &str {
        self.infos.iter().find(|(of, _)| *of == uid).map_or("", |(_, info)| &info.name)
    }

    /// Chooses the columns that fit in `room` points, `width_of` each: those asked for first, then from the left. The
    /// rest fold away.
    pub(super) fn fit(&mut self, room: f32, width_of: impl Fn(ColumnUid, &ColumnInfo) -> f32) {
        let width = |(uid, info): &(ColumnUid, ColumnInfo)| {
            let width = self.dragged.get(uid).copied().unwrap_or_else(|| width_of(*uid, info));
            (*uid, width)
        };
        let widths: BTreeMap<_, _> = self.infos.iter().map(width).collect();
        let ordered = self.ordered();
        self.most = self.chosen(room, &ordered, &widths);
        let is_folded = |uid: &ColumnUid| !self.most.contains_key(uid);
        self.config.hidden_columns = ordered.iter().copied().filter(is_folded).collect();
        self.config.column_widths = widths.into_iter().filter(|(uid, _)| !is_folded(uid)).collect();
        self.shown = ordered.into_iter().filter(|uid| !is_folded(uid)).collect();
    }

    /// The columns of `ordered` that have a place in `room` points, each with the room there was when its turn came.
    fn chosen(&self, room: f32, ordered: &[ColumnUid], widths: &BTreeMap<ColumnUid, f32>) -> BTreeMap<ColumnUid, f32> {
        let width = |uid: ColumnUid| widths.get(&uid).copied().unwrap_or_default();
        let is_wanted = |uid: &ColumnUid| !self.hidden.contains(uid);
        let mut places = Places { left: room, taken: BTreeMap::new() };
        let first = ordered.iter().copied().filter(|uid| *uid == ROW).chain(self.asked.iter().copied());
        for uid in first.filter(is_wanted) {
            places.take(uid, width(uid));
        }
        for uid in ordered.iter().copied().filter(is_wanted) {
            if places.taken.len() >= SHOWN_MAX || !places.take(uid, width(uid)) {
                break;
            }
        }
        places.taken
    }

    /// Takes what the person did in the heads while the table was drawn: a column hidden, a width dragged or given
    /// back. A column is made no wider than the room it has, as it would fold under the pointer.
    pub(super) fn take_changes(&mut self, before: &TableViewConfig) {
        let hidden = self.config.hidden_columns.difference(&before.hidden_columns).copied();
        for uid in hidden.collect::<Vec<_>>() {
            self.hide(uid);
        }
        for (uid, was) in &before.column_widths {
            match self.config.column_widths.get(uid) {
                Some(now) if (now - was).abs() > f32::EPSILON => {
                    let most = self.most.get(uid).map_or(*now, |most| most.max(*was));
                    self.dragged.insert(*uid, now.min(most));
                }
                Some(_) => {}
                None => {
                    self.dragged.remove(uid);
                }
            }
        }
    }

    /// The columns shown, from the left.
    pub(super) fn shown(&self) -> &[ColumnUid] {
        &self.shown
    }

    /// The columns of the table that are shown.
    pub(super) fn read(&self) -> Vec<ColumnIndex> {
        self.shown.iter().copied().filter_map(index).collect()
    }

    /// The columns a copy takes: those the person did not hide, whether or not they have room now.
    pub(super) fn copied(&self) -> Vec<ColumnIndex> {
        self.ordered().into_iter().filter(|uid| !self.hidden.contains(uid)).filter_map(index).collect()
    }

    /// Whether the person hid `uid`; one that is neither shown nor hidden has no room.
    pub(super) fn is_hidden(&self, uid: ColumnUid) -> bool {
        self.hidden.contains(&uid)
    }

    /// Shows `uid`, before others if there is no room for all.
    pub(super) fn show(&mut self, uid: ColumnUid) {
        self.hidden.remove(&uid);
        self.asked.retain(|asked| *asked != uid);
        self.asked.insert(0, uid);
    }

    /// Hides `uid`.
    pub(super) fn hide(&mut self, uid: ColumnUid) {
        self.asked.retain(|asked| *asked != uid);
        self.hidden.insert(uid);
    }

    /// Every column in the person's order.
    pub(super) fn ordered(&self) -> Vec<ColumnUid> {
        let placed: BTreeSet<_> = self.config.column_order.iter().copied().collect();
        let others = self.infos.iter().map(|(uid, _)| *uid).filter(|uid| !placed.contains(uid));
        self.config.column_order.iter().copied().chain(others).collect()
    }
}

/// The room of the table as its columns take it, one after the other.
struct Places {
    /// The room left, points.
    left: f32,
    /// The columns that have a place, each with the room there was before it took its own.
    taken: BTreeMap<ColumnUid, f32>,
}

impl Places {
    /// Gives `uid` a place `width` points wide if there is room. Answers whether it has one, now or from before.
    fn take(&mut self, uid: ColumnUid, width: f32) -> bool {
        if self.taken.contains_key(&uid) {
            return true;
        }
        // One column of the table shows in the narrowest window; it scrolls sideways there.
        let is_first = self.taken.keys().all(|taken| *taken == ROW);
        let has_room = width <= self.left || is_first;
        if has_room {
            self.taken.insert(uid, self.left);
            self.left -= width;
        }
        has_room
    }
}

/// The payload of a drag over the table: the table widget knows its columns by number and takes no other payload, while
/// a plot takes a [DraggedField].
pub(super) struct Dragging {
    /// Whether a column of another table widget is dragged.
    is_foreign: bool,
}

impl Dragging {
    /// Gives a column of `table` that is dragged over `rows` back to the table widget, which puts it beside another.
    pub(super) fn before(ui: &Ui, rows: Rect, (table, columns): (&DataRefOwned, &Columns)) -> Self {
        let is_foreign = DragAndDrop::has_payload_of_type::<ColumnUid>(ui.ctx());
        let dragged = field::dragged(ui.ctx());
        if let Some((_, column)) = dragged.as_ref().and_then(|dragged| dragged.column()).filter(|(of, _)| *of == table)
            && ui.rect_contains_pointer(rows)
            && let Ok(at) = columns.find(column)
        {
            DragAndDrop::set_payload(ui.ctx(), ColumnUid(at.get()));
        }
        Self { is_foreign }
    }

    /// Makes a column dragged by its head in this frame a [DraggedField] for whoever is drawn next.
    pub(super) fn after(self, ui: &Ui, (table, columns): (&DataRefOwned, &Columns)) {
        let uid = DragAndDrop::payload::<ColumnUid>(ui.ctx()).filter(|_| !self.is_foreign);
        let column = uid.and_then(|uid| index(*uid)).and_then(|at| columns.get(at).ok());
        if let Some(field) = column.and_then(|column| DraggedField::of_column(table, &column.name)) {
            DragAndDrop::set_payload(ui.ctx(), field);
        }
    }
}

/// The characters the column `uid` with the head `info` has room for; `rows` are those of the last row's number.
pub(super) fn chars(uid: ColumnUid, info: &ColumnInfo, form: Form, (rows, has_limits): (usize, bool)) -> usize {
    let cells = if uid == ROW {
        rows + if has_limits { 1 + OUTSIDE.len() } else { 0 }
    } else {
        form.chars()
    };
    cells.max(info.name.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::Column;

    fn heads() -> Heads {
        let columns = ["a", "b", "c", "d"].map(|name| Column::number(name, "V")).to_vec();
        Heads::new(&Columns::new(columns).expect("four columns"))
    }

    fn shown(heads: &mut Heads, room: f32) -> Vec<u32> {
        heads.fit(room, |_, _| 10.0);
        heads.shown().iter().copied().filter_map(index).map(ColumnIndex::get).collect()
    }

    #[test]
    fn what_does_not_fit_folds_and_comes_back_when_asked_for() {
        let mut heads = heads();
        assert_eq!(shown(&mut heads, 50.0), [0, 1, 2, 3]);
        assert_eq!(shown(&mut heads, 35.0), [0, 1]);
        heads.show(ColumnUid(3));
        assert_eq!(shown(&mut heads, 35.0), [0, 3], "it takes the place of another");
        assert_eq!(shown(&mut heads, 50.0), [0, 1, 2, 3]);
        assert_eq!(shown(&mut heads, 5.0), [3], "one always shows");
    }

    #[test]
    fn a_hidden_column_stays_hidden_however_much_room_there_is() {
        let mut heads = heads();
        shown(&mut heads, 50.0);
        let before = heads.config.clone();
        heads.config.hidden_columns.insert(ColumnUid(1));
        heads.take_changes(&before);
        assert_eq!(shown(&mut heads, 500.0), [0, 2, 3]);
        assert_eq!(heads.copied().len(), 3, "and is not copied");
        heads.show(ColumnUid(1));
        assert_eq!(shown(&mut heads, 500.0), [0, 1, 2, 3]);
    }

    #[test]
    fn a_column_dragged_past_the_edge_ends_there_and_does_not_fold() {
        let mut heads = heads();
        shown(&mut heads, 55.0);
        for _ in 0..3 {
            let before = heads.config.clone();
            *heads.config.column_widths.get_mut(&ColumnUid(3)).expect("it is shown") += 20.0;
            heads.take_changes(&before);
            assert_eq!(shown(&mut heads, 55.0), [0, 1, 2, 3]);
            assert_eq!(heads.config.column_widths.get(&ColumnUid(3)), Some(&15.0), "all the room there is");
        }
    }

    #[test]
    fn a_dragged_width_is_kept_until_it_is_given_back() {
        let mut heads = heads();
        shown(&mut heads, 50.0);
        let before = heads.config.clone();
        heads.config.column_widths.insert(ColumnUid(0), 30.0);
        heads.take_changes(&before);
        assert_eq!(shown(&mut heads, 50.0), [0, 1]);
        let before = heads.config.clone();
        heads.config.column_widths.remove(&ColumnUid(0));
        heads.take_changes(&before);
        assert_eq!(shown(&mut heads, 50.0), [0, 1, 2, 3]);
    }
}
