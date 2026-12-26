# sw_data_jobs

Work on tables run as a job of a session, its answer kept for whoever began it, with a limit for each caller.

Layer `domain`. The commands `data.steps` and `data.recipes` run by it. It reaches a session through the trait
`JobSession`. Who may call, and what may run, is checked before anything here is called.
