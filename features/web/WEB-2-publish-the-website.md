---
id: WEB-2
title: Publish the website
status: planned
summary: A release uploads the website's pages with the web app, the files with a hash in their name first and the pages last.
related: [PLAT-50, WEB-1]
---

`ve-release web-publish` uploads the files under `app/VERSION/` and the entry pages that `--web-entry` names. It knows
no pages of a website, no `assets/` and no check that the site is of the release's tag.
