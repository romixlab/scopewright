//! How an XY view draws its path, its tube and its grid (TL-262): as a layout saves it, and as the commands change it.
//!
//! What is saved names tubes and grids by ids of its own, so a view one of a later version saved opens with the default
//! in its place; what is as at first is not written, so an earlier version reads the rest.

use eventfull_view::xy::{GRID_STRENGTH, XyGrid, XyGridLook, XyLook, XyModulation, XyStyle, XyTube};
use exact_units::Nanos;
use serde::{Deserialize, Serialize};
use sw_api::sw_layouts_api as api;
use sw_commands::XyWanted;

/// The tubes by their ids in a layout.
const TUBES: [(&str, XyTube); 8] = [
    ("own", XyTube::Own),
    ("p1", XyTube::P1),
    ("p3", XyTube::P3),
    ("p4", XyTube::P4),
    ("p7", XyTube::P7),
    ("p11", XyTube::P11),
    ("p31", XyTube::P31),
    ("p39", XyTube::P39),
];
/// The grids by their ids in a layout.
const GRIDS: [(&str, XyGrid); 6] = [
    ("none", XyGrid::None),
    ("lines", XyGrid::Lines),
    ("dots", XyGrid::Dots),
    ("scope", XyGrid::Scope),
    ("polar", XyGrid::Polar),
    ("constellation", XyGrid::Constellation),
];
/// The modulations by their ids in a layout.
const MODULATIONS: [(&str, XyModulation); 6] = [
    ("bpsk", XyModulation::Bpsk),
    ("qpsk", XyModulation::Qpsk),
    ("psk8", XyModulation::Psk8),
    ("qam16", XyModulation::Qam16),
    ("qam64", XyModulation::Qam64),
    ("qam256", XyModulation::Qam256),
];
/// A grid at its whole strength, in percent.
const FULL: u8 = 100;

/// The id of `value` in `table`; `None` for one it lacks.
fn id_of<T: PartialEq>(table: &[(&str, T)], value: &T) -> Option<String> {
    table.iter().find(|(_, of)| of == value).map(|(id, _)| (*id).to_owned())
}

/// What `id` names in `table`; the default for none, or one this version does not know.
fn by_id<T: Copy + Default>(table: &[(&str, T)], id: Option<&str>) -> T {
    let found = id.and_then(|id| table.iter().find(|(of, _)| *of == id));
    found.map_or_else(T::default, |(_, value)| *value)
}

/// How a view draws its path: lines without a grid at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub(crate) struct Look(XyLook);

impl Look {
    /// Phosphor whose light never fades: how the demo's XY views open, in the loop and in its project.
    pub(crate) const FOR_EVER: Self = Self(XyLook {
        style: XyStyle::Phosphor,
        persistence: None,
        tube: XyTube::Own,
        grid: XyGridLook {
            kind: XyGrid::None,
            strength: GRID_STRENGTH,
            modulation: XyModulation::Qpsk,
            level: None,
        },
    });

    /// The look with what the commands want of it.
    pub(crate) fn with(self, wanted: XyWanted) -> Self {
        let Self(mut look) = self;
        if let Some(tube) = wanted.tube {
            look = match tube_of(tube) {
                Some(tube) => look.with_tube(tube),
                None => XyLook { style: XyStyle::Lines, ..look },
            };
        }
        if let Some((grid, strength)) = wanted.grid {
            let (kind, modulation) = grid_of(grid);
            look.grid = XyGridLook {
                kind,
                strength: strength.get().min(FULL),
                modulation: modulation.unwrap_or(look.grid.modulation),
                ..look.grid
            };
        }
        Self(look)
    }
}

impl From<XyLook> for Look {
    fn from(look: XyLook) -> Self {
        Self(look)
    }
}

impl From<Look> for XyLook {
    fn from(look: Look) -> Self {
        look.0
    }
}

/// The view's tube for the commands' `tube`; `None` for lines.
const fn tube_of(tube: api::XyTube) -> Option<XyTube> {
    Some(match tube {
        api::XyTube::Lines => return None,
        api::XyTube::Own | api::XyTube::Unknown(_) => XyTube::Own,
        api::XyTube::P1 => XyTube::P1,
        api::XyTube::P3 => XyTube::P3,
        api::XyTube::P4 => XyTube::P4,
        api::XyTube::P7 => XyTube::P7,
        api::XyTube::P11 => XyTube::P11,
        api::XyTube::P31 => XyTube::P31,
        api::XyTube::P39 => XyTube::P39,
    })
}

/// The view's grid for the commands' `grid`, and the modulation it names.
fn grid_of(grid: api::XyGrid) -> (XyGrid, Option<XyModulation>) {
    match grid {
        api::XyGrid::None | api::XyGrid::Unknown(_) => (XyGrid::None, None),
        api::XyGrid::Lines => (XyGrid::Lines, None),
        api::XyGrid::Dots => (XyGrid::Dots, None),
        api::XyGrid::Scope => (XyGrid::Scope, None),
        api::XyGrid::Polar => (XyGrid::Polar, None),
        api::XyGrid::Constellation { modulation } => (XyGrid::Constellation, Some(modulation_of(modulation))),
    }
}

/// The view's modulation for the commands' `modulation`.
fn modulation_of(modulation: api::XyModulation) -> XyModulation {
    match modulation {
        api::XyModulation::Bpsk => XyModulation::Bpsk,
        api::XyModulation::Qpsk => XyModulation::Qpsk,
        api::XyModulation::Psk8 => XyModulation::Psk8,
        api::XyModulation::Qam16 => XyModulation::Qam16,
        api::XyModulation::Qam64 => XyModulation::Qam64,
        api::XyModulation::Qam256 => XyModulation::Qam256,
        api::XyModulation::Unknown(_) => XyModulation::default(),
    }
}

/// A [Look] as a layout saves it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Whether the path draws as light on a CRT's phosphor.
    phosphor: bool,
    /// The time in which that light falls to a tenth; none keeps it for ever.
    #[serde(rename = "persistence_ns")]
    persistence: Option<Nanos<u64>>,
    /// The tube, unless the path is in its own colour.
    #[serde(deserialize_with = "sw_layouts::readable", skip_serializing_if = "Option::is_none")]
    tube: Option<String>,
    /// The grid, unless it is as at first.
    #[serde(deserialize_with = "sw_layouts::readable", skip_serializing_if = "Option::is_none")]
    grid: Option<SavedGrid>,
}

/// An [XyGridLook] as a layout saves it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct SavedGrid {
    kind: String,
    /// In percent.
    strength: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modulation: Option<String>,
    /// The world x of a constellation's outermost points; none fits them to the path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<f64>,
}

impl From<Look> for Saved {
    fn from(Look(look): Look) -> Self {
        let tube = Some(look.tube).filter(|tube| *tube != XyTube::Own);
        let grid = Some(look.grid).filter(|grid| *grid != XyGridLook::default());
        Self {
            phosphor: look.style.known() == XyStyle::Phosphor,
            persistence: look.persistence,
            tube: tube.and_then(|tube| id_of(&TUBES, &tube)),
            grid: grid.and_then(|grid| {
                Some(SavedGrid {
                    kind: id_of(&GRIDS, &grid.kind)?,
                    strength: grid.strength,
                    modulation: id_of(&MODULATIONS, &grid.modulation),
                    level: grid.level,
                })
            }),
        }
    }
}

impl From<Saved> for Look {
    fn from(saved: Saved) -> Self {
        let grid = saved.grid.map_or_else(XyGridLook::default, |grid| XyGridLook {
            kind: by_id(&GRIDS, Some(&grid.kind)),
            strength: grid.strength.min(FULL),
            modulation: by_id(&MODULATIONS, grid.modulation.as_deref()),
            level: grid.level.filter(|level| level.is_finite() && *level > 0.0),
        });
        Self(XyLook {
            style: if saved.phosphor { XyStyle::Phosphor } else { XyStyle::Lines },
            persistence: saved.persistence,
            tube: by_id(&TUBES, saved.tube.as_deref()),
            grid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::Percent;

    /// `look` saved and read again.
    fn again(look: Look) -> Look {
        serde_json::from_value(serde_json::to_value(look).expect("saved")).expect("read")
    }

    #[test]
    fn every_tube_and_every_grid_comes_back_as_saved() {
        for tube in XyTube::ALL {
            let look = Look(XyLook::default().with_tube(tube));
            assert_eq!(again(look), look, "{}", tube.name());
        }
        for kind in XyGrid::ALL {
            for modulation in XyModulation::ALL {
                let grid = XyGridLook { kind, strength: 35, modulation, level: Some(0.7) };
                let look = Look(XyLook { grid, ..XyLook::default() });
                assert_eq!(again(look), look, "{} of {}", kind.name(), modulation.name());
            }
        }
    }

    #[test]
    fn a_view_saved_before_the_tubes_opens_as_it_was() {
        let before = serde_json::json!({"phosphor": true, "persistence_ns": null});
        let look: Look = serde_json::from_value(before.clone()).expect("read");
        assert_eq!(look, Look::FOR_EVER);
        assert_eq!(serde_json::to_value(look).expect("saved"), before, "and is saved as it was");
    }

    #[test]
    fn a_tube_or_a_grid_of_a_later_version_reads_as_the_default() {
        let later = serde_json::json!({
            "phosphor": true,
            "persistence_ns": 1_000_000,
            "tube": "p43",
            "grid": {"kind": "smith", "strength": 80, "modulation": "qam1024"},
        });
        let XyLook { style, persistence, tube, grid } = serde_json::from_value::<Look>(later).expect("read").into();
        assert_eq!((style, persistence, tube), (XyStyle::Phosphor, Some(Nanos::new(1_000_000)), XyTube::Own));
        assert_eq!(grid, XyGridLook { strength: 80, ..XyGridLook::default() });

        let reshaped = serde_json::json!({"phosphor": true, "persistence_ns": null, "tube": {"glass": 3}, "grid": [1]});
        assert_eq!(serde_json::from_value::<Look>(reshaped).expect("read"), Look::FOR_EVER, "in another form too");
    }

    #[test]
    fn a_command_changes_the_tube_or_the_grid_and_leaves_the_other() {
        let tube = |tube| XyWanted { tube: Some(tube), grid: None };
        let grid = |grid| XyWanted { tube: None, grid: Some((grid, Percent::new(20))) };
        let qam = api::XyGrid::Constellation { modulation: api::XyModulation::Qam16 };
        let look = Look::default().with(tube(api::XyTube::P31)).with(grid(qam));
        let XyLook { style, persistence, tube: shown, grid: under } = look.into();
        assert_eq!((style, shown), (XyStyle::Phosphor, XyTube::P31));
        assert_eq!(persistence, XyTube::P31.persistence(), "the tube's own time");
        assert_eq!((under.kind, under.modulation, under.strength), (XyGrid::Constellation, XyModulation::Qam16, 20));

        let lines: XyLook = look.with(tube(api::XyTube::Lines)).into();
        assert_eq!((lines.style, lines.grid), (XyStyle::Lines, under), "the grid stays");
        assert_eq!(look.with(XyWanted::default()), look);
    }
}
