---
id: PLAT-84
title: Nightly channel
status: wip
summary: Each night's newest work as a third update channel, built and signed on GitHub with a key that counts for nightlies alone.
code:
  - deploy/stamp-version.sh
  - crates/product/scopewright/src/updates/source.rs
  - crates/foundation/sw_settings/src/updates.rs
---

`.github/workflows/nightly.yml` builds the newest commit of the branch `nightly` once a night when it changed, and by
hand also an older commit of that branch (`just nightly`, `just nightly COMMIT`).

- `release.yml` is called for the packages: the same builds, self-check, smoke, install checks and attestations as a
  release. The full tests start beside it as a run of CI, for the newest commit only; nothing waits for them.
- The version is `X.Y.Z-nightly.YYYYMMDD.N`: X.Y.Z of Cargo.toml, or the next patch after a finished version, the UTC
  day and the count of that day. `deploy/stamp-version.sh` writes it into the runner's checkout; no commit holds it.
- The release is a prerelease whose tag is the version, without a `v`. The tag is on the default branch, since GitHub's
  token may not tag a commit with other workflow files; the release text and the manifest name the commit.
- The newest 7 nightlies stay. The clean-up deletes only published prereleases whose tag has exactly the nightly form,
  and no tag.
- The job that signs holds the key as a secret of the environment `nightly-signing`, limited to the branch `nightly`.
  It runs no action and nothing that was built, checks the branch, the version, the commit and the packages' digests,
  and signs a manifest it wrote itself.
- The app takes that key for the channel `nightly` alone, and takes no other key there (vhrd_egui's CHR-73). The build
  embeds `deploy/release-keys/nightly.pub`; without the file it has no nightly channel, and the workflow stops.
- `updates.channel = "nightly"` chooses it. The choice of a channel moves the app there or back, also to an older
  version; no update changes the channel. The window of a release from before this channel warns of the setting and
  stays on `stable`; its commands `check` and `export` refuse it.
- Whoever can push to the branch `nightly` can ship a program to everybody on this channel.
- Missing: the key and `nightly.pub`, the environment with its secret, and the workflow on the default branch, without
  which GitHub offers neither the schedule nor a start by hand.
- Tests: `crates/product/sw_launch/tests/it/nightly.rs` runs the workflow's own steps on a scratch repository;
  `crates/product/scopewright/tests/it/updates.rs`, `crates/foundation/sw_settings/src/lib.rs`.
