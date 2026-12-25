//! What stands over the plot of a family: what it shows, a tick for each table, and what a person has to know of them.

use super::reads::METHOD;
use super::{FamilyView, Member, Mode};
use egui::{Button, ComboBox, ScrollArea, Ui, WidgetInfo, WidgetType};
use eventfull_dataset::RowCount;
use ve_theme::props::{Checkbox, Segmented, notice};
use ve_theme::{ActionButton, Tip, Tone};

/// The most of the tile's height that the head takes; a longer one scrolls.
const HEIGHT_MAX_POINTS: f32 = 160.0;
/// The width of a list to choose from.
const CHOICE_WIDTH_POINTS: f32 = 140.0;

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

/// Draws the head of `view`; what was asked for in it.
pub(super) fn ui(view: &FamilyView, ui: &mut Ui) -> Option<Change> {
    let mut change = None;
    ScrollArea::vertical()
        .id_salt("sw_data_ui.family.head")
        .max_height(HEIGHT_MAX_POINTS)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                mode(view, ui, &mut change);
                difference(view, ui, &mut change);
                read_again(view, ui, &mut change);
            });
            ui.horizontal_wrapped(|ui| {
                for (at, member) in view.members.iter().enumerate() {
                    tick(view, ui, (at, member), &mut change);
                }
            });
            rest(view, ui);
            remarks(view, ui);
        });
    change
}

/// The tables or their differences.
fn mode(view: &FamilyView, ui: &mut Ui, change: &mut Option<Change>) {
    let columns = view.members.get(view.reference).map(|member| member.table.source.columns());
    let off = if columns.is_none_or(|columns| columns.independent().is_none()) {
        Some("no column of numbers is marked as set, so there is nothing to compare along")
    } else if view.comparable.is_empty() {
        Some("the tables have no measured column of numbers to compare")
    } else {
        None
    };
    let mut mode = view.mode;
    let choice = Segmented::new(&mut mode)
        .id_salt("sw_data_ui.family.mode")
        .item(Mode::Overlay, "Overlay", "The ticked tables, one over the other")
        .item_if(Mode::Difference, "Difference", "Each ticked table less the reference", off)
        .show(ui);
    if choice.changed() {
        *change = Some(Change::Show(mode));
    }
}

/// What the difference is to, in which column, and how it is read.
fn difference(view: &FamilyView, ui: &mut Ui, change: &mut Option<Change>) {
    let off = (view.mode == Mode::Overlay).then_some("the plot shows the tables themselves. Choose Difference first");
    let reference = view.members.get(view.reference).map_or("", |member| member.legend.as_str());
    choice(ui, ("Reference", "The table that the others are compared to"), (reference, off), |ui| {
        for (at, member) in view.members.iter().enumerate() {
            let is_it = at == view.reference;
            let option = ui.add(Button::selectable(is_it, member.legend.as_str()));
            // The plot's legend has a button of the same text: a person who hears the names tells them apart.
            let heard = format!("Compare to {}", member.legend);
            option.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, is_it, &heard));
            if option.clicked() {
                *change = Some(Change::Reference(at));
            }
            let about = "A click compares the other tables to this one";
            Tip::new(member.legend.as_str()).text(about).show(option);
        }
    });
    let compared = view.comparable.iter().find(|column| Some(&column.name) == view.column.as_ref());
    let compared = compared.or(view.comparable.first()).map_or("", |column| column.title.as_str());
    choice(ui, ("Column", "The column that the tables are compared in"), (compared, off), |ui| {
        for column in &view.comparable {
            let is_it = Some(&column.name) == view.column.as_ref();
            let option = ui.add(Button::selectable(is_it, column.title.as_str()));
            if option.clicked() {
                *change = Some(Change::Column(column.name.clone()));
            }
            let about = "A click compares the tables in this column";
            Tip::new(column.title.as_str()).text(about).show(option);
        }
    });
    if view.mode == Mode::Difference {
        let about = "The rows of two tables seldom stand at the same values. Between two of its rows the reference is \
                     taken from the straight line through them. Beyond its ends there is no difference.";
        Tip::new("Method").text(about).show(ui.weak(format!("Reference read {METHOD}")));
    }
}

/// A list called `label` that stands at `selected`; off with a reason while `off` holds one.
fn choice(ui: &mut Ui, (label, about): (&str, &str), (selected, off): (&str, Option<&str>), options: impl FnOnce(&mut Ui)) {
    let list = ui.add_enabled_ui(off.is_none(), |ui| {
        ui.weak(label);
        let list = ComboBox::from_id_salt(("sw_data_ui.family", label))
            .width(CHOICE_WIDTH_POINTS)
            .truncate()
            .selected_text(selected)
            .show_ui(ui, options)
            .response;
        list.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, list.enabled(), label));
        list
    });
    Tip::new(label).value(selected).text(about).off_because(off).show(list.inner);
}

/// Reads again what failed, and what grew since it was compared.
fn read_again(view: &FamilyView, ui: &mut Ui, change: &mut Option<Change>) {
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
    let off = (!is_on).then_some("every table was read, and none has new rows that its difference lacks");
    let button = ActionButton::new("Read again", "Reads the tables of this family again");
    if ui.add(button.disabled_because(off)).clicked() {
        *change = Some(Change::ReadAgain);
    }
}

/// The tick of the member `at`.
fn tick(view: &FamilyView, ui: &mut Ui, (at, member): (usize, &Member), change: &mut Option<Change>) {
    let mut is_on = member.is_ticked;
    let is_reference = view.mode == Mode::Difference && at == view.reference;
    let off = is_reference.then_some("the others are compared to it. Choose another reference first");
    let does = if is_on { "takes it off the plot" } else { "draws it in the plot" };
    let about = format!("The table {}. A click {does}.", member.table.name());
    let tick = Checkbox::new(&mut is_on, member.legend.as_str()).tooltip(about).disabled_because(off);
    if ui.add(tick).changed() {
        *change = Some(Change::Tick(at));
    }
}

/// The tables of the family that are not drawn, under a fold.
fn rest(view: &FamilyView, ui: &mut Ui) {
    let unseen = view.unseen.get();
    let count = view.rest.len() as u64 + unseen;
    if count == 0 {
        return;
    }
    let header = if count == 1 {
        "1 further table of this family is not drawn".to_owned()
    } else {
        format!("{count} further tables of this family are not drawn")
    };
    let (fold, _) = ve_basics::fold_rest(ui, "sw_data_ui.family.rest", header, |ui| {
        for legend in &view.rest {
            ui.label(legend);
        }
        if unseen > 0 {
            let most = super::found::CANDIDATES_MAX;
            let why = format!("a family is made of {most} tables at most, and of fewer where they have many conditions");
            ui.weak(format!("{unseen} of them have no name here: {why}."));
        }
    });
    let drawn = view.members.len();
    Tip::new("The rest of the family")
        .text(format!("The plot holds {drawn} tables at most. A click shows what the others are called"))
        .show(fold);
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
