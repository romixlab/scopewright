# sw_recipes

Recipes of steps on tables: kept at a path, checked, run as a chain on a table in memory, and what their results say of how they came to be.

A recipe also runs on many tables, each by itself. That gives one table with a row for each: its bands and figures with their
errors, the ratios to one band with the errors a fit of both gives, how many places its steps marked, and what failed or is in doubt.

Layer `domain`. The commands `data.recipes` (`sw_data_api`) call it. It has no session and no job: whoever calls a run does
so on a thread, says when to stop and hears how far it is. The table a recipe runs on is only read.
