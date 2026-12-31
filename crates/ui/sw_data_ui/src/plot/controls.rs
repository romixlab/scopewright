//! What the bar over a chart has for a plot: the drawing, the curves of other tables, their heights, and the view.

use super::edit::{AxisName, Change};
use super::menu::WIDTH;
use super::{PlotView, fine};
use crate::controls::{self, Act, Fold, Group, Item, Level, Tool, picture};
use egui::{Context, Ui};
use eventfull_dataset_view::Side;
use sw_plot_curves::{Edit, Level as Lifted};

/// Why the bar of a table that has no plot can do nothing.
const NO_PLOT: &str = "the table has no two columns to plot.";
/// Why the bar of a plot that does not fit can do nothing.
const NO_FIT: &str = "the plot does not fit the table.";

/// The buttons that lift the curves, off with the reasons `offs` in their order.
pub(crate) fn heights([same, stack, reset]: [Option<String>; 3]) -> Group {
    let does = "Scales the curves of an axis so that their highest points match. The tables do not change.";
    let same = Item::new((Tool::SameHeight, Act::Press), picture::SAME_HEIGHT, "Same height", does).off_because(same);
    let does = "Shifts the curves of an axis apart, one above the other. The tables do not change.";
    let stack = Item::new((Tool::Stack, Act::Press), picture::STACK, "Stack", does).off_because(stack);
    let does = "Takes every scale and every shift off. Each curve lies at its values again.";
    let reset = Item::new((Tool::Reset, Act::Press), picture::RESET, "Reset", does).off_because(reset);
    Group::new("heights", vec![same, stack, reset]).folds(Fold {
        name: "Heights",
        picture: picture::STACK,
        about: "Opens Same height, Stack and Reset.",
        from: Level::Heights,
    })
}

/// The button of the curves of other tables, off with the reason `off`.
pub(crate) fn add_curve(off: Option<String>) -> Group {
    let add = Item::new((Tool::AddCurve, Act::Menu), picture::ADD_CURVE, super::added::ADD, super::added::ABOUT);
    Group::new("add", vec![add.off_because(off)])
}

/// The buttons of what the axes show: the fit off with the reason `fit`, the fine lines with `fine`.
pub(crate) fn view(ctx: &Context, fit: Option<String>, fine: Option<String>) -> Group {
    let does = "Shows every value again. A double-click in the chart does the same.";
    let all = Item::new((Tool::FitAll, Act::Press), picture::FIT, "Fit all", does).off_because(fit);
    let does = "Fine lines between the numbers of the axes. It holds for every plot.";
    let lines = Item::new((Tool::FineLines, Act::Toggle(fine::is_on(ctx))), picture::FINE_LINES, "Fine lines", does);
    Group::new("view", vec![all, lines.off_because(fine)])
}

/// Turns the fine lines off, or on again.
pub(crate) fn turn_fine_lines(ctx: &Context) {
    fine::set(ctx, !fine::is_on(ctx));
}

/// Whether plots have fine lines.
pub(crate) fn has_fine_lines(ctx: &Context) -> bool {
    fine::is_on(ctx)
}

impl PlotView {
    /// Its bar alone, for one who shows the plot without another bar.
    pub(super) fn own_bar(&mut self, ui: &mut Ui) {
        let groups = self.groups(ui.ctx());
        let clicked = controls::bar(ui, "plot", &groups, &mut |ui, tool| self.tool_menu(ui, tool));
        if let Some(tool) = clicked {
            self.pick(ui.ctx(), tool);
        }
    }

    /// The groups of the plot, each button off with the reason where it can do nothing.
    pub(crate) fn groups(&self, ctx: &Context) -> Vec<Group> {
        let why = match (&self.spec, &self.fault) {
            (None, _) => Some(NO_PLOT),
            (_, Some(_)) => Some(NO_FIT),
            _ => None,
        };
        let lifts = |level| {
            let spec = self.spec.as_ref()?;
            let family = self.family_off().map(str::to_owned);
            family.or_else(|| self.beside.plan.level_off(level, spec).map(Into::into))
        };
        let reset = (!self.beside.plan.curves().has_lifts()).then(|| "no curve is scaled or shifted.".to_owned());
        let is_zoomed = |spec| AxisName::ALL.into_iter().any(|axis| axis.look(spec).range.is_some());
        let is_fitted = !self.spec.as_ref().is_some_and(is_zoomed);
        let fit = is_fitted.then(|| "every axis fits already. Zoom or pan first.".to_owned());
        let drawn = self.drawing.as_ref().map(|drawing| drawing.group(ctx));
        let own = [
            add_curve(self.add_off()).off_because(why),
            heights([lifts(Lifted::SameHeight), lifts(Lifted::Stack), reset]).off_because(why),
            view(ctx, fit.or_else(|| why.map(str::to_owned)), None),
        ];
        drawn.into_iter().chain(own).collect()
    }

    /// Does what `tool` stands for, if it is one of the plot's.
    pub(crate) fn pick(&mut self, ctx: &Context, tool: Tool) {
        match tool {
            Tool::SameHeight => self.pending.push(Change::Beside(Edit::Level(Lifted::SameHeight))),
            Tool::Stack => self.pending.push(Change::Beside(Edit::Level(Lifted::Stack))),
            Tool::Reset => self.pending.push(Change::Beside(Edit::Reset)),
            Tool::FitAll => self.pending.push(Change::FitAll),
            Tool::FineLines => turn_fine_lines(ctx),
            tool => {
                if let Some(drawing) = &mut self.drawing {
                    drawing.pick(tool);
                }
            }
        }
    }

    /// What the menu of `tool` holds, if it is one of the plot's.
    pub(crate) fn tool_menu(&mut self, ui: &mut Ui, tool: Tool) {
        if tool == Tool::ListDrawn {
            if let Some(drawing) = &mut self.drawing {
                drawing.list_menu(ui);
            }
            return;
        }
        let Some(spec) = self.spec.clone().filter(|_| tool == Tool::AddCurve) else {
            return;
        };
        let mut changes = Vec::new();
        ui.set_min_width(WIDTH);
        for (side, name) in [(Side::Left, "On the left axis"), (Side::Right, "On the right axis")] {
            self.add_menu(ui, (&spec, side), (name, "Opens the tables of the project.", None), &mut changes);
        }
        self.pending.append(&mut changes);
    }
}
