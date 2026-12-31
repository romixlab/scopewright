# sw_raman

Steps for Raman spectra as a module program: what the bands of a fit are, and what follows from them.

The app has steps for any curve, and knows nothing of Raman spectra. This program adds that knowledge. It speaks the step contract over its standard input and output, opens no file and no network connection, and is not linked into the app.

| Step | What it takes | What it gives |
|---|---|---|
| `convert` | An axis in nm or in 1/cm | Raman shifts from wavelengths, or wavelengths from shifts |
| `silicon` | The places of bands | The line of silicon, and how far the axis is off by it |
| `axis` | A Raman axis | The axis without a known offset. It is off until you set the offset |
| `names` | The places of bands | A name for each band it knows, why it has it, and what else it can be |
| `ratio` | Places, heights, and areas of bands | D/G by height and by area with errors, and the size of crystallites |
| `tubes` | The places of bands | The diameter of a nanotube for each radial breathing mode (RBM) |

## From a spectrum to a result

1. Take the baseline away and fit the bands with the app's own step "Fit bands". Turn on "Bands table" in its settings.
2. Choose a step of this module. It takes the table of bands, a row for each band. The columns are found by their names: `Place`, `Height`, `Area`, and those of their errors and correlations.
3. In a recipe, the table of bands goes on in the place of the curve, so the steps can follow the fit in one recipe.

An axis in nm goes through `convert` before the fit, because the widths of bands are not turned.

## Where the laser comes from

D and 2D move with the laser, and the size of crystallites follows its fourth power. The wavelength is taken from the conditions of the table (`Laser = 532 nm`), else from the setting. Where neither says it, a result that needs it is left out with the reason. The module never guesses it.

## Formulas, their ranges, and their sources

Outside its range a formula gives no number. The cell is missing, and a note says why. In the formulas d is the diameter in nm, ω the place of the RBM in 1/cm, λ the wavelength of the laser in nm, and A(D)/A(G) the ratio of the areas.

| What | Formula | Range | Source |
|---|---|---|---|
| Size of crystallites in nm | 2.4 × 10⁻¹⁰ λ⁴ / (A(D)/A(G)) | Graphite, 457.9 to 647 nm, 20 to 490 nm | Cançado et al. 2006, [doi:10.1063/1.2196057](https://doi.org/10.1063/1.2196057) |
| RBM, tubes in surroundings | ω = 227/d · √(1 + 0.05786 d²) | 1.2 to 3 nm | Araujo et al. 2008, [doi:10.1103/PhysRevB.77.241403](https://doi.org/10.1103/PhysRevB.77.241403) |
| RBM, tubes that nothing touches | ω = 227/d | 1 to 4 nm | The same |
| RBM, single tubes on oxidised silicon | ω = 248/d | 0.9 to 3 nm | Souza Filho et al. 2002, [doi:10.1103/PhysRevB.65.085417](https://doi.org/10.1103/PhysRevB.65.085417) |
| RBM, single tubes in a surfactant | ω = 223.5/d + 12.5 | 0.62 to 1.31 nm | Bachilo et al. 2002, [doi:10.1126/science.1078727](https://doi.org/10.1126/science.1078727) |
| RBM, bundles | ω = 234/d + 10 | 1.3 to 1.7 nm | Jorio et al. 2003, [doi:10.1088/1367-2630/5/1/139](https://doi.org/10.1088/1367-2630/5/1/139) |
| Raman shift | 1/λ(laser) − 1/λ | | Its definition |

The names go by the place of a band:

| Name | Place in 1/cm at 514.5 nm | How it moves with the laser | Source |
|---|---|---|---|
| D | 1350 ± 25 | 50 1/cm for each eV | Pócsik et al. 1998, [doi:10.1016/S0022-3093(98)00349-4](https://doi.org/10.1016/S0022-3093%2898%2900349-4) |
| G | 1565 to 1605 | | Ferrari and Basko 2013, [doi:10.1038/nnano.2013.46](https://doi.org/10.1038/nnano.2013.46) |
| D' | 1605 to 1640 | | The same |
| D+D'' | 2450 ± 30 | −20 1/cm for each eV | The same |
| 2D | 2700 ± 50 | 100 1/cm for each eV | The same |
| D+D' | 2950 ± 60 | | The same |
| 2D' | 3250 ± 30 | | The same |
| RBM | 83 to 373, with a G band or where the sample is known to hold nanotubes | | Jorio et al. 2003 |
| G- | 1511 up to the G band, with an RBM or where the sample is known to hold nanotubes | | The same |
| Si 303 | 303 ± 5, with the line of silicon | | The same |
| Si | 520.7 ± 10 | | Itoh and Shirono 2020, [doi:10.1002/jrs.6003](https://doi.org/10.1002/jrs.6003) |

The sources give the places as approximate values. The widths of the ranges are a choice of this module. Of two bands at one place, the nearer one gets the name. At G it is the highest one, or the upper one where the heights are not known.

## What the results assume

- The size of crystallites is for graphite. A table with an RBM, or with a band just below G, gets none.
- The error of a ratio is exact to first order where the fit says how D and G go together. Elsewhere it is the greatest it can be.
- The error of a size or a diameter comes from the fit alone. The formula has an error of its own, which is not in it.
- The published relations for the RBM differ by more than the error of a place. The step tells the spread for the first tube of a table.
- The customary place of the silicon line, 520.7 1/cm, is a setting. Itoh and Shirono measured 520.45 ± 0.28 1/cm at a coverage factor of 2.
- `convert` takes wavelengths as those in vacuum. With wavelengths in air, a shift comes out about 0.03 % too large.

## How the module gets into the app

The app looks for modules in the folder `modules` beside its own program and in `~/Scopewright/modules`; programs named
`scopewright-NAME` on PATH count too. Each module in `modules` lies in a folder of its own: the program, and beside it a file that describes it, the program's name with `.shape` at the end.

On Linux and macOS, run this in the repository:

```sh
just raman-module
```

It builds the program, copies it to `~/Scopewright/modules/raman`, and lets it write its description. Give another folder of modules as an argument. On any system, the same by hand is a copy of the program and one run of it with `--shape`.

The app starts no program by itself. Open the settings of the app, find "Raman spectra" among the modules, and allow it to work on tables. After a new build the app asks again, because the file has changed. A copy that is signed by Scopewright needs no such answer; the README of `sw_programs` says how a module program is signed. The recipe above removes the signature of an earlier copy, because it does not fit the new one.

## Place in the workspace

The crate is in the layer `product`. Nothing depends on it. Its tests run the steps on made spectra and check the program against the step contract.
