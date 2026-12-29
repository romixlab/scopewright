# sw_step_ui

Steps on the tables of a project in tiles: one step with its tables, its settings and its result in the plot, or a recipe of several.

- `StepView`: a step tried on one table or several, whose columns are proposed for each. Each change runs it on a thread of its own, and the plot shows what went in, what came
  out and what is left.
- `StepPanel` and `StepWidget`: that view in a tile over entries of the project, and its result kept there.
- `RecipeWidget`: the panel of `sw_recipe_ui` in a tile.
- `SeriesWidget`: the panel that runs a recipe on many tables, in a tile.

The view stores nothing. A result is kept by a command of the area `data.recipes`, sent through the gate as the person at the
window. A layout keeps the entries and never the step: a step of a program starts by a person's click alone.

Layer `ui`. It builds on `sw_data_ui`, whose plot it draws in, and on `sw_recipe_ui` and `sw_module_form`.
