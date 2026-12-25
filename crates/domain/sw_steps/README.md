# sw_steps

The steps on curves that come with the app: spikes, baseline, smoothing, ripple, scale, range, spacing and a fit of bands, each behind the step contract.

`built_in` gives the module `tech.vhrd.scopewright-steps`. The mathematics is `eventfull_curve`; this crate gives each step its settings with units and ranges, says when it misleads, and tells whether it converged.

Layer `domain`. It opens nothing and starts no thread. `sw_data::steps::run` runs a step on a table.
