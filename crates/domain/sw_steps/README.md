# sw_steps

The steps on curves that come with the app, each behind the step contract. A curve is two columns of a table: an axis across, such as a wavenumber, and the values over it.

`built_in` gives the module `tech.vhrd.scopewright-steps`. The mathematics is in `eventfull_curve`, and for bursts in `sw_burst_maths`. This crate gives each step its settings with units and ranges, says when the step misleads, and tells what it found and whether it converged.

| Step | What it does | What comes out |
|---|---|---|
| `spikes` | Replaces rows far above their neighbours by a straight line | The clean values, the spikes, and a mark with the height of each |
| `combine` | Makes one curve out of 3 to 64 repeated scans, from files or from columns of one | The curve with an error at each point, the noise and level of each scan, and a mark for each value left out |
| `baseline` | Takes away a smooth curve under the bands, by one of four methods | The values without the baseline, and the baseline |
| `smooth` | Lays a polynomial through a moving window, or gives its derivative | The smooth values or the derivative, and what was smoothed away |
| `ripple` | Finds a wave of one period and takes it away | The values without the ripple, the ripple, its period and amplitude |
| `normalise` | Divides by the greatest value, a height, or an area | The divided values, and the number they were divided by |
| `cut` | Keeps one drawn region | A table with the rows of the region |
| `resample` | Reads the curve at even places or at those of another curve | A table with the new rows, and what was lost between them |
| `find` | Lists the bands that stand out of the noise | Bands with place, height, width, and an estimated area |
| `fit` | Fits bands and a baseline together | The fitted curves, the rest, and bands with errors, areas, and ratios to one of them |
| `fit`, with "Bands table" on | The same | A table with a row for each band as well: place, width, height, and area with errors, and how height and area correlate with those of the reference band |
| `decay` | Fits an exponential, or two, to the envelope of each burst after its peak. A second table gives the starts and ends | A table with a row for each burst: length, peak, energy, decay time with its error, ring frequency, quality of the fit, spacing, and why one has no decay |
| `groups` | Puts bursts that are alike into groups, by chosen sizes or by shape | The group of each burst and its distance to it, both empty for a burst in none |
| `known` | Asks for one band of a known place and width | Its height with an error, or the greatest height that can hide there |

## What holds for every step

- The axis may rise or fall. The rows that come out run in the order of the table.
- A missing cell stays missing in the values that come out. A baseline or a fitted curve runs on across it.
- The unit of each result follows from the units of the two columns. An area has their product, and a derivative their quotient.
- A setting that cannot be used is refused with the name of its field.
- A step that found nothing says so in a note, or refuses with a reason where nothing can come out.
- A long step works in short turns, so it can be stopped. Its progress is held against the most rounds there can be: a step that converges early ends far below 100 %.

## When a width misleads

A stiff baseline bends over a width that is set in the unit of the axis. A wave of that length is followed by half. With the width counted in rows, the stiffness is `(rows / 2π)⁴`.

| A band | What happens | Who warns |
|---|---|---|
| wider than half of the baseline's width | a part of it goes with the baseline | `baseline`, after a search of the curve |
| wider than half of the region of the fit | it can stand in for the baseline | `fit` |
| narrower than 3 rows | a spike looks the same | `fit` |

## Limits of the fit

A fit starts from drawn bands, or from those that the search of `find` gives. Only drawn bands get a curve each, because the columns of a result are fixed before the first row is read. The parameters of different bands are independent of each other.

## Place in the workspace

The crate is in the layer `domain`. It opens nothing and starts no thread. `sw_data::steps::run` runs a step on a table.
