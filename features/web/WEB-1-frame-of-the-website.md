---
id: WEB-1
title: Frame of the website
status: wip
summary: "`just site` makes the website's static pages from `site/`, held to the feature files, the release's manifest, their links and their size."
code:
  - site
  - crates/product/sw_site_cli/src
tests:
  - crates/product/sw_site_cli/tests/it/main.rs
related: [PLAT-6, PLAT-50, WEB-2, WEB-3]
agents:
  inside: how the website of the app is made
---

- The pages lie in `site/pages`, each a file or a folder of sections, light and dark. Nothing of them lies under the app's
  addresses `/run/`, `/app/`, `/ui/` and `/s`.
- A page that is not public yet says why: it is built, but no page links to it and the sitemap leaves it out.
- A style, script, section or picture that no page uses fails the build.
- A page that says "Works" of a feature names it, and the build fails when the feature's file says something else.
- Version, file names, sizes and checksums come from the signed manifest of a stable release, the changelog from
  CHANGELOG.md and the install command from README.md.
- Every link and every file a page loads has to exist. Nothing comes from another server, and no page keeps anything of
  a visitor.
- A first visit has a limit in bytes, per page.
- The front page leads `/?device=ADDRESS` on to `/run/` before it shows anything, with the whole query: firmware of the
  Portwright that is released opens that address, and cannot be changed any more. The server does the same where it is set up to.

Open: the pages have no preview pictures for links in chats yet.
