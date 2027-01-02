# sw_web_cli

`sw-web`, the tool behind `just web` and `just web-serve` (PLAT-6).

- `sw-web build` builds `sw_web` for the browser and writes `target/web`: the app under its version, the start page of
  its own site at `/run/`, one small module per device API, and `manifest.json` with each file's size and SHA-256. The files of the
  version have `.br` and `.gz` files beside them. The same commit makes the same bytes. It fails when the app grows over `BROTLI_MAX`.
- `sw-web serve ADDRESS:PORT` serves that folder on one address, for a device's page on the local network. Its root leads to `/run/`.
- `source <(COMPLETE=bash sw-web)` completes its commands; zsh and fish take their own name there.

`API_PATHS` in `src/site.rs` is the one list of the device APIs whose pages load the app.

Layer `product`.
