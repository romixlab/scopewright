---
id: PLAT-84
title: Nightly channel
status: wip
summary: The newest work as a third update channel, built and signed on GitHub with a key that counts for nightlies alone.
code:
  - deploy/stamp-version.sh
  - deploy/nightly-signing.sh
  - deploy/nightly-gone-back.sh
  - deploy/check-signing-pc.sh
  - crates/product/scopewright/src/updates/source.rs
  - crates/foundation/sw_settings/src/updates.rs
agents:
  inside: the channel of nightly versions, told by PLAT-48
---

`.github/workflows/nightly.yml` builds a commit of the branch `nightly` when somebody starts it by hand: `just nightly`
the newest one, `just nightly COMMIT` an older one. There is no timer. A commit the channel has already is not built
again; the run says so and ends. `just nightly` for the newest commit first says when that brings back a commit the
channel went back from; it stops nothing.

## The build

- `release.yml` is called for the packages: the same builds, self-check, smoke, install checks and attestations as a
  release. The full tests start beside it as a run of CI, for the newest commit only; nothing waits for them.
- It runs on the branch `nightly-signing`, which holds only `nightly.yml` and `release.yml` and which a rule closes to
  every push. A run on another branch stops at once with a sentence. When a run fails, GitHub
  tells the person who started it.
- The packages are measured before anything runs them. What is signed and what is published are held to these digests; a
  file changed, added or missing stops the run, and so does a name that cannot be measured.
- A manifest on the release page counts as the last nightly only with a signature of today's key or the backup key, so
  an upload that broke off holds no build back.
- The version is `X.Y.Z-nightly.YYYYMMDD.N`: X.Y.Z of Cargo.toml, or the next patch after a finished version, the UTC
  day and the count of that day. `deploy/stamp-version.sh` writes it into the runner's checkout; no commit holds it.
- The release is a prerelease whose tag is the version, without a `v`. The tag is on the default branch, since GitHub's
  token may not tag a commit with other workflow files; the release text and the manifest name the commit.
- The newest 7 nightlies stay. The clean-up deletes only published prereleases whose tag has exactly the nightly form,
  and no tag.

## The key

- The job that signs holds the key as a secret of the environment `nightly-signing`, limited to that branch.
  It runs no action and nothing that was built, checks the branch, the version, the commit and the packages' digests,
  and signs a manifest it wrote itself.
  `deploy/nightly-signing.sh` makes the branch's rule and the environment and reads both back. Then the branch must hold
  exactly the two files of a clean checkout on `nightly`, no pull request into it may be open or merged, and no run of
  another commit may be left that could take the key. Only then it opens the environment to the branch and stores the
  key. `deploy/release-keys/README.md` has the steps for a later change of the two files.
- `just release-sign` refuses on a PC that follows the channel `nightly` or keeps a nightly.
- `install.sh` fetches from the tag of its own release, so that of a nightly installs that nightly.

## In the app

- The app takes that key for the channel `nightly` alone, and only the backup key beside it, which carries people over
  to a new nightly key. It refuses a nightly dated more than two days ahead (vhrd_egui's CHR-73). The build
  embeds `deploy/release-keys/nightly.pub`; without the file it has no nightly channel, and the workflow stops.
- `updates.channel = "nightly"` chooses it. The choice of a channel moves the app there or back, also to an older
  version; no update changes the channel. The app leaves nightly only because a settings file that reads names another
  channel: with a file that does not read, is empty or is gone it stays, and the badge says why. Reset in the Settings
  window therefore writes `stable`. A nightly installed by hand stays on nightlies until the setting changes.
- The window of a release from before this channel warns of the setting and stays on `stable`; its commands `check` and
  `export` refuse it.

## State

- Whoever can push to the branch `nightly` can ship a program to everybody on this channel.
- Missing: the key and `nightly.pub`, the branch `nightly-signing` and the environment with its secret, and the workflow
  on the default branch, without which GitHub offers no start by hand.
- Tests: `crates/product/sw_launch/tests/it/nightly.rs` runs the workflow's own steps on a scratch repository,
  `nightly_signing.rs` the three scripts against stand-ins; `crates/product/scopewright/src/updates/source.rs`,
  `crates/product/scopewright/tests/it/updates.rs`, `crates/product/scopewright/tests/it/settings.rs`,
  `crates/foundation/sw_settings/src/lib.rs`.
