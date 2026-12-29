# sw_recipe_ui

The panel of a recipe: its steps in order, each on or off with its settings and findings, and the menu of the steps in use.

- `RecipePanel`: the steps of a recipe, dragged, switched and set, then tried or run on a table of the project.
- `DrawnSettings`, `DrawnStep` and `drawn_of`: the settings of a step that a person draws. The caller of `RecipePanel` gives what
  draws them, as the plot of a table is in a crate above this one.
- `SeriesPanel`: a recipe run on many tables of the project, and the bands that the summary of them has.
- `steps_ui`, `module_ui` and `StepName`: the steps of every module in use as a menu.
- `RecipeWork`, `Refusal` and `kept_at`: a try or a run that was asked for, how it is stopped, and where its result lies.
- `TableMenu` and `add_table`: the tables of the project in a menu, to take one into a step.
- `Target` and `TargetWords`: the name a result gets.
- `measured`, `said`, `field_title` and `listed`: numbers with their errors, words of a module, long lists.

A try and a run are commands of the area `data.recipes`, sent through the gate as the person at the window. `sw_step_ui`
puts the panel in a tile and shares the menu and the words with its view of a single step.

Layer `ui`. It builds on `sw_panels`, `sw_module_form`, `sw_modules`, `sw_recipes` and `sw_api`.
