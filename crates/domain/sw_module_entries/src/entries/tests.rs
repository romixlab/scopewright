use super::{Entry, Runs, entries, page};
use crate::made::{MODULE, a_call, entry, step, with, with_calls, work};
use eventfull_module_api::{ColumnOwned, Effect, Element, EntryOwned, FitsOwned, ItemTypeOwned, PlaceOwned, RunsOwned};
use eventfull_step_api::StepModuleDyn;
use std::num::{NonZeroU16, NonZeroU32};
use sw_capture::{EventsTrack, SeriesTrack};
use sw_data_api::{ENTRIES_PER_MODULE_MAX, MODULE_ENTRY_LABEL_MAX, ModuleEffect, ModuleMenu, ModuleWork};
use sw_export::Modules;
use sw_modules::{InUse, Listed};
use ww_si::Magnitude;
use ww_si::exact_units::Ratio64;
use ww_tape::{TrackDefOwned, TrackRepeat};
use ww_version::{FullVersion, Version, WireVersion};

const STEP: &str = eventfull_step_api::CONTRACT.id;

fn no_exports() -> Modules {
    Modules::built_in().expect("the app's own formats")
}

fn listed(offered: Vec<EntryOwned>) -> Vec<Entry> {
    entries(&with(offered), &no_exports())
}

/// The one entry of the list for `offered`.
fn only(offered: EntryOwned) -> Entry {
    let mut all = listed(vec![offered]);
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn off(entry: &Entry) -> Option<&str> {
    entry.told.places[0].off.as_ref().map(|off| off.as_str())
}

fn samples(element: ww_tape::Element) -> TrackDefOwned {
    let track = SeriesTrack {
        label: "current",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    track.def(1, 1, Ratio64::new(1_000_000_000, 1).expect("a ratio"))
}

fn events(path: &str, wire: WireVersion) -> TrackDefOwned {
    let track = EventsTrack {
        label: "bus",
        dimensions: &[],
        item_crate: FullVersion::new("bus_items", Version::new(1, 0, 0)),
        item_path: path,
        item_wire: wire,
        spans: false,
    };
    track.def((1, 1), TrackRepeat::Stream, &[])
}

fn frames(wire: WireVersion) -> FitsOwned {
    let ty = ItemTypeOwned {
        crate_id: "bus_items".to_owned(),
        path: "can::Frame".to_owned(),
        wire,
    };
    FitsOwned::Events { types: vec![ty] }
}

fn column(name: &str, unit: &str) -> ColumnOwned {
    ColumnOwned { name: name.to_owned(), unit: unit.to_owned() }
}

#[test]
fn the_apps_own_modules_offer_none() {
    assert_eq!(entries(&InUse::own(), &no_exports()), []);
}

#[test]
fn a_step_stands_on_a_table_that_has_its_columns() {
    let columns = vec![column("gain", "dB"), column("note", "")];
    let entry = only(entry("smooth", vec![PlaceOwned::Table { columns }], work(STEP, &step())));
    let fits = |columns: &[(&str, &str)]| entry.on_table(Some(columns)).is_some();
    assert!(fits(&[("frequency", "Hz"), ("note", ""), ("gain", "dB")]));
    assert!(!fits(&[("gain", "dB")]), "it needs all of them");
    assert!(!fits(&[("gain", "V"), ("note", "")]), "in their units");
    assert!(entry.on_table(None).is_none(), "columns that are not read fit nothing");
    assert!(entry.in_modules().is_none() && entry.on_device("bench_api").is_none());

    assert_eq!(off(&entry), None);
    let Some(Runs::Step(named)) = entry.runs() else {
        panic!("it runs a step: {entry:?}")
    };
    assert_eq!((named.module.as_str(), named.id.as_str()), (MODULE, step().as_str()));
    let place = &entry.told.places[0];
    assert_eq!(place.menu, ModuleMenu::Table);
    let said: Vec<&str> = place.says_fits.iter().map(|fits| fits.as_str()).collect();
    assert_eq!(said, ["the column gain in dB", "the column note"]);
}

#[test]
fn a_table_place_without_columns_fits_every_table() {
    let entry = only(entry("smooth", vec![PlaceOwned::Table { columns: vec![] }], work(STEP, &step())));
    assert!(entry.on_table(None).is_some() && entry.on_table(Some(&[])).is_some());
}

#[test]
fn a_lane_fits_by_its_items_and_a_selection_is_a_place_of_its_own() {
    let wire = WireVersion::new(1, 0);
    let runs = work(eventfull_pipeline_api::CONTRACT.id, "decode");
    let elements = FitsOwned::Series { elements: vec![Element::F32] };
    let entry = only(entry("decode", vec![PlaceOwned::Lane { fits: vec![frames(wire), elements] }], runs));
    assert!(entry.on_lane(&events("can::Frame", wire)).is_some());
    assert!(entry.on_lane(&events("lin::Frame", wire)).is_none(), "another type");
    assert!(entry.on_lane(&events("can::Frame", WireVersion::new(2, 0))).is_none(), "another line of the wire");
    assert!(entry.on_lane(&samples(ww_tape::Element::F32)).is_some());
    assert!(entry.on_lane(&samples(ww_tape::Element::I16)).is_none(), "another element");
    assert!(entry.on_selection(&events("can::Frame", wire)).is_none(), "it names the lane alone");
}

#[test]
fn a_selection_without_a_list_fits_every_track() {
    let entry = only(entry("cut", vec![PlaceOwned::Selection { fits: vec![] }], work(STEP, &step())));
    assert!(entry.on_selection(&samples(ww_tape::Element::I16)).is_some());
    assert!(entry.on_selection(&events("any::Item", WireVersion::new(1, 0))).is_some());
    assert_eq!(off(&entry), Some("a step takes a table: choose it in the menu of a table"));
}

#[test]
fn a_device_fits_by_the_crate_of_its_api_and_starts_nothing_yet() {
    let place = PlaceOwned::Device { api: "bench_api".to_owned(), wire: WireVersion::new(1, 0) };
    let entry = only(entry("probe", vec![place], work(STEP, &step())));
    assert!(entry.on_device("bench_api").is_some() && entry.on_device("other_api").is_none());
    assert_eq!(off(&entry), Some("no work of a module takes a device yet"));
}

#[test]
fn each_reason_why_an_entry_is_off_is_told() {
    let host = RunsOwned::Host {
        command: "data.remove".to_owned(),
        arguments: vec![],
        takes_clicked: true,
    };
    let call = RunsOwned::Call { name: "reset".to_owned(), effect: Effect::Read };
    let cases = [
        (RunsOwned::Panel { id: "main".to_owned() }, "panels of modules are not available yet"),
        (call, "its module does not offer what this entry runs"),
        (host, "the app opens none of its commands to modules yet"),
        (work("other_api", "x"), "the app runs no work of the contract other_api yet"),
        (work(STEP, "gone"), "its module does not offer what this entry runs"),
        (work(eventfull_reader_api::CONTRACT.id, "x"), "its module does not offer what this entry runs"),
    ];
    for (runs, why) in cases {
        let entry = only(entry("x", vec![PlaceOwned::Table { columns: vec![] }], runs));
        assert_eq!(off(&entry), Some(why));
    }
}

#[test]
fn a_work_that_the_person_did_not_allow_says_where_to_allow_it() {
    let reader = eventfull_reader_api::CONTRACT;
    let mut modules = with(vec![entry("read", vec![PlaceOwned::Modules], work(reader.id, "log"))]);
    let last = modules.steps.pop().expect("the module");
    let mut shape = last.shape().clone();
    let mut served = shape.serves[0].clone();
    served.contract.crate_id = reader.id.to_owned();
    shape.serves.push(served);
    let start = || -> Box<dyn StepModuleDyn> { panic!("a list starts no module") };
    modules.steps.push(Listed::own(shape, last.offers, start));
    let all = entries(&modules, &no_exports());
    let why = off(&all[0]).expect("off");
    assert!(why.contains("on the page Module programs"), "{why}");
}

#[test]
fn an_entry_whose_places_are_all_unknown_stands_off_in_the_menu_of_modules() {
    let newer = FitsOwned::Series { elements: vec![Element::Newer(77)] };
    for place in [PlaceOwned::Newer(77), PlaceOwned::Lane { fits: vec![newer] }] {
        let entry = only(entry("later", vec![place], work(STEP, &step())));
        assert!(entry.in_modules().is_some() && entry.on_lane(&samples(ww_tape::Element::F32)).is_none());
        assert_eq!(off(&entry), Some("the places of this entry are newer than the app: update the app"));
    }
}

#[test]
fn a_menu_holds_an_entry_once_whatever_fits() {
    let places = vec![
        PlaceOwned::Table { columns: vec![] },
        PlaceOwned::Table { columns: vec![column("gain", "dB")] },
    ];
    let entry = only(entry("smooth", places, work(STEP, &step())));
    let place = entry.on_table(Some(&[("gain", "dB")])).expect("it fits");
    assert!(place.says_fits.is_empty(), "the first one that fits");
    assert_eq!(entry.told.places.len(), 2);
}

#[test]
fn groups_come_in_order_and_the_order_of_the_module_stays_within_one() {
    let of = |id: &str, group: u8| EntryOwned {
        group,
        ..entry(id, vec![PlaceOwned::Modules], work(STEP, &step()))
    };
    let all = listed(vec![of("c", 2), of("a", 1), of("d", 2), of("b", 1)]);
    let ids: Vec<&str> = all.iter().map(|entry| entry.told.entry.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
}

#[test]
fn the_words_of_a_module_are_cut_to_one_clean_line() {
    let hostile = EntryOwned {
        label: "Open\n\u{202e}\u{0}  File".to_owned(),
        help: "long ".repeat(200),
        ..entry("a", vec![PlaceOwned::Modules], work(STEP, &step()))
    };
    let long = EntryOwned {
        label: "x".repeat(500),
        ..entry("b", vec![PlaceOwned::Modules], work(STEP, &step()))
    };
    let all = listed(vec![hostile, long]);
    assert_eq!(all[0].told.says_label.as_str(), "Open File");
    assert!(all[0].told.says_help.ends_with('…'));
    assert!(all[1].told.says_label.len() <= MODULE_ENTRY_LABEL_MAX);
}

#[test]
fn a_module_lists_so_many_and_the_pages_lead_through_all_of_them() {
    let max = ENTRIES_PER_MODULE_MAX.get();
    let of = |at: u32| entry(&format!("e{at}"), vec![PlaceOwned::Modules], work(STEP, &step()));
    let mut offered: Vec<EntryOwned> = (0..max + 3).map(of).collect();
    offered.insert(0, entry("no plain id", vec![PlaceOwned::Modules], work(STEP, &step())));
    let (modules, exports) = (with(offered), no_exports());
    let all = entries(&modules, &exports);
    assert_eq!(all.len(), max as usize);

    let (mut from, mut paged) = (None, Vec::new());
    loop {
        let page = page((&modules, &exports), from);
        assert_eq!(page.unfit.get(), 4);
        paged.extend(page.entries.into_inner());
        from = page.next;
        if from.is_none() {
            break;
        }
    }
    let told: Vec<_> = all.into_iter().map(|entry| entry.told).collect();
    assert_eq!(paged, told, "the command answers what the menus show");
    assert!(told.iter().all(|entry| entry.work == ModuleWork::Step && entry.module.is_program));
}

#[test]
fn an_entry_that_calls_its_module_is_on_and_tells_its_effect() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let newer = Effect::Newer(1_000_000);
    let effects = [
        ("read", Effect::Read, ModuleEffect::Read),
        ("edit", Effect::Edit, ModuleEffect::Edit),
        ("send", Effect::Outbound, ModuleEffect::Outbound),
        ("erase", Effect::Destructive, ModuleEffect::Destructive),
        ("newer", newer, ModuleEffect::Destructive),
    ];
    let offered = effects.map(|(name, effect, _)| entry(name, vec![PlaceOwned::Modules], a_call(name, effect)));
    let modules = with_calls(dir.path(), offered.to_vec(), || panic!("a list calls no module"));
    let all = entries(&modules, &no_exports());
    assert_eq!(all.len(), effects.len());
    for (entry, (name, _, told)) in all.iter().zip(effects) {
        assert_eq!((off(entry), entry.told.work, entry.told.effect), (None, ModuleWork::Call, Some(told)), "{name}");
        let Some(Runs::Call(named)) = entry.runs() else {
            panic!("it calls its module: {entry:?}")
        };
        assert_eq!((named.module.as_str(), named.id.as_str()), (MODULE, name));
    }
}
