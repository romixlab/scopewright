//! What a family adds to its plot: the buttons that compare its tables, a tick for each, and what a person has to know of
//! them.

use super::reads::METHOD;
use super::{FamilyView, Member, Mode};
use crate::controls::{Act, Fold, Group, Item, Level, Tool, picture};
use crate::plot::{Rest, Tick, Ticks};
use egui::{Button, Role, ScrollArea, Ui, WidgetInfo};
use eventfull_dataset::RowCount;
use ve_theme::props::{Checkbox, notice};
use ve_theme::{Tip, Tone};
use ww_si::Count;

/// The most of the tile's height that the head takes; a longer one scrolls.
const HEIGHT_MAX_POINTS: f32 = 160.0;

/// What a person asked for in the head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// The member at this place joins the plot or leaves it.
    Tick(usize),
    /// The tables themselves, or their differences.
    Show(Mode),
    /// The others are compared to the member at this place.
    Reference(usize),
    /// They are compared in the column of this name.
    Column(String),
    /// Everything that failed or grew is read again.
    ReadAgain,
}

/// The groups of the bar that only a family has: what stands above the plot, and what is compared.
pub(super) fn groups(view: &FamilyView) -> Vec<Group> {
    let kind = Item::new((Tool::Kind, Act::Menu), picture::CHART, "Chart", crate::kind::ABOUT).text(crate::kind::title(None));
    let kind = kind.off_because(Some("a family of tables shows as a plot. Open one of its tables for another chart."));
    let shows = |mode| Act::Choice(view.mode == mode);
    let overlay = Item::new(
        (Tool::Overlay, shows(Mode::Overlay)),
        picture::OVERLAY,
        "Overlay",
        "The ticked tables, one over the other.",
    );
    let does = "Each ticked table less the reference. Between two of its rows the reference is read from the straight line through them.";
    let difference = Item::new((Tool::Difference, shows(Mode::Difference)), picture::DIFFERENCE, "Difference", does);
    let off = (view.mode == Mode::Overlay).then_some("the plot shows the tables themselves. Choose Difference first.");
    let reference = view.members.get(view.reference).map_or("", |member| member.legend.as_str());
    let does = "The table that the others are compared to.";
    let reference = Item::new((Tool::Reference, Act::Menu), picture::REFERENCE, "Reference", does).text(reference);
    let compared = view.comparable.iter().find(|column| Some(&column.name) == view.column.as_ref());
    let compared = compared.or(view.comparable.first()).map_or("", |column| column.title.as_str());
    let column =
        Item::new((Tool::Column, Act::Menu), picture::COLUMN, "Column", "The column that the tables are compared in.").text(compared);
    let again = Item::new(
        (Tool::ReadAgain, Act::Press),
        picture::READ_AGAIN,
        "Read again",
        "Reads the tables of this family again.",
    );
    let items = vec![
        overlay,
        difference.off_because(no_difference(view)),
        reference.off_because(off),
        column.off_because(off),
        again.off_because(nothing_to_read(view)),
    ];
    let fold = Fold {
        name: "Tables compared",
        picture: picture::DIFFERENCE,
        about: "Opens Overlay and Difference, the reference, the column, and Read again.",
        from: Level::Case,
    };
    vec![Group::new("chart", vec![kind]), Group::new("family", items).folds(fold)]
}

/// What the button of `tool` asks for, if it is one of [groups].
pub(super) const fn asked(tool: Tool) -> Option<Change> {
    match tool {
        Tool::Overlay => Some(Change::Show(Mode::Overlay)),
        Tool::Difference => Some(Change::Show(Mode::Difference)),
        Tool::ReadAgain => Some(Change::ReadAgain),
        _ => None,
    }
}

/// What a person has to know of the family, under the bar. While no plot has a legend, the ticks of the tables stand here;
/// what was asked for with them.
pub(super) fn ui(view: &FamilyView, ui: &mut Ui) -> Option<Change> {
    let mut change = None;
    ScrollArea::vertical()
        .id_salt("sw_data_ui.family.head")
        .max_height(HEIGHT_MAX_POINTS)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if view.drawn.is_none() {
                ui.horizontal_wrapped(|ui| {
                    for (at, member) in view.members.iter().enumerate() {
                        let mut is_on = member.is_ticked;
                        let tick = Checkbox::new(&mut is_on, member.legend.as_str()).tooltip(tick_about(member));
                        if ui.add(tick.disabled_because(tick_off(view, at))).changed() {
                            change = Some(Change::Tick(at));
                        }
                    }
                });
                rest_fold(view, ui);
            }
            if view.mode == Mode::Difference {
                let about = "The rows of two tables seldom stand at the same values. Between two of its rows the reference is \
                             taken from the straight line through them. Beyond its ends there is no difference.";
                Tip::new("Method").text(about).show(ui.weak(format!("Reference read {METHOD}")));
            }
            remarks(view, ui);
        });
    change
}

/// Why the tables cannot be compared.
fn no_difference(view: &FamilyView) -> Option<&'static str> {
    let columns = view.members.get(view.reference).map(|member| member.table.source.columns());
    if columns.is_none_or(|columns| columns.independent().is_none()) {
        Some("no column of numbers is marked as set, so there is nothing to compare along.")
    } else if view.comparable.is_empty() {
        Some("the tables have no measured column of numbers to compare.")
    } else {
        None
    }
}

/// The tables that the others can be compared to; the one chosen.
pub(super) fn references(view: &FamilyView, ui: &mut Ui) -> Option<Change> {
    let mut change = None;
    for (at, member) in view.members.iter().enumerate() {
        let is_it = at == view.reference;
        let option = ui.add(Button::selectable(is_it, member.legend.as_str()));
        // The legend of the plot has the same text: a person who hears the names tells them apart.
        let heard = format!("Compare to {}", member.legend);
        option.widget_info(|| WidgetInfo::selected(Role::Button, true, is_it, &heard));
        if option.clicked() {
            change = Some(Change::Reference(at));
        }
        let about = "A click compares the other tables to this one.";
        Tip::new(member.legend.as_str()).text(about).show(option);
    }
    change
}

/// The columns that tables can be compared in; the one chosen.
pub(super) fn columns(view: &FamilyView, ui: &mut Ui) -> Option<Change> {
    let mut change = None;
    for column in &view.comparable {
        let is_it = Some(&column.name) == view.column.as_ref();
        let option = ui.add(Button::selectable(is_it, column.title.as_str()));
        if option.clicked() {
            change = Some(Change::Column(column.name.clone()));
        }
        Tip::new(column.title.as_str()).text("A click compares the tables in this column.").show(option);
    }
    change
}

/// Why nothing is to be read again: nothing failed, and nothing grew since it was compared.
fn nothing_to_read(view: &FamilyView) -> Option<&'static str> {
    let has_failed = match view.mode {
        Mode::Overlay => view.members.iter().any(|member| member.failed.is_some()),
        Mode::Difference => {
            view.compared.as_ref().is_some_and(|compared| match &compared.outcome {
                Ok(aparts) => aparts.each.iter().any(|(_, apart)| apart.is_err()),
                Err(_) => true,
            }) || view.has_grown()
        }
    };
    let is_on = has_failed || view.failed.is_some();
    (!is_on).then_some("every table was read, and none has new rows that its difference lacks.")
}

/// The tables as the legend of the plot has them.
pub(super) fn ticks(view: &FamilyView) -> Ticks {
    let tick = |(at, member): (usize, &Member)| Tick {
        legend: member.legend.clone(),
        about: tick_about(member),
        is_on: member.is_ticked,
        off: tick_off(view, at).map(str::to_owned),
        drawn: view.legends().iter().position(|legend| *legend == member.legend),
    };
    let further = further(view);
    let rest = (further > 0).then(|| Rest {
        count: Count::new(further),
        name: if further == 1 {
            "1 further table".to_owned()
        } else {
            format!("{further} further tables")
        },
        about: rest_about(view),
        lines: rest_lines(view),
    });
    Ticks {
        tables: view.members.iter().enumerate().map(tick).collect(),
        rest,
    }
}

/// Why the tick of the member `at` can't be changed.
fn tick_off(view: &FamilyView, at: usize) -> Option<&'static str> {
    let is_reference = view.mode == Mode::Difference && at == view.reference;
    is_reference.then_some("the others are compared to it. Choose another reference first.")
}

/// What a click on the tick of `member` does.
fn tick_about(member: &Member) -> String {
    let does = if member.is_ticked {
        "takes it off the plot"
    } else {
        "draws it in the plot"
    };
    format!("The table {}. A click {does}.", member.table.name())
}

/// How many tables of the family the plot cannot hold.
fn further(view: &FamilyView) -> u64 {
    view.rest.len() as u64 + view.unseen.get()
}

fn rest_about(view: &FamilyView) -> String {
    let drawn = view.members.len();
    format!("The plot holds {drawn} tables at most. A click shows what the others are called.")
}

/// What the tables beside the plot are called.
fn rest_lines(view: &FamilyView) -> Vec<String> {
    let unseen = view.unseen.get();
    let most = super::found::CANDIDATES_MAX;
    let nameless = (unseen > 0).then(|| {
        let why = format!("a family is made of {most} tables at most, and of fewer where they have many conditions");
        format!("{unseen} of them have no name here: {why}.")
    });
    view.rest.iter().cloned().chain(nameless).collect()
}

/// The tables of the family that are not drawn, under a fold.
fn rest_fold(view: &FamilyView, ui: &mut Ui) {
    let count = further(view);
    if count == 0 {
        return;
    }
    let header = if count == 1 {
        "1 further table of this family is not drawn".to_owned()
    } else {
        format!("{count} further tables of this family are not drawn")
    };
    let (fold, _) = ve_basics::fold_rest(ui, "sw_data_ui.family.rest", header, |ui| {
        for line in rest_lines(view) {
            ui.label(line);
        }
    });
    Tip::new("The rest of the family").text(rest_about(view)).show(fold);
}

/// What a person has to know of what is shown.
fn remarks(view: &FamilyView, ui: &mut Ui) {
    if let Some(remark) = &view.remark {
        ui.weak(remark);
    }
    if let Some(why) = &view.failed {
        notice(ui, Tone::Crit, format!("The tables could not be read: {why}"));
    }
    match view.mode {
        Mode::Overlay => {
            for member in &view.members {
                if let Some(why) = &member.failed {
                    notice(ui, Tone::Crit, format!("{} can't be read: {why}", member.legend));
                }
            }
        }
        Mode::Difference => differences(view, ui),
    }
}

/// What came of comparing each ticked table to the reference.
fn differences(view: &FamilyView, ui: &mut Ui) {
    let reference = view.members.get(view.reference).map_or("", |member| member.legend.as_str());
    if view.comparing.is_reading() {
        ui.weak(format!("The differences to {reference} are being read."));
    }
    if view.has_grown() {
        ui.weak("Rows were added since the tables were compared. Read them again to compare those too.");
    }
    let Some(compared) = &view.compared else {
        return;
    };
    if let Err(why) = &compared.outcome {
        let text = format!("{reference}, the reference, can't be read: {why}. Choose another reference.");
        notice(ui, Tone::Crit, text);
    }
    for (at, member) in view.wanted() {
        let legend = &member.legend;
        match view.apart(at) {
            Some(Err(why)) => {
                notice(ui, Tone::Crit, format!("{legend} has no difference to {reference}: {why}"));
            }
            Some(Ok(apart)) if apart.beyond.get() > 0 => {
                let text = format!("{legend}: {} the ends of {reference} and no difference.", beyond(apart.beyond));
                let about = "The reference has no rows there, so nothing is compared and nothing is made up";
                Tip::new("Beyond the reference").text(about).show(ui.label(text));
            }
            Some(Ok(_)) | None => {}
        }
    }
}

/// `1 row has a value beyond`, `4 rows have values beyond`.
fn beyond(rows: RowCount) -> String {
    match rows.get() {
        1 => "1 row has a value beyond".to_owned(),
        count => format!("{count} rows have values beyond"),
    }
}
