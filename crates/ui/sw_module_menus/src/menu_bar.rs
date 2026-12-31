//! The menu of modules in the menu bar: Tools, Modules, a submenu for each module.

use crate::words::{about, label, title};
use sw_module_entries::{Entry, Runs};
use ve_basics::actions::{Actions, DynamicEntry, DynamicMenu};

/// Where the submenus stand.
const MENU: &str = "Tools/Modules";
/// The length of an id of a submenu, in bytes.
const ID_LEN: usize = 14;
/// Most modules with a submenu: more than the app takes of every contract together.
const MODULES_MAX: usize = 256;
/// The ids of the submenus.
static IDS: [[u8; ID_LEN]; MODULES_MAX] = ids();

/// `modules.at_000` and on: the menu bar takes no id made while the app runs.
const fn ids() -> [[u8; ID_LEN]; MODULES_MAX] {
    let mut all = [*b"modules.at_000"; MODULES_MAX];
    let mut at = 0;
    while at < MODULES_MAX {
        // each digit is below 10
        all[at][11] = b'0' + (at / 100) as u8;
        all[at][12] = b'0' + (at / 10 % 10) as u8;
        all[at][13] = b'0' + (at % 10) as u8;
        at += 1;
    }
    all
}

/// The id of each submenu, in order.
fn submenus() -> impl Iterator<Item = &'static str> {
    IDS.iter().filter_map(|id| core::str::from_utf8(id).ok())
}

/// Puts the entries of `all` that stand in the menu of modules into the menu bar, in place of those there; without one the
/// menu is not there. While `blocked` says why no file can be asked for, those that read one are off with it.
pub fn in_menu_bar(actions: &mut Actions, all: &[Entry], blocked: Option<&str>) {
    let shown: Vec<&Entry> = all.iter().filter(|entry| entry.in_modules().is_some()).collect();
    let mut modules = shown.chunk_by(|a, b| a.told.entry.module == b.told.entry.module);
    for id in submenus() {
        let Some(own) = modules.next() else {
            actions.clear_dynamic(id);
            continue;
        };
        // a slash in a name would open a menu of its own
        let name = own.first().map(|entry| title(entry).replace('/', "\u{2215}")).unwrap_or_default();
        let entries = own.iter().map(|entry| line(entry, blocked));
        actions.set_dynamic(DynamicMenu::new(id, format!("{MENU}/{name}")).entries(entries));
    }
}

fn line(entry: &Entry, blocked: Option<&str>) -> DynamicEntry {
    let line = DynamicEntry::new(key(entry), label(entry)).tooltip(about(entry));
    let off = entry.in_modules().and_then(|place| place.off.as_ref()).map(|off| off.as_str());
    let reads = matches!(entry.runs(), Some(Runs::Reader(_)));
    match off.or_else(|| blocked.filter(|_| reads)) {
        Some(off) => line.disabled_because(off),
        None => line,
    }
}

fn key(entry: &Entry) -> String {
    format!("{}/{}", entry.told.entry.module.as_str(), entry.told.entry.id.as_str())
}

/// What the entry `key` of the submenu `id` runs, by `all` as it is now: `None` where the menu is another one, and an error with
/// why where the entry can't be chosen any more.
pub fn chosen_in_menu_bar(all: &[Entry], (id, picked): (&str, &str)) -> Option<Result<Runs, String>> {
    submenus().find(|known| *known == id)?;
    let Some(entry) = all.iter().find(|entry| key(entry) == picked) else {
        return Some(Err("The module of this entry is no longer in use".to_owned()));
    };
    let off = match entry.in_modules() {
        Some(place) => place.off.as_ref().map(|off| off.as_str().to_owned()),
        None => Some("The module no longer has this entry in the menu".to_owned()),
    };
    Some(match (off, entry.runs()) {
        (Some(off), _) => Err(off),
        (None, Some(runs)) => Ok(runs),
        (None, None) => Err("The app does not run what this entry names".to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::{chosen_in_menu_bar, in_menu_bar, submenus};
    use sw_export::Modules;
    use sw_module_entries::made::{PlaceOwned, TITLE, a_step, entry, with};
    use sw_module_entries::{Entry, entries};
    use ve_basics::actions::Actions;

    fn listed() -> Vec<Entry> {
        let offered = vec![entry("smooth", vec![PlaceOwned::Modules], a_step())];
        entries(&with(offered), &Modules::built_in().expect("the app's own formats"))
    }

    #[test]
    fn a_module_has_a_submenu_while_it_is_in_use() {
        let mut actions = Actions::from_list([]);
        let id = submenus().next().expect("the first");
        in_menu_bar(&mut actions, &[], None);
        assert!(actions.dynamic(id).is_none(), "no menu without an entry");
        in_menu_bar(&mut actions, &listed(), None);
        let menu = actions.dynamic(id).expect("its submenu");
        assert_eq!(menu.group(), format!("Tools/Modules/{TITLE}"));
        in_menu_bar(&mut actions, &[], None);
        assert!(actions.dynamic(id).is_none(), "the module was turned off");
    }

    #[test]
    fn a_pick_is_judged_by_the_modules_in_use_when_it_is_made() {
        let id = submenus().next().expect("the first");
        let key = "org.example.bench/smooth";
        let all = listed();
        let off = chosen_in_menu_bar(&all, (id, key)).expect("its menu").expect_err("a step takes a table");
        assert!(off.contains("the menu of a table"), "{off}");
        let gone = chosen_in_menu_bar(&[], (id, key)).expect("its menu").expect_err("turned off meanwhile");
        assert!(gone.contains("no longer in use"), "{gone}");
        assert_eq!(chosen_in_menu_bar(&all, ("data.import_modules", key)), None, "another menu");
    }
}
