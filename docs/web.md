# Running Scopewright in a browser

Scopewright also builds as a web app, which runs in a browser with nothing to install. This page is for whoever puts
that build on a website, on a local server, or behind the start page of a device. It explains what the build
contains, how to serve it, and what a browser allows it to do.

## Building the app

`just web` builds the app and writes the folder `target/web`. The recipe needs only the Rust toolchain: the step that
makes the JavaScript module is a Rust crate with a pinned version.

The folder is complete. You can copy it to any static web server as it is.

| Path | Contents |
|---|---|
| `run/index.html` | The start page of the app's own site, at the address `/run/` |
| `app/VERSION/scopewright.js` | The JavaScript module that starts the app |
| `app/VERSION/scopewright_bg.wasm` | The app itself, as WebAssembly |
| `ui/API-MAJOR.MINOR/scopewright.js` | A one-line module for one device API, which loads the app above |
| `app/VERSION/FILE.br`, `app/VERSION/FILE.gz` | The same file compressed, where that makes it smaller |
| `manifest.json` | The size and SHA-256 hash of every file, and the version of `portwright_api` in the app |

There is one app for all devices. The app learns what a device can do by asking it, so the paths under `ui/` differ
only in name. They exist because the start page of a device asks for the app by the version of its own API. The list
is `API_PATHS` in `crates/product/sw_web_cli/src/site.rs`.

## Trying it on a local network

`just web-serve 10.156.97.2:8000` serves the folder on one address of your PC until you press Ctrl+C. It listens on
that address only. Give the address of the network that the browser and the device share.

The app is at `/run/`. The address `/` belongs to the website, whose pages
[site/README.md](../site/README.md) explains. It has no page in this folder, so this server sends the browser on to
`/run/`, with everything after the `?`.

## What a server must send

Browsers are strict about modules and WebAssembly, more so when the page comes from another server. A server for this
folder must do the following:

- Send `.js` files as `text/javascript`, and `.wasm` files as `application/wasm`.
- Send `Access-Control-Allow-Origin: *` with every file, for `GET` and `HEAD` requests alike. The start page of a
  device comes from the device, so the app is cross-origin for it.
- Keep the two files under `app/VERSION/` next to each other. The module finds the WebAssembly file by its own
  address.
- Lead `/?device=...` to `/run/?device=...`. The start page of a Portwright sends Chromium to the root of the site, with
  the address of the device.

The WebAssembly file is almost the whole download, and several times smaller when compressed. Let the server send
the `.br` or `.gz` file beside it to browsers that accept one, as nginx does with `brotli_static` and `gzip_static`.
The start page and the modules under `ui/` have no compressed files. They are small, and each can then be replaced
in one step. Files under `app/VERSION/` never change once published, so browsers may keep them for a year. The
other files may change with a release, so browsers should check them on each visit.

## Publishing a release

Each release has the folder as an archive, `scopewright-VERSION-web.tar.gz`. `just release-sign VERSION` publishes the
release and then copies the archive's files to https://scopewright.vhrd.tech. `just web-publish VERSION` does the
second part alone. Use it in two cases:

- An upload broke. The command sends only what is missing.
- The site should go back to an older version. Name that version.

Both commands need `rsync` and `ssh`. They ask before they change anything, and with `--dry-run` they only say what
would change. They follow these rules:

1. The release must be signed with a release key. The archive must have the build attestation of the release workflow,
   for the commit that the signed manifest names. Every file must match the manifest of the archive.
2. The files under `app/VERSION/` go first. If the site has another file under one of these names, the command stops.
3. The start page and the modules under `ui/` move last, each in one step. A visitor gets the old version or the
   new one.
4. A module `ui/portwright-X.Y/` moves only if the app holds `portwright_api` X.Y or newer. A Portwright leaves its
   own definitions out of what it tells the app, so an older app could not show it.

The upload key is an ssh key that you keep outside the repository. Set `SCOPEWRIGHT_WEB_KEY` to its path, or name it
for the host in your ssh config. Without a key, the release is still signed and published, and the command says what
is missing. A beta release does not change the site.

The ssh key of the web server must be in your `known_hosts` file before the first upload. Take it from the server
itself. The commands stop at a server with an unknown or a changed key, and never ask whether to trust it.

A move to an older version changes only the addresses which that version has. A newer path under `ui/` stays at the
version it is at, and the commands say so.

## How a device's page starts the app

The start page of a device is small. It imports the module for the version of its API, and calls its default export
without arguments:

```js
const app = await import("https://example.com/ui/portwright-0.13/scopewright.js");
await app.default();
```

The app then covers the page and connects to the device that served it, at `ws://HOST/ww`. It opens a view of
everything the device can do, and the panels it has for that device. The page can set a content
security policy. That policy must allow scripts and connections from the server of the app, WebAssembly
(`'wasm-unsafe-eval'`), and a WebSocket connection to the device itself. No style has to be allowed.

## The address of the page

The app's start page runs only in a tab of its own. Inside another page it says so and loads nothing, because that
page could trick a person into a click that changes a device. A server should also send the header
`Content-Security-Policy: frame-ancestors 'none'`.

The app's start page is at `/run/`, such as https://scopewright.vhrd.tech/run/?demo. It takes these keys in its address:

| Key | Meaning |
|---|---|
| `?device=ws://10.0.0.1/ww` | Connects to the device at that address |
| `?demo` | Opens the demo project |
| `?demo=arm` | Opens the robot demo, on the moment an encoder loses a step |
| `?project=/shared/bench.wwt` | Opens a project file of the server that the page came from |
| `#scopewright:place?...` | Shows a place in a recording, once its project is open |
| `?renderer=webgl` or `?renderer=webgpu` | Draws with that graphics interface |

The app reads all but the first on the page of a device as well, unless that page sends the browser on to another
address first. Without `?renderer`, the app draws with WebGPU where the browser
offers it, and with WebGL2 elsewhere. The bottom bar shows which one draws now, and its tooltip says why. A click there
opens the Drawing page of the app's settings, which sets another default for the browser.
Browsers offer WebGPU only on pages from `https` or `localhost`. A page that a
device serves over plain `http` therefore always uses WebGL2. If the interface you ask for does not start, the app
draws with the other one and says so. If neither starts, the page names the reason for each, and the browsers that work.

### A link to a place

Copy link in the menus of the app makes a link that starts with `scopewright:place?`. Put a `#` and that link at the end
of the address of the start page, and the page shows the place. The page has no access to your files. So the app names the project
that the link needs, and waits until you open its file. A path in the link is not used. The browser sends nothing
after the `#` to a server.

With `?project=` the page reads the project itself. Write its path from the root, such as `/shared/bench.wwt`. The file must
lie on the server that the page came from. The app refuses
the address of any other server, and an address that leads on to another one. The file can be at most 1 GiB. The page
of a device may forbid the read with its content security policy. Save asks for a place of your own, and never writes to
the server. The app reads the address as it starts, so reload the page after a change.

## An https site and a local device

Devices serve plain `ws://`, and a page from `https` may connect to one only with the person's permission. Chromium
asks for access to the local network at the first connection. Without that permission the connection closes at once,
and the device never sees it. The app then says so next to the error. The permission is in the site settings of the
browser, under the name "Local network access".

We measured this in Chromium 159: a page from `https` connected to a private address once the permission was granted.
Other browsers may refuse such a connection altogether. The start page of the device works there, because it
comes from the device over plain `http`.

## Projects in a browser

A page has no access to the files of the computer, except to a file that you choose in a dialog of the browser.
How a project is saved depends on the browser and on the address of the page:

| Page | Save as | Save |
|---|---|---|
| Chromium browsers, from `https` or `localhost` | Opens the browser's save dialog and writes the file | Writes the same file again |
| Any other page, such as one from a device | Asks for a file name in the app, then downloads the file | Downloads the file at once, under the project's name |

In the first case, Save also writes back to a project that you opened. The browser asks once whether the page may
change the file. If you refuse, the project stays unsaved, and you can choose another file with Save as.
If you open a file that is open already, the app shows its project. You cannot save another project over that file.

Agents never open a dialog of the browser. When an agent saves a project under a name, the browser downloads it.

The project lives in the memory of the page until you save it. Closing the tab discards what you have not saved,
and the browser asks first.

## What works only in the desktop app

These functions need the operating system. Their controls stay visible in the browser, and are disabled with the
reason:

- Sound cards, and importing sound files
- Local programs, terminals, and agents
- Scripts
- Devices on USB
