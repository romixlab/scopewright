//! An item dragged by its name from beside the panel, as from a device's panel, and a panel that was made just now.

use crate::arranging::{GRID, block, button, hold, text, undo};
use crate::bench::{PATH, Window, with_supply, without_line};
use egui::{Id, Label, Pos2, Sense, Ui, vec2};
use egui_kittest::kittest::Queryable as _;
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::DataPathOwned;
use sw_commands::Commands;
use sw_fields_ui::pick_up_item;
use sw_panel_files_ui::PanelFileWidget;
use sw_panel_testkit::{Bench, shows, until};
use sw_panels::{MadePanel, tell_made};
use ve_widget::Widget;
use ve_widget::context::Context;
use ww_api::prelude::MaxLen;

/// The name of the item beside the tile.
const ITEM: &str = "the item";

/// The tile of a panel under the name of an item, in one window.
#[derive(Serialize, Deserialize)]
struct Beside {
    tile: PanelFileWidget,
    /// The role and the path of the item.
    item: (String, String),
    #[serde(skip)]
    commands: Option<Commands>,
    /// Told of before the tile opens.
    #[serde(skip)]
    made: Option<MadePanel>,
}

#[typetag::serde]
impl Widget for Beside {
    fn init(&mut self, cx: &Context) {
        self.tile.init(cx);
    }

    fn base_title(&self) -> &'static str {
        "Beside"
    }

    fn logic(&mut self, cx: &Context) {
        self.tile.logic(cx);
    }

    fn ui(&mut self, ui: &mut Ui, cx: &Context, id: Id) {
        if let Some(made) = self.made.take() {
            tell_made(ui.ctx(), made);
        }
        let name = ui.add(Label::new(ITEM).selectable(false).sense(Sense::drag()));
        if let Some(commands) = &self.commands {
            pick_up_item(&name, commands, (&self.item.0, &self.item.1), None);
        }
        self.tile.ui(ui, cx, id);
    }
}

/// The tile of the panel in `bench` with the item `path` of the device `role` beside it.
fn beside(bench: &Bench, (role, path): (&str, &str), made: Option<MadePanel>) -> Window {
    let at = DataPathOwned(MaxLen::new(PATH.to_owned()).expect("a short path"));
    let widget = Beside {
        tile: PanelFileWidget::of(&at),
        item: (role.to_owned(), path.to_owned()),
        commands: Some(bench.commands.clone()),
        made,
    };
    bench.show(Box::new(widget), vec2(520.0, 1_500.0))
}

/// Holds the item over `to` until the panel says that it takes it, and lets go.
fn drop_at(h: &mut Window, to: Pos2, does: &str) {
    let from = h.get_by_label(ITEM).rect().center();
    hold(h, from, to);
    until(h, "the panel to take it", |h| shows(h, does));
    button(h, to, false);
}

#[test]
fn an_item_is_dropped_where_it_is_let_go() {
    let (bench, _supply) = with_supply("psu", GRID);
    let mut h = beside(&bench, ("psu", "output.enabled"), None);
    until(&mut h, "the values", |h| shows(h, "Voltage: 0.000 V"));
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the blocks", |h| shows(h, "Voltage, column 1"));
    let to = Pos2::new(block(&h, "Current").left() + 5.0, block(&h, "Output on").center().y);
    drop_at(&mut h, to, "Adds a switch of output.enabled");
    until(&mut h, "the switch in the file", |_| text(&bench).contains("switch enabled "));
    let added = text(&bench);
    assert!(
        added.contains("switch enabled to=\"psu.output.enabled\" label=\"Enabled\" column=7 row=3"),
        "{added}"
    );
    assert_eq!(without_line(&added, "switch enabled "), GRID);
    undo(&bench);
    assert_eq!(text(&bench), GRID, "one undo takes the whole part back");
}

#[test]
fn a_locked_panel_takes_nothing() {
    let (bench, _supply) = with_supply("psu", GRID);
    let mut h = beside(&bench, ("psu", "output.enabled"), None);
    until(&mut h, "the values", |h| shows(h, "Voltage: 0.000 V"));
    let (from, to) = (h.get_by_label(ITEM).rect().center(), h.get_by_label("Output on").rect().center());
    hold(&mut h, from, to);
    assert!(!shows(&h, "Adds a"));
    button(&mut h, to, false);
    h.run_steps(20);
    assert_eq!(text(&bench), GRID);
}

#[test]
fn a_device_that_the_panel_does_not_name_comes_with_its_item() {
    let empty = "panel supply title=\"Bench supply\" words=1 {\n}\n";
    let (bench, _supply) = with_supply("psu", empty);
    let mut h = beside(&bench, ("psu", "output.measured_voltage"), None);
    until(&mut h, "the panel", |h| shows(h, "Arrange"));
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the list", |h| shows(h, "Add a text"));
    let to = h.get_by_label("Add a text").rect().center();
    drop_at(&mut h, to, "Adds a reading of output.measured_voltage");
    until(&mut h, "the reading in the file", |_| text(&bench).contains("reading "));
    let added = text(&bench);
    assert!(
        added.contains("uses {") && added.contains("api=\"sw_fake_device\""),
        "its device is named too: {added}"
    );
    until(&mut h, "the value of the supply", |h| shows(h, "0.000 V"));
    undo(&bench);
    assert_eq!(text(&bench), empty, "the device and the part are one step");
}

#[test]
fn a_panel_made_just_now_opens_unlocked() {
    let (bench, _supply) = with_supply("psu", GRID);
    let made = MadePanel {
        path: PATH.to_owned(),
        device: "psu".to_owned(),
        role: "psu".to_owned(),
    };
    let mut h = beside(&bench, ("psu", "output.enabled"), Some(made));
    until(&mut h, "its blocks, without a click", |h| shows(h, "Voltage, column 1, row 1"));
    h.get_by_label("Arrange").click_accesskit();
    until(&mut h, "the lock to close", |h| !shows(h, "Voltage, column 1, row 1"));
}
