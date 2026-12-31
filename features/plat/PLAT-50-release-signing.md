---
id: PLAT-50
title: Release signing
status: done
summary: "`just release-sign VERSION`, on the owner's PC after the release tag is pushed, runs vhrd_egui's `ve-release sign` (CHR-56) from the commit Cargo.lock pins."
code:
  - deploy/release-keys/release.pub
  - deploy/release-keys/backup.pub
  - deploy/release-keys
agents:
  inside: how releases of the app are signed
---

It waits for the release workflow, verifies each package's attestation and `.sha256`, checks the manifest against the
packages, signs it with the owner's minisign key, publishes the draft and puts `CHANNEL.json` and its `.minisig` on the
fixed `manifest` release the app reads. A `vX.Y.Z-beta.N` tag publishes a pre-release and moves only `beta.json`.

- It then publishes the web build to its site (PLAT-6). A site that fails leaves the release good.
- The keys: `deploy/release-keys/release.pub` and `backup.pub`, made with stock `minisign -G`; the secret keys stay
  in the owner's KeePassXC, encrypted. `ve-release sign` reads the attachment `scopewright.key` of the entry
  "Scopewright signing key" from the database at `SCOPEWRIGHT_RELEASE_KDBX` into memory, never into a file. It asks
  for the database password and the key's passphrase.
- Code: `justfile` (`release-sign`), `deploy/release-keys/`. Tests: vhrd_egui `ve_release_cli_fixture`.
