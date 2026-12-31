---
id: DATA-23
title: Signed modules
status: wip
summary: A module program signed with Scopewright's release or backup key is allowed without a question, until the person turns it off.
code:
  - crates/domain/sw_programs/src/signed.rs
  - crates/domain/sw_programs/src/switched.rs
  - crates/domain/sw_programs/src/turned.rs
  - crates/domain/sw_programs/src/agreed.rs
  - crates/domain/sw_programs/examples/module_text.rs
  - crates/product/scopewright/src/export_modules/signed.rs
  - justfile
tests:
  - crates/domain/sw_programs/src/tests/signed.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules/signed.rs
  - crates/product/scopewright/tests/it/export_modules/signed.rs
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
- Left: a way to withdraw one signed version. An older signed version stays allowed.
