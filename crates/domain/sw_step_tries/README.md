# sw_step_tries

A step tried on a table given with a call: what is there to try, the checks of what was given, the run and its answer.

Layer `domain`. The commands `data.steps` (`sw_data_api`) call it. It has no session and no job: whoever calls `Work::run`
does so on a thread, says when to stop and hears how far it is. What a module says is cleaned before anyone reads it.
