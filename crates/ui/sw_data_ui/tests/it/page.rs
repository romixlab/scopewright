//! The page: empty, with its first entry, with each group, by the keyboard, and what each action that is off says.

use crate::bench::{PAGE, panel, settled};
use crate::made::{self, SCRIPT};
use egui::{Key, Rect, Theme, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::{Harness, Node, SnapshotResults};
use std::sync::Arc;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{EntryKindOwned, OldItems, OriginOwned};
use sw_data_ui::{DATA_TITLE, DataPanel, DataWish, EMPTY_TITLE, ReadDetail, TimelineWish};
use sw_settings::project_keys;
use ve_widget::WidgetInfo;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// What the Inspector's place says while nothing is picked.
const PICK: &str = "Pick an entry to see where it came from";
const GROUPS: [&str; 6] = ["Tables", "Pictures", "Files", "Scripts", "Notes", "Settings"];

fn full() -> Harness<'static, DataPanel> {
    settled(PAGE, |api| DataPanel::reading(api, made::answers(made::entries(), 0), made::details()))
}

fn path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("short"))
}

fn click(h: &mut Harness<'_, DataPanel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(6);
}

fn press(h: &mut Harness<'_, DataPanel>, key: Key) {
    h.key_press(key);
    h.run_steps(4);
}

/// The place of each part that must not move as entries come.
fn fixed(h: &Harness<'_, DataPanel>) -> Vec<Rect> {
    [
        "New",
        "Import",
        "Paste",
        "Keep a file",
        "From selection",
        "This project",
        "This PC",
        "Conditions",
        "Versions",
    ]
    .map(|label| h.get_all_by_label(label).next().expect("the part").rect())
    .into()
}

fn is_off(node: &Node<'_>) -> bool {
    node.accesskit_node().is_disabled()
}

/// Whether the card of the control `label` says `why` under the pointer.
fn says(h: &mut Harness<'_, DataPanel>, label: &str, why: &str) -> bool {
    h.get_all_by_label(label).next().expect("the control").hover();
    // the card waits a moment before it shows
    h.run_steps(60);
    let is_said = h.query_by_label_contains(why).is_some();
    h.hover_at(egui::pos2(1.0, 1.0));
    h.run_steps(60);
    is_said
}

#[test]
fn the_menu_offers_the_page() {
    assert!(inventory::iter::<WidgetInfo>().any(|widget| widget.base_title == DATA_TITLE));
}

/// In a low window the card keeps its frame whole, and what it says scrolls inside.
#[test]
fn the_card_of_an_empty_project_keeps_its_frame_in_a_low_window() {
    let mut h = settled(vec2(1050.0, 330.0), DataPanel::new);
    h.snapshot_options("data_page_empty_low", &sw_ui_testkit::snapshot_options());
}

/// An empty project shows the whole page: the bar, both places, every group with 0, the four starts, the Inspector's
/// headings.
#[test]
fn an_empty_project_shows_the_whole_page() {
    let h = panel();
    assert_eq!(h.state().entries(), 0);
    for label in ["New", "Import", "Paste", "Keep a file", "From selection", "This project", "This PC"] {
        assert!(h.query_all_by_label(label).next().is_some(), "{label}");
    }
    for group in GROUPS {
        h.get_by_label(&format!("{group}, 0"));
    }
    h.get_by_label(EMPTY_TITLE);
    h.get_by_label_contains("dropped here opens");
    h.get_by_label_contains("A table, a note or a script is written here");
    for start in ["Import a table", "Make a table from a selection", "Put in example data"] {
        h.get_by_label(start);
    }
    h.get_by_label(PICK);
    for heading in ["Conditions", "Columns", "Where it came from", "Versions", "Notes"] {
        assert!(h.query_all_by_label(heading).next().is_some(), "{heading}");
    }
}

/// The group Settings starts folded; open, it names each key a project may set.
#[test]
fn the_settings_name_the_keys_a_project_may_set() {
    let mut h = panel();
    assert!(h.query_by_label("timeline.fold_lanes").is_none(), "folded at first");
    click(&mut h, "Settings, 0");
    for key in project_keys::all() {
        h.get_by_label(key);
    }
}

#[test]
fn the_first_entry_takes_the_starts_away_and_moves_nothing() {
    let empty = panel();
    let first = made::entry("data/efficiency", made::table(1), 90);
    let one = settled(PAGE, |api| DataPanel::reading(api, made::answers(vec![first], 0), made::details()));
    one.get_by_label("Tables, 1");
    one.get_by_label("efficiency, 1 row");
    assert!(one.query_by_label(EMPTY_TITLE).is_none());
    assert!(one.query_by_label("Put in example data").is_none());
    for (before, after) in fixed(&empty).into_iter().zip(fixed(&one)) {
        assert_eq!(before, after);
    }
    let height = |h: &Harness<'_, DataPanel>, label: &str| h.get_by_label(label).rect().top();
    assert_eq!(height(&empty, "Pictures, 0"), height(&one, "Pictures, 0"), "the line took the place of the hint");
}

/// Each entry stands in its group with its fact, and what is wrong with it stands beside in a word.
#[test]
fn each_group_lists_its_entries_with_their_marks() {
    let mut h = full();
    for (group, count) in GROUPS.into_iter().zip([3, 1, 1, 1, 1, 1]) {
        h.get_by_label(&format!("{group}, {count}"));
    }
    for line in [
        "sweeps/efficiency, 401 rows, stale",
        "sweeps/gain, 12 rows, being written",
        "ripple, 64 rows, damaged",
        "burn-in, program",
    ] {
        h.get_by_label(line);
    }
    h.get_by_label_contains("photos/setup.jpg, 2");
    assert!(
        h.query_by_label_contains("setup.jpg")
            .is_some_and(|line| { line.accesskit_node().label().is_some_and(|said| said.ends_with("from outside")) })
    );
    click(&mut h, "Settings, 1");
    h.get_by_label_contains("timeline.fold_lanes, ");
    click(&mut h, "Tables, 3");
    assert!(h.query_by_label_contains("sweeps/gain").is_none(), "the group is folded");
}

#[test]
fn the_list_groups_by_folder_and_by_maker() {
    let mut h = full();
    h.get_by_label_contains("By kind").click();
    h.run_steps(4);
    assert!(is_off(&h.get_by_label("Condition")), "conditions are not read yet");
    click(&mut h, "Folder");
    h.get_by_label("sweeps, 2");
    h.get_by_label("photos, 1");
    h.get_by_label("Not in a folder, 5");
    h.get_by_label("gain, 12 rows, being written");
    h.get_by_label_contains("By folder").click();
    h.run_steps(4);
    click(&mut h, "Maker");
    h.get_by_label("roman, 7");
    h.get_by_label("Maker not known, 1");
}

#[test]
fn the_list_sorts_by_size() {
    let mut h = full();
    let top = |h: &Harness<'_, DataPanel>, name: &str| h.get_by_label_contains(name).rect().top();
    assert!(top(&h, "ripple, ") < top(&h, "sweeps/efficiency, "), "by name");
    h.get_by_label_contains("Name \u{e136}").click();
    h.run_steps(4);
    click(&mut h, "Largest");
    assert!(top(&h, "sweeps/efficiency, ") < top(&h, "ripple, "), "by size");
}

#[test]
fn a_search_narrows_the_list_and_escape_clears_it() {
    let mut h = full();
    let field = h.get_by_role(egui::accesskit::Role::TextInput);
    field.click();
    h.run_steps(2);
    h.event(egui::Event::Text("gain".to_owned()));
    h.run_steps(6);
    assert_eq!(h.state().entries(), 1);
    h.get_by_label("Tables, 1");
    h.get_by_label("Pictures, 0");
    assert!(h.query_by_label(EMPTY_TITLE).is_none(), "a search that finds little is no empty project");
    h.get_all_by_label("Nothing here fits the search").next().expect("said in a group");
    press(&mut h, Key::Escape);
    h.run_steps(4);
    assert_eq!(h.state().entries(), 8);
}

#[test]
fn this_pc_is_a_list_of_its_own() {
    let mut h = full();
    click(&mut h, "This PC");
    assert_eq!(h.state().entries(), 0);
    h.get_by_label("Tables, 0");
    assert!(h.query_by_label(EMPTY_TITLE).is_none(), "the project is not empty");
    click(&mut h, "This project");
    assert_eq!(h.state().entries(), 8);
}

/// The arrows, Home and End move the pick through the open groups; Enter opens a script.
#[test]
fn the_keyboard_walks_the_list_and_opens() {
    let mut h = full();
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run_steps(2);
    press(&mut h, Key::ArrowDown);
    assert_eq!(
        h.state().picked(),
        Some("data/ripple"),
        "the arrow down leaves the search field for the first entry"
    );
    press(&mut h, Key::Enter);
    assert_eq!(h.state_mut().take_wish(), None, "a damaged table opens in no tile");
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.state().picked(), Some("data/sweeps/efficiency"));
    press(&mut h, Key::Enter);
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Entry(path("data/sweeps/efficiency"))));
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.state().picked(), Some("data/ripple"));
    press(&mut h, Key::End);
    assert_eq!(h.state().picked(), Some("files/first run.md"), "the last open group is Notes");
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.state().picked(), Some("scripts/burn-in"));
    press(&mut h, Key::Enter);
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Script(Some(SCRIPT))));
    press(&mut h, Key::Home);
    assert_eq!(h.state().picked(), Some("data/ripple"));
}

/// What the app made is picked, whatever hid it: the search, the fold of its group and the other place.
#[test]
fn the_page_shows_and_picks_what_the_app_made() {
    let mut h = full();
    click(&mut h, "Tables, 3");
    click(&mut h, "This PC");
    h.state_mut().show_entry(path("data/ripple"));
    h.run_steps(6);
    assert_eq!(h.state().picked(), Some("data/ripple"));
    h.get_by_label("ripple, 64 rows, damaged");
}

#[test]
fn the_inspector_shows_the_entry_picked() {
    let mut h = full();
    click(&mut h, "sweeps/efficiency, 401 rows, stale");
    assert!(h.query_by_label(PICK).is_none());
    h.get_by_label("roman");
    h.get_by_label("stale");
    click(&mut h, "Run a step");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Step(vec![path("data/sweeps/efficiency")])));
    click(&mut h, "Export…");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Export(path("data/sweeps/efficiency"))));
    click(&mut h, "Open");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Entry(path("data/sweeps/efficiency"))));
    click(&mut h, "limits.pdf, 302.7 KiB");
    assert!(is_off(&h.get_by_label("Write a note")), "a file has no note beside it");
    assert!(is_off(&h.get_by_label("Export…")), "a file goes out as it is");
    click(&mut h, "Open");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Entry(path("files/limits.pdf"))));
    click(&mut h, "burn-in, program");
    click(&mut h, "Open");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Script(Some(SCRIPT))));
}

/// A click on the line whose words hold `part`, with `modifiers` down.
fn click_with(h: &mut Harness<'_, DataPanel>, part: &str, modifiers: egui::Modifiers) {
    h.get_by_label_contains(part).click_modifiers(modifiers);
    h.run_steps(6);
}

#[test]
fn several_tables_are_picked_and_go_into_a_step_together() {
    // in this order by name and by time
    let table = |(name, size)| made::entry(name, made::table(5), size);
    let tables = [("data/scan 1", 104), ("data/scan 2", 103), ("data/scan 3", 102)].map(table);
    let picture = made::entry("files/photo.png", made::file("image/png"), 101);
    let entries: Vec<_> = tables.into_iter().chain([picture]).collect();
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(entries, 0), made::details()));
    click(&mut h, "scan 1, 5 rows");
    click_with(&mut h, "scan 3, 5 rows", egui::Modifiers::SHIFT);
    h.get_by_label("3 entries are picked");
    assert!(is_off(&h.get_by_label("Remove")), "it is done to one at a time");
    click(&mut h, "Run a step");
    let all = ["data/scan 1", "data/scan 2", "data/scan 3"].map(path).to_vec();
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Step(all.clone())));
    click(&mut h, "Run a recipe on each");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::EachRecipe(all)));

    click_with(&mut h, "scan 2, 5 rows", egui::Modifiers::COMMAND);
    click(&mut h, "Run a step");
    let two = ["data/scan 1", "data/scan 3"].map(path).to_vec();
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Step(two)));

    click_with(&mut h, "photo.png, ", egui::Modifiers::COMMAND);
    assert!(is_off(&h.get_by_label("Run a step")), "a picture is no table");
    assert!(is_off(&h.get_by_label("Run a recipe on each")), "for neither");
    click(&mut h, "scan 1, 5 rows");
    assert!(!is_off(&h.get_by_label("Remove")), "a plain click picks one");
}

#[test]
fn a_recipe_opens_its_panel_and_so_does_a_table_that_one_made() {
    let recipe = made::entry("data/recipes/usual", EntryKindOwned::Recipe { steps: Count::new(3) }, 400);
    let result = made::entry("data/fits/one", made::table(5), 900);
    let details = made::details();
    let by_recipe: ReadDetail = Arc::new(move |api, asked| {
        let detail = details(api, asked);
        Box::pin(async move {
            let mut detail = detail.await?;
            detail.entry.origin = OriginOwned::Recipe;
            Ok(detail)
        })
    });
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(vec![recipe, result], 0), by_recipe));
    click(&mut h, "recipes/usual, 3 steps");
    click(&mut h, "Open");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Recipe(path("data/recipes/usual"))));
    click(&mut h, "fits/one, 5 rows");
    h.run_steps(60);
    click(&mut h, "Open its recipe");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Recipe(path("data/fits/one"))));
}

#[test]
fn the_example_data_is_a_wish_of_the_page() {
    let mut h = panel();
    click(&mut h, "Put in example data");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Example));
}

/// Every action that cannot run stays in sight, off, and its card says why in words.
#[test]
fn each_action_that_is_off_says_why() {
    let mut h = panel();
    for (label, why) in [
        ("Let go", "Pick an attached place first"),
        ("In files", "the text inside files is not"),
        ("Open", "Pick an entry in the list first"),
        ("Run a step", "Pick an entry in the list first"),
        ("Run a recipe on each", "Pick an entry in the list first"),
        ("Export…", "Pick an entry in the list first"),
        ("Take out", "Pick an entry in the list first"),
        ("Open outside", "Pick an entry in the list first"),
        ("Keep on this PC", "Pick an entry in the list first"),
        ("Put into the project", "Pick an entry in the list first"),
        ("Remove", "Pick an entry in the list first"),
        ("Rename or move", "Pick an entry in the list first"),
        ("Write a note", "Pick an entry in the list first"),
    ] {
        assert!(h.get_all_by_label(label).all(|node| is_off(&node)), "{label} is on");
        assert!(says(&mut h, label, why), "{label} does not say: {why}");
    }
}

/// A picture opens in another program; what may hold a program or a script does not, and says so.
#[test]
fn only_a_file_that_runs_nothing_opens_outside() {
    let entries = vec![
        made::entry("files/photo.png", made::file("image/png"), 900),
        made::entry("files/setup.sh", made::file("text/x-shellscript"), 900),
    ];
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(entries, 0), made::details()));
    click(&mut h, "photo.png, 900 B");
    assert!(!is_off(&h.get_by_label("Open outside")));
    click(&mut h, "setup.sh, 900 B");
    assert!(is_off(&h.get_by_label("Open outside")));
    assert!(says(&mut h, "Open outside", "Take it out instead"));
}

#[test]
fn the_menu_new_and_the_groups_plus_start_a_script() {
    let mut h = panel();
    click(&mut h, "New");
    assert!(is_off(&h.get_by_label("Folder")), "a folder is there with its first entry");
    click(&mut h, "Script");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Script(None)));
    click(&mut h, "Add a script");
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Script(None)));
}

#[test]
fn the_bar_and_the_first_start_ask_for_a_file_to_import() {
    let mut h = panel();
    for label in ["Import", "Import a table"] {
        click(&mut h, label);
        assert_eq!(h.state_mut().take_wish(), Some(DataWish::Import), "{label}");
    }
}

#[test]
fn a_selection_is_made_into_a_table_on_the_timeline_which_the_page_shows() {
    let mut h = panel();
    for label in ["From selection", "Make a table from a selection"] {
        click(&mut h, label);
        assert_eq!(h.state_mut().take_wish(), Some(DataWish::OnTimeline(TimelineWish::Selection)), "{label}");
    }
}

#[test]
fn a_file_is_kept_from_the_bar_the_starts_and_two_groups() {
    let mut h = panel();
    for label in ["Keep a file", "Add a picture", "Add a file"] {
        h.get_all_by_label(label).last().expect("the control").click();
        h.run_steps(6);
        assert_eq!(h.state_mut().take_wish(), Some(DataWish::KeepFile), "{label}");
    }
}

/// A script and a table do not leave for another program, a file does.
#[test]
fn only_a_file_is_taken_out_or_opened_outside() {
    let mut h = full();
    click(&mut h, "limits.pdf, 302.7 KiB");
    assert!(!is_off(&h.get_by_label("Take out")) && !is_off(&h.get_by_label("Open outside")));
    for line in ["burn-in, program", "sweeps/efficiency, 401 rows, stale"] {
        click(&mut h, line);
        assert!(is_off(&h.get_by_label("Take out")) && is_off(&h.get_by_label("Open outside")), "{line}");
    }
}

/// Entries that were not read are said, with the button that reads them.
#[test]
fn a_list_cut_short_says_so() {
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(made::entries(), 7), made::details()));
    h.get_by_label("7 entries are not read yet");
    click(&mut h, "Show more");
    assert_eq!(h.state().entries(), 8);
}

/// Beside a tile the page is narrow: the list stays whole, and an empty project still has its starts.
#[test]
fn a_narrow_page_keeps_the_list_and_the_starts() {
    let h = settled(vec2(400.0, 700.0), DataPanel::new);
    h.get_by_label("Tables, 0");
    h.get_by_label(EMPTY_TITLE);
    let h = settled(vec2(400.0, 700.0), |api| {
        DataPanel::reading(api, made::answers(made::entries(), 0), made::details())
    });
    h.get_by_label("Tables, 3");
    h.get_by_label(PICK);
}

#[test]
fn page_snapshots() {
    let mut results = SnapshotResults::new();
    for (theme, name) in [(Theme::Dark, "dark"), (Theme::Light, "light")] {
        for (mut h, what) in [(panel(), "empty"), (full(), "full")] {
            h.ctx.set_theme(theme);
            h.run_steps(4);
            if what == "full" {
                click(&mut h, "sweeps/efficiency, 401 rows, stale");
            }
            h.hover_at(egui::pos2(1.0, 1.0));
            h.run_steps(4);
            h.snapshot_options(format!("data_page_{what}_{name}"), &sw_ui_testkit::snapshot_options());
            results.extend_harness(&mut h);
        }
    }
}

/// The line above the list with what an older version kept.
#[test]
fn what_an_older_version_kept_is_said_above_the_list() {
    for (scripts, has_export_settings, says) in [
        (1, false, "1 script from an older version. They do not run from there."),
        (3, false, "3 scripts from an older version. They do not run from there."),
        (0, true, "Export settings from an older version. They do not hold from there."),
        (2, true, "2 scripts and export settings from an older version. They do not run or hold from there."),
    ] {
        let old = OldItems { scripts: Count::new(scripts), has_export_settings };
        let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers_with(made::entries(), old), made::details()));
        h.get_by_label(says);
        assert!(!is_off(&h.get_by_label("Bring them in")));
        click(&mut h, "burn-in, program");
        assert!(!is_off(&h.get_by_label("Remove")), "a script at its path is an entry like another");
    }
}

#[test]
fn a_script_of_an_older_version_says_what_to_do_first() {
    let mut entries = made::entries();
    for entry in &mut entries {
        if let EntryKindOwned::Script { is_old, .. } = &mut entry.kind {
            *is_old = true;
        }
    }
    let mut h = settled(PAGE, |api| DataPanel::reading(api, made::answers(entries, 0), made::details()));
    click(&mut h, "burn-in, program, older version");
    assert!(!is_off(&h.get_by_label("Open")), "it can be read");
    for label in ["Rename or move", "Remove", "Write a note"] {
        assert!(is_off(&h.get_by_label(label)), "{label} is on");
        assert!(says(&mut h, label, "press Bring them in"), "{label}");
    }
}
