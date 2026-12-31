---
id: PLAT-45
title: Release builds
status: done
summary: A tag `vX.Y.Z` on a commit with passed CI, or `vX.Y.Z-beta.N` with none needed, builds the packages in `.github/workflows/release.yml`.
code:
  - crates/product/sw_launch
agents:
  inside: how releases of the app are built
---

x86_64 and aarch64 Linux build on Ubuntu 22.04, x86_64 Windows on windows-latest, all with `--profile deploy --locked`.

- Each package, `scopewright-VERSION-TARGET.tar.gz` (`.zip` on Windows), is the release folder, files at its top:
  the app `scopewright`, the launcher `scopewright-launch` (`crates/product/sw_launch`, vhrd_egui's `ve_launch`),
  the decoder worker `sw_worker` (DEC-1), the icon, the licences; on Linux also the desktop entry.
- The launcher watches a graphical start (vhrd_egui CHR-50): the app runs as its child, stop requests reach it, an
  exit with `ve_launch::RESTART_CODE` starts it again, and an end other than 0, a stop or the desktop's end (PLAT-85)
  leaves a crash note.
- Each package gets a `.sha256` and a build attestation (`gh attestation verify FILE -R romixlab/scopewright`).
- The channel's manifest `CHANNEL.json` comes from vhrd_egui's `ve-release manifest`, unsigned; the tag makes a
  draft release of it all. A push that changes the workflow is a dry run: artifacts only, no release.
- Actions are pinned by commit; only the attest and draft jobs may write.
- Done: a dry run builds all three packages and the manifest; `gh attestation verify` passes on each.
