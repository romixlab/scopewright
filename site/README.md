# The website

The sources of <https://scopewright.vhrd.tech> (WEB-1). `sw-site`, in [crates/product/sw_site_cli](../crates/product/sw_site_cli), makes
static pages of them. Its README says how to build them and what it checks.

- `layout.html` stands around every page: the head, the navigation, and the footer.
- `pages/` holds one file per page. The lines between `+++` give its title, its description, and its address.
- `assets/` holds the style, the scripts, and the fonts. The logos come from `assets/logo/trigger` at the root.

## Values the build writes

A page asks for a value with `{{NAME}}`.

| Name | Value |
|---|---|
| `version`, `published` | The release's version and day |
| `install` | The install command of the README |
| `TARGET.url`, `.file`, `.size`, `.sha256` | The package of a target, such as `x86_64-unknown-linux-gnu` |
| `installer.url`, `.file` | The installer for Windows |
| `changes`, `versions` | The changelog, and a list of links to its versions |
| `asset:FILE` | The address of a file of `assets/`, with a hash in its name |

## Saying what a feature can do

An element that says how far a feature is names it: `<span data-claim="works PLAT-51">Works</span>`. The build compares
the claim with the `status:` of the feature's file and takes the attribute out of the page.

| Claim | Label | Status of each named feature |
|---|---|---|
| `works` | Works | `done` |
| `testing` | In testing | `testing` |
| `young` | Young | `wip` |
| `planned` | Planned | `planned` |

The word "works" is refused outside such an element.

## Rules for a page

- It loads nothing from another server. Only a link may lead there.
- It has no script or style inside the page: the server allows files only.
- It keeps nothing of a visitor: no cookies, no counting script.
- `assets/device.js` stays the first thing that the front page loads. Released Portwright firmware opens
  `/?device=ADDRESS`, and this script leads on to the app at `/run/`. The build puts it there by itself.
