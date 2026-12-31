# Release keys

The minisign public keys a Scopewright build embeds to check its updates (vhrd_egui's `ve_release`):

- `release.pub` signs every release's manifest.
- `backup.pub` is kept offline and signs only the release that replaces a lost or leaked key, on every channel.
- `nightly.pub`, once it is here, signs the nightlies (PLAT-84). It counts for the update channel `nightly` alone, and
  `release.pub` never counts there. A build without the file has no nightly channel.

All are stock minisign public key files. The secret keys never enter the repository. Those of `release.pub` and
`backup.pub`, made with `minisign -G`, stay on the owner's PC, encrypted with a passphrase. The one of `nightly.pub`,
made with `minisign -G -E -W`, has no passphrase and is the secret `NIGHTLY_SIGNING_KEY` of the GitHub environment
`nightly-signing`, which only the branch `nightly-signing` may use. `just release-sign VERSION` signs a release with one
of the first two (PLAT-50).

The first two also count for module programs (DATA-23): a program with a signature of one of them starts in the app without a
question. `just module-sign PROGRAM` makes one. Such a signature is made over a text that begins with its purpose, so it counts for
no release, and that of a release for no module. They count for the list of withdrawn module programs too
(`deploy/withdrawn-modules`), whose text begins with a purpose of its own. After a leaked key, a build that no longer embeds it trusts none of its modules.

## The PC that signs releases runs no nightly

`just release-sign` refuses on a PC whose app follows the channel `nightly` or that keeps a nightly release
(`deploy/check-signing-pc.sh`). A nightly is a program nobody read or tried before it runs, and on this PC it would run
beside the opened key of every stable and beta release. Use the app's channel `stable` or `beta` there, and try
nightlies on another PC.

A PC where `gh` is logged in as an administrator of the repository is as good as the nightly key: a bad nightly there
could lift the rule of the branch `nightly-signing` and take the key. Whether that PC follows `nightly` is its owner's
choice.

## Storing the nightly key

1. Push the branch `nightly-signing`: a branch without a parent that holds `.github/workflows/nightly.yml` and
   `.github/workflows/release.yml` as they are on `nightly`, and nothing else.
2. Run `deploy/nightly-signing.sh < /dev/null` from a clean checkout of a commit on `nightly`. It makes the rule that
   nobody updates, deletes or force-pushes that branch, and the environment for that branch alone, and reads both back.
   The branch must hold exactly the two files of the checkout. A run of another commit of the branch stops the script
   while it is not over or younger than a month: it could take the key. Cancel and delete that run first. All is right
   when the script ends with "stdin holds no minisign secret key".
3. Run it again with the secret key on stdin. It checks all of that anew and only then stores the key. Without the
   environment's limit any branch could read the secret, so never store it another way.

No pull request into `nightly-signing` may be open or ever have been merged: the run of a merged one could take the key
unseen. Close an open one without a merge. A merged one cannot be deleted, so the branch then needs another name.

## Changing the two workflow files

A later change of the two files counts for nightlies once it is on `nightly-signing`; a run warns while they differ.
While the branch's rule is off, anybody who can push could put a workflow there that takes the key. So the environment
is closed first, and the script opens it last:

1. Read the difference between the branch's two files and the new ones on `nightly` before copying them: whoever can
   push to `nightly` can change them there.
2. Take the one branch away in the settings of the environment `nightly-signing`. No run gets the key from here on.
3. Look at the runs of the branch. One of another commit than the branch's means that the key counts as leaked. Cancel
   what is not over and delete all the others.
4. Turn the branch's rule off, push the copies, and turn it on again.
5. Run the script with `< /dev/null`. It gives the environment its branch back once the files, the pull requests and the
   runs are checked. All is right when it says "Every rule holds".

Never delete the environment while it holds the key: the key would go with it. When the script finds a run of another
commit while a key is stored, that key counts as leaked: make a new one as below.

## A new nightly key

After a lost or leaked key, installed nightlies trust the old one until they run a build with the new one:

1. Leaked: delete the environment's secret, and `nightly.json` with its signature from the release `manifest`.
2. Store a new key as above and commit its `nightly.pub` to `nightly`.
3. Run `just nightly`. Installed nightlies refuse what it publishes, as they do not know its key yet.
4. The same day, sign that `nightly.json` with the backup key, on the PC that holds it, and replace
   `nightly.json.minisig` on the release `manifest`. Installed nightlies take it and know the new key from then on.
5. Give people some weeks before the next `just nightly`. A PC that was off all that time chooses another
   channel once, then `nightly` again.

After a leaked key the notes of the next beta also say how to leave nightly in the Settings window, page Updates, since
choosing the value it already shows does nothing:

- It shows `stable`: choose `beta`, then at once `stable`.
- It shows `beta`: choose `stable`, then at once `beta`.
- It shows `nightly`: choose `stable` or `beta`.
