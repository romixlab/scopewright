# Release keys

The two minisign public keys every Scopewright build embeds to check its updates (vhrd_egui's `ve_release`):

- `release.pub` signs every release's manifest.
- `backup.pub` is kept offline and signs only the release that replaces a lost or leaked release key.

Both are stock minisign public key files, made with `minisign -G`. The secret keys never enter the repository: each
stays on the owner's PC, encrypted with a passphrase. `just release-sign VERSION` signs a release with one of them
(PLAT-50).
