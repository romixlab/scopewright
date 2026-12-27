# Release keys

The minisign public keys a Scopewright build embeds to check its updates (vhrd_egui's `ve_release`):

- `release.pub` signs every release's manifest.
- `backup.pub` is kept offline and signs only the release that replaces a lost or leaked release key.
- `nightly.pub`, once it is here, signs the nightlies (PLAT-84). It counts for the update channel `nightly` alone, and
  the other two never count there. A build without the file has no nightly channel.

All are stock minisign public key files. The secret keys never enter the repository. Those of `release.pub` and
`backup.pub`, made with `minisign -G`, stay on the owner's PC, encrypted with a passphrase. The one of `nightly.pub`,
made with `minisign -G -E -W`, has no passphrase and is the secret `NIGHTLY_SIGNING_KEY` of the GitHub environment
`nightly-signing`, which only the branch `nightly` may use. `just release-sign VERSION` signs a release with one of them
(PLAT-50).
