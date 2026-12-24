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

`?renderer=webgpu` or `?renderer=webgl` forces one of wgpu's two web backends; without it WebGPU runs where the page
offers it, and WebGL2 elsewhere. `?demo` opens the demo.

Layer `product`.
