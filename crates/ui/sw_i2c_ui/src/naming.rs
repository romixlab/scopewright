//! Bytes of the grid given a name and a form, kept as a register of one's own map (I2C-5).
//!
//! The first name makes the map: a file `files/regmaps/<name>.toml` of the project, which the chip then has like any
//! other map. A later name goes into the file as it is at that moment, so what someone else put into it stays.

mod form;

use crate::bus::TileBus;
use crate::calls;
use crate::grid::{Grid, Picked, fact, field};
use egui::{Button, Ui};
use form::{Form, id_of};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_library_api::{RegmapInfoOwned, RegmapOrigin};
use sw_i2c::ChipAddress;
use sw_panels::Failed;
use sw_regmap::{Access, ByteOrder, ChipMap, NAME_MAX, RegisterWidth, UNIT_MAX};
use ve_basics::calls::im_promise::Promise;
use ve_theme::props::Segmented;
use ve_theme::{Tip, Tone, UiExt as _};

/// Where the project keeps its register maps.
const FOLDER: &str = "files/regmaps";
/// Width of the field of a name, in points.
const NAME_WIDTH: f32 = 120.0;
/// Width of the field of a number or a unit, in points.
const NUMBER_WIDTH: f32 = 52.0;
/// Most characters of a number.
const NUMBER_CHARS_MAX: usize = 12;

/// What the tile keeps between frames for it.
#[derive(Default)]
pub(crate) struct Naming {
    form: Form,
    /// The chip the form is filled for.
    chip: Option<ChipAddress>,
    /// What the person calls the map of their own that a chip had last, by the chip's address: the bus's file
    /// does not say it any more once the chip shows its plain registers.
    own: BTreeMap<ChipAddress, String>,
    writing: Option<Writing>,
    /// Why the last name was not kept.
    refused: Option<String>,
}

/// A register on its way into its map.
struct Writing {
    chip: ChipAddress,
    /// The id of the map.
    map: String,
    answer: Promise<Result<(), String>, Failed>,
}

/// The map that the form names.
enum Target {
    /// There is none of this name: the register makes it.
    New,
    /// It is read.
    Reading,
    /// It is a file of the project.
    There(Arc<ChipMap>),
    /// No register can be added to it, for this reason.
    Closed(String),
}

impl Target {
    /// The map the project has under the id `id`.
    fn of(bus: &mut TileBus, id: &str) -> Self {
        let origin = match bus.maps() {
            Ok(maps) => maps.iter().find(|map| map.id.as_str() == id).map(|map| map.origin),
            Err(why) => return Self::Closed(format!("The register maps cannot be listed: {why}")),
        };
        let place = match origin {
            None => return Self::New,
            Some(RegmapOrigin::Project) => {
                return match bus.map(id) {
                    None => Self::Reading,
                    Some(Ok(map)) => Self::There(map),
                    Some(Err(why)) => Self::Closed(format!("The map {id} cannot be read: {why}")),
                };
            }
            Some(RegmapOrigin::App) => "The app",
            Some(RegmapOrigin::Pc) => "This PC",
            Some(RegmapOrigin::Unknown(_)) => "Another place",
        };
        Self::Closed(format!("{place} has a map {id} already: choose another name for yours"))
    }

    fn map(&self) -> Option<&Arc<ChipMap>> {
        match self {
            Self::There(map) => Some(map),
            Self::New | Self::Reading | Self::Closed(_) => None,
        }
    }

    /// How it is told beside the map's name.
    fn text(&self) -> String {
        match self {
            Self::New => "new".to_owned(),
            Self::Reading => "being read".to_owned(),
            Self::There(map) if map.registers.len() == 1 => "1 register".to_owned(),
            Self::There(map) => format!("{} registers", map.registers.len()),
            Self::Closed(_) => "taken".to_owned(),
        }
    }
}

impl Naming {
    /// Takes the answers of this frame and draws the form for the stretch picked in `grid`, which carries the names of
    /// the map then.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, grid: &mut Grid) {
        self.follow(bus);
        let Some(chip) = grid.shown() else {
            // a chip that has a map now fills the form anew when its grid shows again
            self.chip = None;
            self.remember(bus);
            return;
        };
        self.fill_for(bus, chip);
        let id = self.form.map_id();
        let target = match &id {
            Ok(id) => Target::of(bus, id),
            Err(why) => Target::Closed(why.clone()),
        };
        grid.show_names(target.map().cloned());
        if let Some(picked) = grid.picked() {
            ui.horizontal_wrapped(|ui| self.fields(ui, &picked));
            ui.horizontal_wrapped(|ui| {
                self.reads_as(ui, &picked);
                self.map_field(ui, &target);
                if self.add_button(ui, bus, &target, &picked)
                    && let Ok(id) = id
                {
                    self.start(bus, picked, id, matches!(target, Target::New));
                }
            });
        }
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, why.as_str());
        }
    }

    /// Takes the answer of a register on its way: the chip has the map then.
    fn follow(&mut self, bus: &mut TileBus) {
        let Some(answer) = self.writing.as_mut().and_then(|writing| writing.answer.take()) else {
            return;
        };
        let Some(Writing { chip, map, .. }) = self.writing.take() else {
            return;
        };
        let kept = answer.map_err(|failure| failure.to_string()).and_then(|kept| kept);
        if let Err(why) = kept {
            self.refused = Some(format!("Not added: {why}"));
            return;
        }
        // what was read of the map is older than the file
        bus.forget_map(&map);
        self.form.name.clear();
        let given = bus.change_file(|file| file.chip_mut(chip).map = Some(map.clone()));
        self.refused = given
            .err()
            .map(|why| format!("The map {map} has the register, but the chip did not get the map: {why}"));
    }

    /// Remembers the map of the picked chip when it is a file of the project, so the next name goes into it.
    fn remember(&mut self, bus: &TileBus) {
        let Some(chip) = bus.picked().and_then(|address| bus.file()?.chip(address)) else {
            return;
        };
        let (Some(id), Ok(maps)) = (&chip.map, bus.maps()) else { return };
        let is_own = |map: &&RegmapInfoOwned| map.origin == RegmapOrigin::Project && map.id.as_str() == id;
        let Some(map) = maps.iter().find(is_own) else { return };
        // a file made elsewhere may be called otherwise than its chip
        let name = [map.chip.as_str(), map.id.as_str()].into_iter().find(|name| id_of(name).as_ref() == Ok(id));
        if let Some(name) = name {
            self.own.insert(chip.address, name.to_owned());
        }
    }

    /// Fills the form for `chip` when it was for another one: no name yet, and the map it had last or one called
    /// after the chip.
    fn fill_for(&mut self, bus: &TileBus, chip: ChipAddress) {
        if self.chip == Some(chip) {
            return;
        }
        (self.chip, self.refused) = (Some(chip), None);
        self.form.name.clear();
        let named = || bus.file()?.chip(chip).map(|chip| chip.name.clone());
        self.form.map = self.own.get(&chip).cloned().or_else(named).unwrap_or_default();
        if self.form.map_id().is_err() {
            self.form.map = format!("Chip {}", chip.text());
        }
    }

    /// The name of the register and how its value reads.
    fn fields(&mut self, ui: &mut Ui, picked: &Picked) {
        let form = &mut self.form;
        let name_about = "What these bytes are called, as the chip's manual writes it";
        field(ui, &mut form.name, ("Name of the register", name_about), (NAME_WIDTH, NAME_MAX));
        let one_byte = (picked.stretch.as_one(picked.width) == Some(RegisterWidth::One)).then_some("One byte has no order");
        Segmented::new(&mut form.order)
            .id_salt("i2c-naming-order")
            .item_if(
                ByteOrder::HighFirst,
                "High first",
                "The highest byte comes first, as most sensors send it",
                one_byte,
            )
            .item_if(
                ByteOrder::LowFirst,
                "Low first",
                "The lowest byte comes first, as TI's battery chips send it",
                one_byte,
            )
            .show(ui);
        Segmented::new(&mut form.signed)
            .id_salt("i2c-naming-sign")
            .item(false, "Unsigned", "The number goes from 0 up")
            .item(true, "Signed", "The number can be negative, in two's complement")
            .show(ui);
        ui.muted_label("÷");
        let divide_about = "What the number is divided by: 340 or 16.4. A number below 1 multiplies.";
        field(ui, &mut form.divide, ("Divisor", divide_about), (NUMBER_WIDTH, NUMBER_CHARS_MAX));
        ui.muted_label("+");
        let plus_about = "What is added after the division, in the unit of the value: 36.53";
        field(ui, &mut form.plus, ("Offset", plus_about), (NUMBER_WIDTH, NUMBER_CHARS_MAX));
        ui.muted_label("unit");
        field(
            ui,
            &mut form.unit,
            ("Unit", "The unit of the value: V, g. It may stay empty."),
            (NUMBER_WIDTH, UNIT_MAX),
        );
        Segmented::new(&mut form.access)
            .id_salt("i2c-naming-access")
            .item(Access::Read, "Read only", "The map offers no write to this register")
            .item(Access::ReadWrite, "Read and write", "The map lets a person write this register")
            .show(ui);
    }

    /// The value of the picked bytes in the form, or which field stops it.
    fn reads_as(&self, ui: &mut Ui, picked: &Picked) {
        ui.muted_label("reads as");
        let about = "The picked bytes in this form, with the digits one step of the raw number needs";
        match self.form.reads_as(picked) {
            Ok(value) => fact(ui, "Reads as", about, &value),
            Err(why) => {
                let warn = ui.tokens().colors.warn;
                Tip::new("Reads as").text(about).show(ui.colored_label(warn, why));
            }
        }
    }

    /// The name of the map, and whether there is one of that name.
    fn map_field(&mut self, ui: &mut Ui, target: &Target) {
        ui.muted_label("in the map");
        let about = "The map of your own that keeps the name. It is a file of the project, called after this name.";
        field(ui, &mut self.form.map, ("Name of the map", about), (NAME_WIDTH, NAME_MAX));
        let file = self.form.map_id().map(|id| format!("{FOLDER}/{id}.toml")).unwrap_or_default();
        Tip::new("Your map")
            .value(file)
            .text("Whether the project has this map, and how many registers it names")
            .show(ui.muted_label(target.text()));
    }

    /// Add to my map; whether it was clicked.
    fn add_button(&self, ui: &mut Ui, bus: &TileBus, target: &Target, picked: &Picked) -> bool {
        let why = self.why_not(bus, target, picked);
        let add = ui.add_enabled(why.is_none(), Button::new("Add to my map"));
        Tip::new("Add to my map")
            .text("Keeps this name in the map, and the chip shows its registers by that map. Plain registers brings the grid back.")
            .off_because(why)
            .show(add)
            .clicked()
    }

    /// Why the register cannot be added now.
    fn why_not(&self, bus: &TileBus, target: &Target, picked: &Picked) -> Option<String> {
        if self.writing.is_some() {
            return Some("The register before is being added".to_owned());
        }
        if bus.file().is_none() {
            let why = bus.file_failure().unwrap_or("it is not read yet");
            return Some(format!("The chip gets its map in the bus's file, and {why}"));
        }
        let map = match target {
            Target::New => None,
            Target::There(map) => Some(&**map),
            Target::Reading => return Some("The map is being read".to_owned()),
            Target::Closed(why) => return Some(why.clone()),
        };
        // the id was good, or the target is closed; it changes nothing about whether the register fits
        let id = self.form.map_id().unwrap_or_default();
        self.form.added_to(map, &id, picked).err()
    }

    /// Sends the register of `picked` into the map `id`, which `is_new` or a file of the project.
    fn start(&mut self, bus: &TileBus, picked: Picked, id: String, is_new: bool) {
        let (form, map, chip) = (self.form.clone(), id.clone(), picked.chip);
        let add = |api| sw_panels::answered(add(api, form, picked, id, is_new));
        let answer = sw_panels::spawn(bus.api(), "i2c.name", add);
        (self.writing, self.refused) = (Some(Writing { chip, map, answer }), None);
    }
}

/// Puts the register that `form` makes of `picked` into the map `id` and writes its file. A map that `is_new` never
/// takes the place of a file, also not of one that could not be read as a map.
async fn add(api: Caller, form: Form, picked: Picked, id: String, is_new: bool) -> Result<(), String> {
    let there = if is_new {
        None
    } else {
        Some(calls::map(api.clone(), id.clone()).await?)
    };
    let map = form.added_to(there.as_ref(), &id, &picked)?;
    let text = sw_regmap::file::text(&map).map_err(|why| why.to_string())?;
    calls::put_text(api, format!("{FOLDER}/{id}.toml"), text, !is_new).await
}
