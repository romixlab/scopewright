# sw_site_cli

`sw-site`, the tool behind `just site`, `just site-preview` and `just site-serve` (WEB-1). It makes the static pages of the
website from [site/](../../../site), whose README explains how a page is written.

- `sw-site build --release FILE` writes `target/site`. FILE is the manifest of a stable release with its signature
  beside it, checked with the keys in `deploy/release-keys` as the app's updater does. Every version, file name, size and checksum on the
  pages comes from there. The release has to have the version of the sources.
- `--preview` takes a release of another version. Each page then says that it is a preview and asks search engines to leave it out.
- `--web target/web/manifest.json` checks that the app of the same release is there to open.
- `sw-site serve ADDRESS:PORT` serves `target/site` with `target/web` under it, as the public server does.
- `source <(COMPLETE=bash sw-site)` completes its commands; zsh and fish take their own name there.

## What stops a build

The build lists everything that is wrong and then writes nothing:

- A page says more or less of a feature than the `status:` of its file (`src/claims.rs`).
- A link leads to no page or no heading, or a page asks for a value or a file that is not there (`src/links.rs`).
- A page, style or script loads something from another server, or a script keeps something of a visitor.
- A page is over its limit for a first visit, compressed with gzip (`src/sizes.rs`): 85 kB for the HTML, styles and scripts of the front
  page and 180 kB for all of it, 160 kB for the changelog, 130 kB for any other page. Pictures that load later are shown beside it, without a limit.
- A file of `site/` is used by no page, or a live figure has no script that draws it.
- A picture is only a pointer of Git LFS (`src/pictures.rs`). A preview is made without such pictures and names them.

The files under `assets/` have a hash of their content in their name, and compressed files beside them. The pages keep
their names and have none.

The tests put stand-ins in the place of the pictures, so they need no Git LFS. They build the repository's own pages with the manifest of release 0.36.1 in `tests/release`, so a change of a
feature's status shows there at once.

Layer `product`.
