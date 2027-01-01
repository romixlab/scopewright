# sw_step_ui

Steps on the tables of a project in tiles: one step with its tables, its settings and its result in the plot, or a recipe of several.

- `StepView`: a step tried on one table or several, whose columns are proposed for each. Each change runs it on a thread of its own, and the plot shows what went in, what came
  out and what is left.
- `StepPanel` and `StepWidget`: that view in a tile over entries of the project, and its result kept there.
- `RecipeWidget` and `recipe_panel`: the panel of `sw_recipe_ui` in a tile, with the plot in which a step has its bands, regions and
  places drawn. It shows what the steps before made, which run while it is open.
- `SeriesWidget`: the panel that runs a recipe on many tables, in a tile.

The view stores nothing. A result is kept by a command of the area `data.recipes`, sent through the gate as the person at the
window. A layout keeps the entries and never the step: a step of a program starts by a person's click alone.

Layer `ui`. It draws in the plot of `sw_plot_ui`, and builds on `sw_data_ui`, `sw_recipe_ui` and `sw_module_form`.
