---
id: DATA-23
title: Signed modules
status: wip
summary: A module program signed with Scopewright's release or backup key is allowed without a question, until the person turns it off or Scopewright withdraws it.
code:
  - crates/domain/sw_programs/src/signed.rs
  - crates/domain/sw_programs/src/switched.rs
  - crates/domain/sw_programs/src/turned.rs
  - crates/domain/sw_programs/src/agreed.rs
  - crates/domain/sw_programs/examples/module_text.rs
  - crates/product/scopewright/src/export_modules/signed.rs
  - crates/domain/sw_programs/src/withdrawn.rs
  - crates/domain/sw_programs/src/withdrawals.rs
  - crates/domain/sw_programs/src/known.rs
  - crates/domain/sw_programs/examples/withdrawn_modules.rs
  - deploy/module-sign.sh
  - deploy/module-withdraw.sh
  - crates/product/scopewright/src/export_modules/withdrawn.rs
  - deploy/withdrawn-modules/README.md
  - justfile
tests:
  - crates/product/sw_launch/tests/it/module_signing.rs
  - crates/domain/sw_programs/src/tests/signed.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules/signed.rs
  - crates/product/scopewright/tests/it/export_modules/signed.rs
  - crates/domain/sw_programs/src/tests/withdrawn.rs
  - crates/domain/sw_programs/tests/it/corpus.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules/withdrawn.rs
  - crates/product/scopewright/tests/it/export_modules/withdrawn.rs
  - fuzz/fuzz_targets/withdrawn_modules.rs
related: [DATA-14, DATA-22, DATA-24, FILE-15, PLAT-50]
agents:
  inside: how a signed module is allowed without a question
---

The signature lies beside the program, `PROGRAM.minisig`. It is made over a text that names its purpose, the module, its
version, the system, and the hashes of the program and its shape file. The README of `sw_programs` has the form.

- Done: a signature that fits allows all kinds of work and all permissions the shape file names, without an entry in the list.
- Done: the key of the nightlies does not count, nor does a signature of a release, of another module or of changed files.
- Done: the page names it "Signed by Scopewright" and says what it may do. One message, once, says that it is in use.
- Done: the person turns it off there, for later versions and every running Scopewright too. What they refused before stays.
- Done: a signature that does not fit is named with the reason, and the person is asked.
- Done: a signed program also runs where the system cannot keep it out of the person's files. The page says so there.
- Done: `just module-sign PROGRAM` signs one. The person types the passwords.
- Left: a signed module that a release brings along. None is signed yet.
- Done: a signed list names withdrawn programs by hash, with reason and date. One does not start; one that runs is ended.
- Done: the list comes with the app and with each update check. One that is damaged, unsigned or older changes nothing.
- Done: the page says why and since when. The person may allow the program by hand after that; an older answer is asked again.
- Done: `just module-withdraw REASON PROGRAMS` writes and signs the list, `just withdrawn-send CHANNEL` publishes it.
- Left: the first signed list. Until then a build carries none.
- Left: the branch `nightly-signing` needs the new `release.yml`. Only its step "Write the channel's manifest" differs: it gives
  `ve-release manifest` the list and its signature. Until then the manifest of a nightly carries no list, and the nightly run warns.
  Nothing else changes: no secret, permission or action. `deploy/release-keys/README.md`, "Changing the two workflow files", has
  the steps. A commit with a list also needs a `Cargo.lock` whose vhrd_egui knows `--attach`.
