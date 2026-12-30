//! The lines of carbon and silicon, and which band of a table is which.
//!
//! A line has a place, a reach to both sides of it, and it may move with the energy of the laser. The publications give the
//! places "about", most of them for green light, so they are taken for 2.41 eV (514.5 nm), and the reach holds the rest.

use crate::laser::energy;
use crate::sources::{FERRARI_2013, ITOH_2020, JORIO_2003, POCSIK_1998};

/// The energy of the laser for which the places are given, in eV.
const ENERGY: f64 = 2.41;
/// The energies between which a band is looked for where nobody says the laser, in eV: 785 nm to 458 nm.
const ENERGIES: [f64; 2] = [1.58, 2.71];
/// The places of the breathing mode of tubes from 0.6 nm (Bachilo 2002) to 3 nm (Souza Filho 2002).
const BREATHING: [f64; 2] = [83.0, 373.0];
/// The weak line of silicon among them, and how far from it a band can be that line.
const SILICON_WEAK: [f64; 2] = [303.0, 5.0];
/// The places of the lower G band of tubes thicker than 1 nm: down to 1591 - 79.5 (Jorio 2003).
const LOWER_G: [f64; 2] = [1511.0, 1565.0];

/// A line that a band can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Line {
    Breathing,
    SiliconWeak,
    Silicon,
    D,
    LowerG,
    G,
    DPrime,
    DPlusDSecond,
    TwoD,
    DPlusDPrime,
    TwoDPrime,
}

/// What is known of a line.
struct About {
    line: Line,
    /// Its name in the column of names.
    name: &'static str,
    what: &'static str,
    source: &'static str,
}

/// Every line once.
const ABOUT: [About; 11] = [
    About {
        line: Line::Breathing,
        name: "RBM",
        what: "the breathing mode of a nanotube",
        source: JORIO_2003,
    },
    About {
        line: Line::SiliconWeak,
        name: "Si 303",
        what: "the weak line of a silicon substrate",
        source: JORIO_2003,
    },
    About {
        line: Line::Silicon,
        name: "Si",
        what: "the line of silicon",
        source: ITOH_2020,
    },
    About {
        line: Line::D,
        name: "D",
        what: "the band of sp2 carbon that needs a defect or an edge. It moves with the laser",
        source: POCSIK_1998,
    },
    About {
        line: Line::LowerG,
        name: "G-",
        what: "the lower G band of nanotubes",
        source: JORIO_2003,
    },
    About {
        line: Line::G,
        name: "G",
        what: "the band of all sp2 carbon",
        source: FERRARI_2013,
    },
    About {
        line: Line::DPrime,
        name: "D'",
        what: "a band of sp2 carbon that needs a defect",
        source: FERRARI_2013,
    },
    About {
        line: Line::DPlusDSecond,
        name: "D+D''",
        what: "a band of two phonons of sp2 carbon, which needs no defect",
        source: FERRARI_2013,
    },
    About {
        line: Line::TwoD,
        name: "2D",
        what: "the overtone of D, which needs no defect. It moves with the laser",
        source: FERRARI_2013,
    },
    About {
        line: Line::DPlusDPrime,
        name: "D+D'",
        what: "a band of two phonons of sp2 carbon that needs a defect",
        source: FERRARI_2013,
    },
    About {
        line: Line::TwoDPrime,
        name: "2D'",
        what: "the overtone of D', which needs no defect",
        source: FERRARI_2013,
    },
];

impl Line {
    fn about(self) -> &'static About {
        ABOUT.iter().find(|about| about.line == self).expect("the list has every line")
    }

    /// Its name in the column of names.
    pub(crate) fn name(self) -> &'static str {
        self.about().name
    }

    /// What it is, and who says so.
    fn what(self) -> String {
        let About { what, source, .. } = self.about();
        format!("{what} ({source})")
    }
}

/// A line that is one band of a spectrum at most.
struct Single {
    line: Line,
    /// Its place in 1/cm.
    place: f64,
    /// How far below and above it a band can be this line.
    reach: [f64; 2],
    /// How it moves with the laser.
    moves: Option<Moves>,
}

/// How a line moves with the energy of the laser.
struct Moves {
    /// By so many 1/cm for each eV.
    slope: f64,
    /// Between these energies in eV.
    energies: [f64; 2],
}

const fn fixed(line: Line, place: f64, reach: [f64; 2]) -> Single {
    Single { line, place, reach, moves: None }
}

const fn moving(line: Line, place: f64, reach: [f64; 2], slope: f64, energies: [f64; 2]) -> Single {
    Single { line, place, reach, moves: Some(Moves { slope, energies }) }
}

/// The energies for which 2D and D+D'' are looked for: those of visible lasers and 785 nm. The source gives the slope without a
/// range, so it is not used far from there.
const SECOND_ORDER: [f64; 2] = [1.55, 2.75];
/// Those of D: 1.16 to 4.3 eV (Pócsik 1998).
const FIRST_ORDER: [f64; 2] = [1.16, 4.3];

/// The lines, no two of which are at one place.
const SINGLES: [Single; 8] = [
    fixed(Line::Silicon, 520.7, [10.0, 10.0]),
    moving(Line::D, 1350.0, [25.0, 25.0], 50.0, FIRST_ORDER),
    fixed(Line::G, 1580.0, [15.0, 25.0]),
    fixed(Line::DPrime, 1620.0, [15.0, 20.0]),
    moving(Line::DPlusDSecond, 2450.0, [30.0, 30.0], -20.0, SECOND_ORDER),
    moving(Line::TwoD, 2700.0, [50.0, 50.0], 100.0, SECOND_ORDER),
    fixed(Line::DPlusDPrime, 2950.0, [60.0, 60.0]),
    fixed(Line::TwoDPrime, 3250.0, [30.0, 30.0]),
];

/// Where a line is looked for.
struct Window {
    line: Line,
    place: f64,
    from: f64,
    to: f64,
}

impl Single {
    /// Where it is looked for with a laser of this energy, or with any visible one where nobody says it. None where the
    /// slope is not known to hold.
    fn window(&self, laser: Option<f64>) -> Option<Window> {
        let at = |energy: f64| self.place + self.moves.as_ref().map_or(0.0, |moves| moves.slope * (energy - ENERGY));
        let energies = match (&self.moves, laser) {
            (None, _) => [ENERGY; 2],
            (Some(moves), Some(energy)) if energy < moves.energies[0] || energy > moves.energies[1] => return None,
            (Some(_), Some(energy)) => [energy; 2],
            (Some(_), None) => ENERGIES,
        };
        let ends = energies.map(at);
        Some(Window {
            line: self.line,
            place: laser.map_or(self.place, at),
            from: ends[0].min(ends[1]) - self.reach[0],
            to: ends[0].max(ends[1]) + self.reach[1],
        })
    }
}

impl Window {
    /// Whether a band at `place` can be this line. The end belongs to the next one.
    fn holds(&self, place: f64) -> bool {
        self.from <= place && place < self.to
    }
}

/// What a band is.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Named {
    /// None for one that nothing fits.
    pub(crate) line: Option<Line>,
    /// Why it has this name, or none.
    pub(crate) why: Option<String>,
    /// What else it can be.
    pub(crate) also: Option<String>,
}

/// What the bands of a table are.
pub(crate) struct Names {
    /// In the order of the rows.
    pub(crate) bands: Vec<Named>,
    /// The lines that are not looked for, as nothing says where they are with this laser.
    pub(crate) unknown: Vec<&'static str>,
    /// A band lies below G, where nanotubes have the lower part of G and amorphous carbon its own.
    pub(crate) has_lower_g: bool,
}

impl Names {
    /// Names the bands at `places` in 1/cm, for a laser of this wavelength in nm where it is known. `heights` are theirs, none
    /// where they are not known. `has_tubes`: the sample is known to hold nanotubes.
    pub(crate) fn of(places: &[Option<f64>], heights: &[Option<f64>], wavelength: Option<f64>, has_tubes: bool) -> Self {
        let laser = wavelength.map(energy);
        let mut bands = vec![Named::default(); places.len()];
        let mut unknown = Vec::new();
        for single in &SINGLES {
            match single.window(laser) {
                Some(window) => window.take(places, heights, &mut bands),
                None => unknown.push(single.line.name()),
            }
        }
        let has = |bands: &[Named], line: Line| bands.iter().any(|band| band.line == Some(line));
        let can_be_tubes = has_tubes || has(&bands, Line::G);
        let has_silicon = has(&bands, Line::Silicon);
        for (band, place) in bands.iter_mut().zip(places) {
            if let Some(place) = place {
                band.take_low(*place, can_be_tubes, has_silicon);
            }
        }
        let has_breathing = has_tubes || has(&bands, Line::Breathing);
        let g = bands.iter().position(|band| band.line == Some(Line::G));
        let g = g.and_then(|row| places.get(row).copied().flatten()).unwrap_or(LOWER_G[1]);
        let mut has_lower_g = false;
        for (band, place) in bands.iter_mut().zip(places) {
            if band.line.is_none() && place.is_some_and(|place| (LOWER_G[0]..g).contains(&place)) {
                band.take_lower_g(has_breathing);
                has_lower_g = true;
            }
        }
        Self { bands, unknown, has_lower_g }
    }

    /// The row of the band that is `line`.
    pub(crate) fn row(&self, line: Line) -> Option<usize> {
        self.bands.iter().position(|band| band.line == Some(line))
    }
}

impl Window {
    /// Gives the name to the one band that has it, and tells the others that they can be it too.
    fn take(&self, places: &[Option<f64>], heights: &[Option<f64>], bands: &mut [Named]) {
        let can: Vec<(usize, f64)> = places
            .iter()
            .enumerate()
            .filter_map(|(row, place)| Some((row, place.filter(|place| self.holds(*place))?)))
            .collect();
        let (taken, why_not) = match self.line {
            Line::G => main_band(&can, heights),
            _ => (nearest(&can, self.place), format!("another band is nearer to {:.0} 1/cm", self.place)),
        };
        for (row, _) in can {
            let Some(band) = bands.get_mut(row) else { continue };
            if Some(row) == taken {
                *band = Named {
                    line: Some(self.line),
                    why: Some(self.why()),
                    also: Some(also(self.line).to_owned()),
                };
            } else {
                band.also = Some(format!("{}, but {why_not}.", self.line.name()));
            }
        }
    }

    fn why(&self) -> String {
        format!("Between {:.0} and {:.0} 1/cm: {}.", self.from, self.to, self.line.what())
    }
}

/// The row of the band of `can` that is nearest to `place`.
fn nearest(can: &[(usize, f64)], place: f64) -> Option<usize> {
    let off = |at: f64| (at - place).abs();
    can.iter().min_by(|(_, a), (_, b)| off(*a).total_cmp(&off(*b))).map(|(row, _)| *row)
}

/// The row of the main one of the bands at G, and why another is not it. The G band of tubes has a lower part at its side, which
/// can lie nearer to 1580 1/cm than the main one: so the highest is G, and the upper one where a height is not known.
fn main_band(can: &[(usize, f64)], heights: &[Option<f64>]) -> (Option<usize>, String) {
    let by_height: Option<Vec<(usize, f64)>> = can.iter().map(|(row, _)| Some((*row, heights.get(*row).copied().flatten()?))).collect();
    let (ranked, why_not) = by_height.map_or_else(
        || (can.to_vec(), "another band there lies above it"),
        |heights| (heights, "another band there is higher"),
    );
    let main = ranked.iter().max_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(row, _)| *row);
    (main, why_not.to_owned())
}

/// What a band with the name of `line` can be as well.
const fn also(line: Line) -> &'static str {
    match line {
        Line::Silicon => "A band of another material: silicon is likely where the band is narrow and the sample lies on it.",
        Line::G => "D' where the two are not apart, or in tubes the upper of two G bands.",
        Line::DPrime => "G, which small crystallites and doping move up.",
        Line::D => "A band of another material, where no G band is with it.",
        _ => "A band of another material: the place alone names it.",
    }
}

impl Named {
    /// Names a band at the low end, where tubes breathe and silicon has a weak line.
    fn take_low(&mut self, place: f64, can_be_tubes: bool, has_silicon: bool) {
        if !(BREATHING[0]..=BREATHING[1]).contains(&place) {
            return;
        }
        let is_weak = (place - SILICON_WEAK[0]).abs() <= SILICON_WEAK[1];
        let line = match (is_weak && has_silicon, can_be_tubes) {
            (true, _) => Line::SiliconWeak,
            (false, true) => Line::Breathing,
            (false, false) => {
                self.also = Some("RBM, if the sample holds nanotubes: no G band is in the table, and the setting does not say it.".into());
                return;
            }
        };
        let why = match line {
            Line::SiliconWeak => format!("Near {:.0} 1/cm, with the line of silicon in the table: {}.", SILICON_WEAK[0], line.what()),
            _ => format!(
                "Between {:.0} and {:.0} 1/cm, in a sample that can hold tubes: {}.",
                BREATHING[0],
                BREATHING[1],
                line.what()
            ),
        };
        let also = match line {
            Line::SiliconWeak => "RBM of a tube of 0.8 nm.",
            _ if is_weak => "The weak line of a silicon substrate at 303 1/cm.",
            _ => "A line of the substrate or of another material. Only a sample with nanotubes has an RBM.",
        };
        *self = Self { line: Some(line), why: Some(why), also: Some(also.into()) };
    }

    /// Names a band below G: the lower G band where tubes breathe, else none.
    fn take_lower_g(&mut self, has_breathing: bool) {
        if has_breathing {
            let why = format!(
                "Between {:.0} 1/cm and the G band, in a sample with nanotubes: {}.",
                LOWER_G[0],
                Line::LowerG.what()
            );
            let also = "The G band of amorphous carbon, which can lie as low.";
            *self = Self {
                line: Some(Line::LowerG),
                why: Some(why),
                also: Some(also.into()),
            };
        } else {
            self.also = Some("G-, if the sample holds nanotubes, or the G band of amorphous carbon.".into());
        }
    }
}

#[cfg(test)]
#[expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]
mod tests {
    use super::{Line, Names};

    fn lines(places: &[f64], wavelength: Option<f64>) -> Vec<&'static str> {
        let places: Vec<Option<f64>> = places.iter().copied().map(Some).collect();
        let names = Names::of(&places, &[], wavelength, false);
        names.bands.iter().map(|band| band.line.map_or("", Line::name)).collect()
    }

    #[test]
    fn every_line_is_described() {
        for single in &super::SINGLES {
            assert!(!single.line.name().is_empty());
        }
        for line in [Line::Breathing, Line::SiliconWeak, Line::LowerG] {
            assert!(!line.what().is_empty());
        }
    }

    #[test]
    fn the_bands_of_carbon_are_named_for_a_green_laser() {
        let places = [1350.0, 1582.0, 1620.0, 2450.0, 2700.0, 2950.0, 3250.0, 800.0];
        assert_eq!(lines(&places, Some(514.5)), ["D", "G", "D'", "D+D''", "2D", "D+D'", "2D'", ""]);
        assert_eq!(lines(&places, None), ["D", "G", "D'", "D+D''", "2D", "D+D'", "2D'", ""]);
    }

    /// 785 nm is 1.58 eV: D lies 42 lower and 2D 83 lower than with 514.5 nm.
    #[test]
    fn d_and_2d_move_with_the_laser() {
        assert_eq!(lines(&[1308.0, 1580.0, 2617.0], Some(785.0)), ["D", "G", "2D"]);
        assert_eq!(lines(&[1308.0, 1580.0, 2617.0], Some(488.0)), ["", "G", ""]);
        assert_eq!(lines(&[1308.0, 1580.0, 2617.0], None), ["D", "G", "2D"]);
    }

    #[test]
    fn a_line_is_not_named_for_a_laser_far_from_the_visible_ones() {
        let names = Names::of(&[Some(1580.0), Some(2583.0)], &[], Some(1064.0), false);
        assert_eq!(names.unknown, ["D+D''", "2D"]);
        assert_eq!(names.bands[1].line, None);
    }

    #[test]
    fn of_two_bands_at_one_line_the_nearer_has_the_name() {
        let names = Names::of(&[Some(1335.0), None, Some(1352.0)], &[], Some(514.5), false);
        assert_eq!((names.row(Line::D), names.bands[0].line), (Some(2), None));
        assert!(names.bands[0].also.as_ref().is_some_and(|also| also.starts_with("D, but another band is nearer")));
        assert_eq!(names.bands[1].why, None);
    }

    /// The shoulder at 1570 lies nearer to 1580 than the main band of tubes at 1592.
    #[test]
    fn the_highest_band_at_g_is_g_and_the_one_below_it_g_minus() {
        let named = |places: [f64; 2], heights: &[Option<f64>], has_tubes| {
            let names = Names::of(&places.map(Some), heights, None, has_tubes);
            (names.row(Line::G), names.row(Line::LowerG))
        };
        let high_above = [Some(1500.0), Some(2500.0)];
        assert_eq!(named([1570.0, 1592.0], &high_above, true), (Some(1), Some(0)));
        assert_eq!(named([1570.0, 1592.0], &high_above, false), (Some(1), None));
        assert_eq!(named([1570.0, 1592.0], &[], true), (Some(1), Some(0)));
        let small_above = [Some(2500.0), Some(5.0)];
        assert_eq!(named([1580.0, 1603.0], &small_above, true), (Some(0), None));
    }

    #[test]
    fn a_tube_breathes_only_where_there_is_carbon() {
        assert_eq!(lines(&[160.0], None), [""]);
        assert_eq!(lines(&[160.0, 190.0, 1590.0, 1550.0], None), ["RBM", "RBM", "G", "G-"]);
        assert_eq!(lines(&[1590.0, 1550.0], None), ["G", ""]);
        let told = Names::of(&[Some(160.0)], &[], None, true);
        assert_eq!(told.bands[0].line, Some(Line::Breathing));
    }

    #[test]
    fn the_weak_line_of_silicon_is_no_tube() {
        assert_eq!(lines(&[303.0, 520.5, 1590.0], None), ["Si 303", "Si", "G"]);
        assert_eq!(lines(&[303.0, 1590.0], None), ["RBM", "G"]);
    }
}
