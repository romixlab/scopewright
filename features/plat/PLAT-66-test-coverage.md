---
id: PLAT-66
title: Test coverage
status: done
summary: "`just coverage` runs the nextest suite under cargo-llvm-cov, without the doctests (their coverage needs nightly)."
agents:
  inside: how the coverage of the tests is measured
---

It writes `target/coverage/lcov.info`, the HTML report in `target/coverage/html` and the line coverage per crate as a
Markdown table in `target/coverage/summary.md`, made by eventfull's `eventfull-coverage` from the commit Cargo.lock
pins. CI's coverage job, on pushes to main, on runs started by hand and on pull requests, puts the table in the run's summary and keeps
the lcov file as an artifact. No outside service, no threshold that fails the run (`justfile`,
`.github/workflows/ci.yml`).
