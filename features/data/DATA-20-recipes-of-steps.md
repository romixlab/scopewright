---
id: DATA-20
title: Recipes of steps
status: wip
summary: Steps on a table in their order, kept in the project, tried and run on one table or many; a result knows its recipe.
code:
  - crates/contracts/sw_data_api/src/recipes.rs
  - crates/contracts/sw_data_api/src/series.rs
  - crates/contracts/sw_items/src/recipe.rs
  - crates/domain/sw_recipes
  - crates/commands/sw_data_commands/src/recipes.rs
  - crates/ui/sw_recipe_ui
  - crates/ui/sw_step_ui/src/recipe.rs
  - crates/ui/sw_step_ui/src/recipe_plot.rs
  - crates/ui/sw_step_ui/src/before.rs
  - crates/ui/sw_step_ui/src/series.rs
  - crates/domain/sw_script_rhai/src/data/recipe.rs
tests:
  - crates/domain/sw_recipes/tests/it
  - crates/tests/sw_commands_tests/tests/it/data_steps/recipes.rs
  - crates/tests/sw_commands_tests/tests/it/data_steps/series.rs
  - crates/ui/sw_recipe_ui/src
  - crates/ui/sw_step_ui/tests/it/recipe_tile.rs
  - crates/ui/sw_step_ui/tests/it/recipe_drawn.rs
  - crates/ui/sw_step_ui/tests/it/series_tile.rs
  - crates/ui/sw_data_ui/tests/it/page.rs
  - crates/domain/sw_script_rhai/tests/it/data.rs
related: [FILE-15, DATA-1, DATA-9, DATA-14, DATA-16, DATA-17, DATA-18, AI-41]
agents:
  area: data
  can: Keep steps as a recipe, try it, run it on one table or many, and sum up the bands.
  reach: [data.recipes.put, data.recipes.run, data.recipes.run_each, layouts.open_widget#data-recipe, layouts.open_widget#data-series, data.recipes.get, data.recipes.try_recipe, data.recipes.made]
  words: [batch, pipeline, series, ratio]
---

- Done: a recipe is an entry under `data/`. A step that is on must be in use with settings that count; one that is off may be of a module that is gone.
- Done: each step runs on what the one before made. A column it replaces keeps its name and place, but an axis that is another quantity by then has its own name; a table with rows of its own takes the place of the table; other tables go beside the result.
- Done: the result is a new table and one step of undo. It names the tables it read, and per step the version, the settings and what it found. The table it ran on never changes.
- Done: a result is stale once a table it read is another or longer, once its recipe does another thing, or once a table it read is stale itself.
- Done: `data.recipes` has `get`, `put`, `try_recipe`, `run`, `tried` and `made`. A recipe with a program on the network counts as outbound.
- Done: a result goes out with its recipe, its settings and its findings with their errors (FILE-15).
- Done: the name offered for a result follows the table it runs on, that of a series the tables that are left. A typed one stays.
- Left: the plot of a result draws the bands found; the file has them as Findings.
- Done: a result that takes the place of an older one replaces the tables beside it from the same run. The question names them, and a yes holds for them as shown.
- Done: a recipe opens in a tile. Its steps move by a drag or by buttons, are on or off, and have their settings as a form. Notes, doubts and what each found stand at the step.
- Done: the tile tries the steps, keeps their result and keeps the recipe. Nothing runs without a click, but the steps before an open plot run for it.
- Done: the bands, regions and places of a step are drawn in the plot of what the step gets: what the steps before it made, or the table. One plot is open at a time.
- Done: a step before that fails is named at the plot. What is drawn stays and is typed in fields, also without a plot.
- Done: a step before that is of a program with the network runs for a plot by a click alone.
- Done: a result whose module or step is gone, or whose program is of another version, says that it cannot be made again. The table and all it says of its steps stay.
- Done: a step takes further tables of the project beside the one on hand, as many as its input holds and 16 at most.
- Left: the columns of a step cannot be chosen in the tile, only be left to the step.
- Done: `data.run_recipe` in a script runs one and gives the paths of its results; a stop of the script stops it.
- Done: `data.recipes.run_each` runs a recipe on up to 256 tables, each by itself, as one job. One that fails stops no other, and a stop keeps those that are done.
- Done: it makes one table with a row for each: the name, the conditions that differ, and place, width, height and area of each band with their errors.
- Done: bands are the same one in all tables by the place asked for, or by lying within a tolerance. A band a table lacks is a missing cell, never 0.
- Done: the heights and areas of the bands over those of one band. Bands of different steps carry both errors over as independent. Bands of one fit have the error that the fit gives, from how their errors correlate. Where a step does not tell that, the ratio has no error, and the column Notes of the row says why, so an exported CSV does too.
- Done: the result of a step keeps how the errors of every two of its bands correlate. A result stored before that opens and counts as unknown.
- Done: each ratio stands once in the summary. The column of the step ("Area of band 2 over band 1") goes where that of the summary ("D over G, area") is of the same two bands, this way round or the other, and has the same numbers. One with another error, or with the only one, stays.
- Done: the figures of a step in the summary call the bands by the names asked for: "Area of G over D". Bands without a name keep their number.
- Done: a limit has a column of its own. What failed or is in doubt stands in the column Notes beside the name, in the words of the step.
- Done: what a step marked, such as the spikes it took out, is one count for each row. Each single one with its height stands in
  the result of its table, and the note of the summary says so.
- Done: a summary opens as points over the names of the tables, never as a line along a condition.
- Done: the results of the tables are kept in a folder, or left out. The summary is stale as any result is, and names what it was made from.
- Done: `data.run_recipe_on_each` in a script does the same and gives what each table came to.
- Done: "Run a recipe on each" on the Data page opens a tile over the tables picked: the recipe, the bands, the tolerance, the band for ratios and the names.
- Done: the tile has one progress and a stop, and lists what became of each table, those that failed first.
- Done: "Open its recipe" at a summary opens that run again with all it was asked for. The record leaves the list of tables out where it is too long.
- Left: a step of one's own as a script, in the same menu.
- Left: a recipe kept on this PC, for every project (DATA-8).
- Left: a table over 64 MiB in memory.
