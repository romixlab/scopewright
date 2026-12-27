//! The choice of the picked chip's register map: of the app, of the project, on this PC, or none (I2C-5).
//!
//! The choice is the person's and is kept in the project with the chip. Nothing is sent to the chip for it.

use crate::bus::TileBus;
use crate::chips::{file_off, hex};
use crate::named::name;
use egui::{Ui, WidgetType};
use sw_api::sw_library_api::{RegmapInfoOwned, RegmapOrigin};
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Most maps of a group shown before the rest goes under a fold.
const SHOWN_MAX: usize = 12;
/// A chip without a map.
const PLAIN: &str = "Plain registers";
/// The groups: where their maps come from, their name, and what stands there while there are none.
const GROUPS: [(RegmapOrigin, &str, &str); 3] = [
    (RegmapOrigin::App, "In the app", "The app has no map."),
    (
        RegmapOrigin::Project,
        "In this project",
        "None. A map is a file files/regmaps/<name>.toml of the project's data.",
    ),
    (
        RegmapOrigin::Pc,
        "On this PC",
        "None. Keep a map of a project on this PC to have it in every project.",
    ),
];

/// What the tile keeps between frames for it.
#[derive(Debug, Default)]
pub(crate) struct Pick {
    /// The chip whose choice is open.
    open: Option<u8>,
    /// Why the last choice was not kept.
    failure: Option<String>,
}

/// What the person chose for a chip.
#[derive(Debug)]
enum Choice {
    /// No map.
    Plain,
    /// The map of this id.
    Map(String),
}

impl Pick {
    /// Takes the answers of this frame and draws it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus) {
        let picked = bus.picked();
        // another chip was picked meanwhile
        self.open = self.open.filter(|open| Some(*open) == picked);
        let chosen = picked.and_then(|address| bus.file()?.chip(address)?.map.clone());
        let why = off(bus, picked);
        ui.horizontal_wrapped(|ui| {
            let about = "Chooses another register map for this chip, or none. Lists the maps of the app, of this project and of this PC.";
            if ui.add(ActionButton::new("Map", about).disabled_because(why.clone())).clicked() {
                self.open = if self.open.is_some() { None } else { picked };
            }
            if picked.is_some() {
                current(ui, bus, chosen.as_deref());
            }
        });
        if let Some(address) = self.open.filter(|_| why.is_none()) {
            self.list(ui, bus, address, chosen.as_deref());
        }
        if let Some(why) = &self.failure {
            notice(ui, Tone::Crit, format!("The map was not chosen: {why}"));
        }
    }

    /// The maps by where they come from, and the choice of none.
    fn list(&mut self, ui: &mut Ui, bus: &mut TileBus, address: u8, chosen: Option<&str>) {
        let is_back = ui
            .horizontal(|ui| {
                ui.strong(format!("A map for {}", hex(address)));
                ui.add(ActionButton::new("Back", "Changes nothing")).clicked()
            })
            .inner;
        if is_back {
            self.open = None;
            return;
        }
        let mut choice = None;
        match bus.maps() {
            Err(why) => drop(notice(ui, Tone::Crit, format!("The register maps cannot be listed: {why}"))),
            Ok(maps) => {
                for (origin, title, none) in GROUPS {
                    let of: Vec<_> = maps.iter().filter(|map| map.origin == origin).collect();
                    ui.muted_label(title);
                    if of.is_empty() {
                        ui.label(none);
                    }
                    choice = choice.or(group(ui, title, &of, chosen));
                }
                let known = GROUPS.map(|(origin, ..)| origin);
                let others: Vec<_> = maps.iter().filter(|map| !known.contains(&map.origin)).collect();
                if !others.is_empty() {
                    ui.muted_label("From elsewhere");
                    choice = choice.or(group(ui, "From elsewhere", &others, chosen));
                }
            }
        }
        ui.muted_label("Without a map");
        let plain = ui.selectable_label(chosen.is_none(), PLAIN);
        let about = "Shows the chip's registers as a grid of bytes. Name them as you learn them.";
        if Tip::new(PLAIN).text(about).show(plain).clicked() {
            choice = Some(Choice::Plain);
        }
        if let Some(choice) = choice {
            self.choose(bus, address, choice);
        }
    }

    /// Keeps `choice` for the chip at `address`.
    fn choose(&mut self, bus: &mut TileBus, address: u8, choice: Choice) {
        let kept = bus.change_file(|file| match choice {
            Choice::Map(id) => file.chip_mut(address).map = Some(id),
            // a chip the project does not know has no map already
            Choice::Plain if file.chip(address).is_none() => {}
            Choice::Plain => file.chip_mut(address).map = None,
        });
        self.failure = kept.err().map(|why| why.to_string());
        self.open = None;
    }
}

/// Why no map can be chosen now.
fn off(bus: &TileBus, picked: Option<u8>) -> Option<String> {
    if picked.is_none() {
        return Some("No chip is picked. Click the address of one.".to_owned());
    }
    file_off(bus)
}

/// The map in use, `chosen`.
fn current(ui: &mut Ui, bus: &TileBus, chosen: Option<&str>) {
    let Some(id) = chosen else {
        Tip::new(PLAIN).text("This chip has no register map").show(ui.label(PLAIN));
        return;
    };
    let map = bus.maps().unwrap_or_default().iter().find(|map| map.id.as_str() == id);
    match map {
        Some(map) => drop(Tip::new(map.chip.as_str()).text(about(map)).show(ui.label(map.chip.as_str()))),
        None => {
            let label = ui.label(format!("{id}, which is not there"));
            let about = "The project keeps this map's id for the chip, but no map of that id is listed. Its file is gone or has a mistake.";
            Tip::new(id).text(about).show(label);
        }
    }
}

/// The buttons of the maps of one group, the rest of a long one under a fold.
fn group(ui: &mut Ui, title: &str, maps: &[&RegmapInfoOwned], chosen: Option<&str>) -> Option<Choice> {
    let (first, rest) = maps.split_at(maps.len().min(SHOWN_MAX));
    let mut choice = None;
    for map in first {
        choice = choice.or(button(ui, map, chosen));
    }
    if !rest.is_empty() {
        let more = format!("The rest of the maps: {}", rest.len());
        let (fold, inner) = ve_basics::fold_rest(ui, ("sw_i2c_ui::pick", title), more, |ui| {
            rest.iter().fold(None, |choice: Option<Choice>, map| {
                let clicked = button(ui, map, chosen);
                choice.or(clicked)
            })
        });
        Tip::new("More maps").text("Shows or hides the rest of the maps, by their ids").show(fold);
        choice = choice.or(inner.flatten());
    }
    choice
}

/// One map to choose.
fn button(ui: &mut Ui, map: &RegmapInfoOwned, chosen: Option<&str>) -> Option<Choice> {
    let id = map.id.as_str();
    let button = ui.selectable_label(chosen == Some(id), format!("{} ({id})", map.chip.as_str()));
    // two maps can be of one chip
    let label = format!("Map {id}");
    name(&button, WidgetType::SelectableLabel, &label);
    let is_clicked = Tip::new(label).text(about(map)).show(button).clicked();
    is_clicked.then(|| Choice::Map(id.to_owned()))
}

/// What a map covers, and the address its chip usually has.
fn about(map: &RegmapInfoOwned) -> String {
    let address = map.address.map(|address| format!("Usual address {}.", hex(address)));
    let texts = [Some(map.description.to_string()), address];
    texts.into_iter().flatten().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n")
}
