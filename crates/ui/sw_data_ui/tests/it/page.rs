//! The page's list.

use crate::bench::panel;
use egui_kittest::kittest::Queryable as _;
use sw_data_ui::{DATA_TITLE, EMPTY_TITLE};
use ve_widget::WidgetInfo;

#[test]
fn the_menu_offers_the_list() {
    assert!(inventory::iter::<WidgetInfo>().any(|widget| widget.base_title == DATA_TITLE));
}

#[test]
fn a_project_without_entries_says_so_and_names_a_way_in() {
    let h = panel();
    h.get_by_label(EMPTY_TITLE);
    h.get_by_label_contains("Drop a file");
    assert_eq!(h.state().entries(), 0);
}
