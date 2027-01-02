# The website

The sources of <https://scopewright.vhrd.tech> (WEB-1, WEB-3). `sw-site`, in
[crates/product/sw_site_cli](../crates/product/sw_site_cli), makes static pages of them. Its README says how to build them and what it checks.

| Path | Content |
|---|---|
| `layout.html` | What stands around every page: the head, the navigation, and the footer |
| `pages/` | The pages |
| `styles/`, `scripts/` | Small files by part. `scripts/live/` draws the live figures |
| `site.toml` | The styles and scripts that every page loads, in their order |
| `facts.toml` | What the pages tell of the app, each with its features and its state |
| `places.toml` | Which picture stands where, and how wide |
| `pictures/` | The pictures and films of the app, in Git LFS, and their list `shots.json` |
| `assets/` | The fonts, the icons, and two scripts that are loaded alone |

The logos come from `assets/logo/trigger` at the root.

## Adding a page

A page is a file `pages/NAME.html`, or a folder `pages/NAME/` with a `page.html` and one file for each section. It gets the
head, the footer, and the shared styles by itself. The lines between `+++` describe it:

| Key | Value |
|---|---|
| `title`, `description` | What search engines and the tab show |
| `path` | The address, such as `/i2c/` |
| `styles`, `scripts` | Files of `styles/` and `scripts/` that only this page needs |
| `unlisted` | Why the page is not public yet. It is built, but no page may link to it, and the sitemap leaves it out |

The build fails for a link to a page that does not exist, and for a file that no page uses.

## Parts

A page asks for a part with `{{PART KEY="VALUE"}}`. Figures and chapters get their numbers from the build.

| Part | Result |
|---|---|
| `{{section NAME}}` | The file `NAME.html` of the page's folder |
| `{{label NAME \| TIME}}` | The number and name of a chapter, and how long its moment lasts |
| `{{live part= class= height= alt= caption=}}` | A figure that the script `W.PART` draws. With `alt`, a browser without scripts gets `still-PART.webp` |
| `{{shot of= class= caption=}}` | A picture of the app, light and dark, with its version in the caption |
| `{{turn part= of= app= …}}` | A live figure and the same in the app, with two buttons |
| `{{wipe of= caption=}}` | The light picture over the dark one, with a line to drag |
| `{{film of= caption=}}` | A film, which loads after a click |
| `{{still part= alt=}}` | The still of a live part alone |
| `{{taken PLACE …}}` | The versions of pictures that have none in their captions |
| `{{trace signal= from= to= net=}}` | A board trace between two chapters, from and to in percent of the width |
| `{{facts KEY …}}`, `{{fact-list KEY}}`, `{{every-fact}}` | Facts with their states: in one line, as a list, and all of them |

A live figure can be replaced alone. It is one script in `scripts/live/`, the page names it in one place, and `height` gives
the room it gets. Anything that draws into the element with its `data-w` can take its place.

## Values the build writes

A page asks for a value with `{{NAME}}`.

| Name | Value |
|---|---|
| `version`, `published` | The release's version and day |
| `install` | The install command of the README |
| `TARGET.url`, `.file`, `.size`, `.sha256` | The package of a target, such as `x86_64-unknown-linux-gnu` |
| `installer.url`, `.file` | The installer for Windows |
| `changes`, `versions` | The changelog, and a list of links to its versions |
| `asset:FILE` | The address of a file of `assets/` or `pictures/`, with a hash in its name |

## Saying what a feature can do

A fact of `facts.toml` names its features and the state they have to be in. Elsewhere an element names them itself:
`<span data-claim="works PLAT-51">Works</span>`. The build compares the claim with the `status:` of the feature's file and
takes the attribute out of the page.

| Claim | Label | Status of each named feature |
|---|---|---|
| `works` | Works | `done` |
| `testing` | In testing | `testing` |
| `young` | Young | `wip` |
| `planned` | Planned | `planned` |

The word "works" is refused outside such an element.

## Pictures

The files of `pictures/` are kept in Git LFS, except `shots.json`. A clone without them has small pointers in their places.
The tests and a preview work with the pointers: the preview names the missing pictures, and a real build refuses them.
`git lfs pull --include site/pictures` gets the files.

Only the sizes that the pages use are kept: AVIF, one WebP for older browsers, and WebM and MP4 for films. `shots.json` says
for each picture what it shows and which version of the app it was taken from.

## Rules for a page

- It loads nothing from another server. Only a link may lead there.
- It has no script, style, or `style` attribute inside the page: the server allows files only.
- It keeps nothing of a visitor: no cookies, no counting script.
- It can be read without JavaScript. What needs a script has the class `need-js`, and a live figure has a still.
- Nothing moves by itself for a visitor who asked the system for less motion.
- `assets/device.js` stays the first thing that the front page loads. Released Portwright firmware opens
  `/?device=ADDRESS`, and this script leads on to the app at `/run/`. The build puts it there by itself.
