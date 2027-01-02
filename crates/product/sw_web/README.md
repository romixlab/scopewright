# sw_web

The entry of the web build (PLAT-6): starts Scopewright in a browser page. `just web` makes one JavaScript module of it,
`scopewright.js`, with its WebAssembly beside it. The module's default export, called without arguments, starts the app
over the whole page.

The app opens on the device the page is about:

| Page | Device |
|---|---|
| any, with `?device=ws://HOST/ww` | the one named |
| a device's own page | `ws://<host of the page>/ww` |
| the app's own site (`<meta name="scopewright" content="site">`) | none |

`?renderer=webgpu` or `?renderer=webgl` says which of wgpu's two web backends the page tries first; without it WebGPU
runs where the page offers it. One that does not start leaves the other. `?demo` opens the demo.
The start page of the app's own site is at `/run/`. `?project=` opens a project file of the page's own server, and `#scopewright:place?…` shows a place in a recording
(PLAT-86). An address of another server is refused.

Layer `product`.
