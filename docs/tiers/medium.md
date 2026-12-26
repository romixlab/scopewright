# medium

A medium workspace: internal crates unpublished, MSRV declared, dependency rules strict.

Extends [small-workspace](small-workspace.md) and adds the sets [clippy-pedantic](sets.md#clippy-pedantic), [waivers-strict](sets.md#waivers-strict), [panics-strict](sets.md#panics-strict), [printing-strict](sets.md#printing-strict), [state-paranoid](sets.md#state-paranoid), [licences](sets.md#licences), [msrv](sets.md#msrv), [commits](sets.md#commits), [tests](sets.md#tests), [size-strict](sets.md#size-strict), [structure](sets.md#structure), [contracts](sets.md#contracts), [workspace-strict](sets.md#workspace-strict); its own table only raises lints they turn on.

Use it with `extends = "medium"` in `spirit_level.toml`.

## Lints enabled (with what it extends)

| Code | Lint | Level | Reason | Set in |
|---|---|---|---|---|
| [A0013](../lints/A0013.md) | due-comments | `warn` | work with a day to do it by is named from that day on; a warning, so a passing day never fails a build | [stop-gaps](sets.md#stop-gaps) |
| [C0002](../lints/C0002.md) | allow-without-reason | `warn` | an exception to a lint says why, or it outlives its reason | [waivers](sets.md#waivers) |
| [C0003](../lints/C0003.md) | cli-subprocess | `deny` | components call each other as libraries, not through their CLIs | [structure](sets.md#structure) |
| [C0005](../lints/C0005.md) | panic-in-library | `warn` | a library returns errors for what can fail and says why where it panics; warn until tpm_cli, wire_weaver and embedded_bedrock are under 50 findings each, then deny | [panics-strict](sets.md#panics-strict) |
| [C0006](../lints/C0006.md) | print-in-library | `warn` | printing is the binary's choice | [printing](sets.md#printing) |
| [C0008](../lints/C0008.md) | todo-macros | `warn` | no stop-gaps: a todo!() is a panic waiting in shipped code | [stop-gaps](sets.md#stop-gaps) |
| [C0010](../lints/C0010.md) | error-enum-growth | `warn` | a flat error enum grows a variant per failure and loses the source errors; wrap them by layer | [panics-strict](sets.md#panics-strict) |
| [C0011](../lints/C0011.md) | module-graph-scc | `warn` | a module cycle holding most of a crate can't be split into crates; cut it while it is small | [structure](sets.md#structure) |
| [C0012](../lints/C0012.md) | waiver-invalid | `deny` | a waiver without a reason, for an unknown lint, or expired hides a finding without saying why | [waivers](sets.md#waivers) |
| [C0013](../lints/C0013.md) | waiver-unused | `warn` | a waiver that allows nothing is left over from changed code | [waivers](sets.md#waivers) |
| [C0014](../lints/C0014.md) | build-info-env | `warn` | build info compiled into libraries recompiles them on every commit; the binary sets it once | [structure](sets.md#structure) |
| [C0015](../lints/C0015.md) | test-support-gated | `warn` | fakes and test helpers never ship: cfg(test), a test-support feature from dev-dependencies, or a test crate | [tests](sets.md#tests) |
| [C0016](../lints/C0016.md) | orphan-source-file | `warn` | a file no mod reaches is never compiled or tested, yet reads like live code | [structure](sets.md#structure) |
| [C0017](../lints/C0017.md) | sized-ints-in-contracts | `warn` | a contract is read on every party; usize is 32 bits on some of them | [contracts](sets.md#contracts) |
| [C0020](../lints/C0020.md) | cli-help-examples | `warn` | a reader learns a command from its examples first; most existing CLIs lack them on many leaves | [cli](sets.md#cli) |
| [C0021](../lints/C0021.md) | cli-help-text | `warn` | -h is the map of a tool; an entry without a line leaves the reader guessing | [cli](sets.md#cli) |
| [C0022](../lints/C0022.md) | cli-help-clean | `deny` | rustdoc source in help is a plain defect, fixed in a line | [medium](medium.md) |
| [C0023](../lints/C0023.md) | cli-completion | `warn` | completion makes a tool discoverable at the prompt; older CLIs add it when touched | [cli](sets.md#cli) |
| [C0024](../lints/C0024.md) | cli-plain-when-piped | `deny` | colour escapes in a pipe break grep, diffs and scripts | [medium](medium.md) |
| [C0025](../lints/C0025.md) | cli-color-flag | `warn` | --color settles what automatic colour guesses wrong, the same way in every tool; older CLIs add it when touched | [cli](sets.md#cli) |
| [C0026](../lints/C0026.md) | cli-usage-error | `deny` | a caller tells a wrong call from a failure by exit code 2; clap gives it for free | [medium](medium.md) |
| [C0027](../lints/C0027.md) | cli-version-line | `warn` | the SHA and commit time say which build runs; older CLIs print other formats | [cli](sets.md#cli) |
| [C0029](../lints/C0029.md) | cli-standard-flags | `warn` | short flags are habits across tools; a different meaning turns a habit into a mistake | [cli](sets.md#cli) |
| [C0032](../lints/C0032.md) | float-partial-cmp-unwrap | `warn` | partial_cmp(..).unwrap() panics on the first NaN; total_cmp orders every float | [panics](sets.md#panics) |
| [C0033](../lints/C0033.md) | exact-units-quantity | `deny` | a unit in a name is checked by no one; in the type the compiler checks every use. Time fails the run: `core::time::Duration` types it without a dependency. Other quantities warn | [units](sets.md#units) |
| [C0035](../lints/C0035.md) | exact-units-bounds | `warn` | a range the code enforces belongs in the type, where every value is checked when it is made | [units](sets.md#units) |
| [C0037](../lints/C0037.md) | cli-secret-flags | `warn` | a candidate: a flag's name is a guess at its purpose, so a human reads each hit; the shell history and the process list both see a value passed on the command line | [cli](sets.md#cli) |
| [C0038](../lints/C0038.md) | cli-no-abbreviations | `deny` | clap defaults to exact subcommand names for free; turning inference on is a choice, not an accident | [medium](medium.md) |
| [C0039](../lints/C0039.md) | command-registry | `warn` | an estimate: past a handful of commands, one central list is the line every new command edits and every parallel branch conflicts on | [cli](sets.md#cli) |
| [C0040](../lints/C0040.md) | build-script-clock | `warn` | a clock read makes the build unreproducible; a hardcoded .git path breaks in a worktree checkout | [build](sets.md#build) |
| [C0041](../lints/C0041.md) | baseline-invalid | `deny` | a baseline entry that cannot be read, names no lint or has expired lets a finding fail without saying why | [waivers](sets.md#waivers) |
| [C0042](../lints/C0042.md) | baseline-unused | `warn` | a baseline entry of a fixed finding would let a new one through unseen | [waivers](sets.md#waivers) |
| [C0044](../lints/C0044.md) | cli-vc-ui-parse | `warn` | vc_ui lists the choices of a missing argument or subcommand; older CLIs on vc_ui still call clap and change when touched | [cli](sets.md#cli) |
| [D0001](../lints/D0001.md) | prose-run-words | `warn` | a long stretch of prose with no heading, figure, table or code block is skimmed, not read | [reading](sets.md#reading) |
| [D0002](../lints/D0002.md) | page-reading-time | `warn` | a guide longer than one sitting is left half read | [reading](sets.md#reading) |
| [D0003](../lints/D0003.md) | heading-words | `warn` | headings are scanned to find a section; a sentence is read slowly | [reading](sets.md#reading) |
| [D0004](../lints/D0004.md) | page-headings | `warn` | a long page without sections gives the reader no map | [reading](sets.md#reading) |
| [D0005](../lints/D0005.md) | code-wall | `warn` | code without prose leaves the reader to guess what it shows | [reading](sets.md#reading) |
| [D0006](../lints/D0006.md) | image-alt | `warn` | an image without alternative text tells a screen reader, a search engine and a broken link nothing | [reading](sets.md#reading) |
| [D0007](../lints/D0007.md) | code-block-language | `warn` | the language selects the highlighting and tells the reader what the block is | [reading](sets.md#reading) |
| [D0008](../lints/D0008.md) | nav-entries | `deny` | a navigation entry that names no page renders as a link that leads nowhere, and the build does not fail | [book](sets.md#book) |
| [D0009](../lints/D0009.md) | orphan-pages | `warn` | a page nobody reaches is published, unread and left to go stale | [book](sets.md#book) |
| [D0010](../lints/D0010.md) | page-title | `warn` | a page without a title is shown under its file name | [book](sets.md#book) |
| [D0011](../lints/D0011.md) | admonition-syntax | `deny` | an unknown type loses its colour and a body indented less than four spaces renders outside the box | [book](sets.md#book) |
| [D0012](../lints/D0012.md) | abbreviation-first-use | `warn` | a reader arrives on any page: an abbreviation is one every reader knows, or the book shows its long form on hover | [prose](sets.md#prose) |
| [D0013](../lints/D0013.md) | term-before-definition | `warn` | a term used before its definition is guessed at, and a wrong guess is read into every sentence until then | [prose](sets.md#prose) |
| [D0014](../lints/D0014.md) | term-synonyms | `warn` | a reader takes two names for two things and looks for a difference that is not there | [prose](sets.md#prose) |
| [D0015](../lints/D0015.md) | passive-voice | `warn` | a passive sentence hides who acts; a page of them reads as things that happen on their own | [prose](sets.md#prose) |
| [D0016](../lints/D0016.md) | reading-ease | `warn` | long sentences of long words are read slowly and understood less | [prose](sets.md#prose) |
| [D0017](../lints/D0017.md) | book-build-stamp | `warn` | without a version, commit and age in the footer, a reader cannot tell which build they are looking at | [book](sets.md#book) |
| [D0018](../lints/D0018.md) | readme-index-clash | `deny` | Zensical does not say which of README.md and index.md it builds when a folder holds both | [book](sets.md#book) |
| [D0019](../lints/D0019.md) | theme-feature-conflicts | `deny` | Zensical does not support the conflicting features together, and builds neither error nor warn about it | [book](sets.md#book) |
| [D0020](../lints/D0020.md) | zensical-keys | `deny` | Zensical ignores a key it does not know, silently; a typo in zensical.toml never fails the build | [book](sets.md#book) |
| [D0021](../lints/D0021.md) | page-links | `deny` | a link to a page that moved or never existed, or to the built site, leads a reader nowhere | [reading](sets.md#reading) |
| [D0022](../lints/D0022.md) | book-deploy | `warn` | a book published by hand falls behind main, and a broken page goes live; one workflow builds it strict and deploys it | [book](sets.md#book) |
| [D0023](../lints/D0023.md) | page-figures | `warn` | a guide that explains a mechanism in words alone is skimmed; a figure shows it whole | [reading](sets.md#reading) |
| [D0024](../lints/D0024.md) | paragraph-run-words | `warn` | short paragraphs under many headings are still a wall of text when nothing else sits between them | [reading](sets.md#reading) |
| [D0025](../lints/D0025.md) | prose-per-element | `warn` | a page of sentences with little else between them is skimmed; the reader needs something to look at | [reading](sets.md#reading) |
| [D0026](../lints/D0026.md) | glossary-terms | `warn` | a reader arriving in a section finds a term's definition only where the section marks it | [book](sets.md#book) |
| [D0027](../lints/D0027.md) | page-kind | `warn` | a page that is looked up fails the limits of a guide; its kind decides which limits apply | [reading](sets.md#reading) |
| [G0001](../lints/G0001.md) | core-crate-deps | `warn` | a _core crate holds shared types and drags nothing in | [structure](sets.md#structure) |
| [G0003](../lints/G0003.md) | crate-cycles | `deny` | crates in a cycle cannot be built or tested apart | [medium](medium.md) |
| [M0001](../lints/M0001.md) | default-features-off | `warn` | dependencies are added with default-features = false and only the features in use | [deps](sets.md#deps) |
| [M0002](../lints/M0002.md) | duplicate-versions | `warn` | two versions of a crate double its build time and split its types | [workspace](sets.md#workspace) |
| [M0003](../lints/M0003.md) | git-dependency-pins | `deny` | git dependencies follow a branch; a pin hides a break until it is old | [medium](medium.md) |
| [M0004](../lints/M0004.md) | no-sys-crates | `deny` | pure-Rust crates only: no bundled C, no -sys bindings without a written reason | [deps](sets.md#deps) |
| [M0005](../lints/M0005.md) | path-outside-workspace | `deny` | a path into a sibling checkout builds differently on every PC | [deps](sets.md#deps) |
| [M0006](../lints/M0006.md) | crate-docs | `warn` | rustdoc's front page of the crate is its crate-level docs | [docs](sets.md#docs) |
| [M0007](../lints/M0007.md) | edition-latest | `warn` | new code starts on the current edition | [manifest](sets.md#manifest) |
| [M0009](../lints/M0009.md) | package-description | `warn` | the crate's one-line description is written once, in Cargo.toml; tables and READMEs are made from it | [manifest](sets.md#manifest) |
| [M0010](../lints/M0010.md) | package-license | `warn` | a crate without a licence cannot be reused or published | [manifest](sets.md#manifest) |
| [M0011](../lints/M0011.md) | publish-false | `warn` | internal crates are a build unit, not an API; only listed crates are published | [workspace-strict](sets.md#workspace-strict) |
| [M0012](../lints/M0012.md) | readme-per-crate | `deny` | every crate of a workspace says what it is and what it may depend on | [small-workspace](small-workspace.md) |
| [M0013](../lints/M0013.md) | rust-version-set | `warn` | the MSRV is declared so it can be checked | [msrv](sets.md#msrv) |
| [M0014](../lints/M0014.md) | changelog-unreleased | `warn` | work lands under [Unreleased]; the release step turns it into a version section | [repo](sets.md#repo) |
| [M0015](../lints/M0015.md) | justfile-recipes | `warn` | every repo answers to the same recipes: default, test, lint, install, deploy | [repo](sets.md#repo) |
| [M0017](../lints/M0017.md) | profile-defaults | `warn` | split debug info and an incremental deploy profile: measured large build-time wins | [build](sets.md#build) |
| [M0018](../lints/M0018.md) | repo-files | `warn` | every work repo carries README, AGENTS, CLAUDE, FEATURES and CHANGELOG | [repo](sets.md#repo) |
| [M0019](../lints/M0019.md) | toolchain-pinned | `warn` | every PC and the gate build with the same compiler: one exact release or dated nightly, the pair spl ships | [repo](sets.md#repo) |
| [M0020](../lints/M0020.md) | crate-dir-name | `warn` | flat crates/<name>: the folder is the crate | [workspace](sets.md#workspace) |
| [M0021](../lints/M0021.md) | macro-crate-suffix | `warn` | _macros and _derive mean proc macros and nothing else | [workspace](sets.md#workspace) |
| [M0022](../lints/M0022.md) | workspace-dependencies | `deny` | one version per dependency per workspace, written once in [workspace.dependencies] | [medium](medium.md) |
| [M0023](../lints/M0023.md) | workspace-inheritance | `deny` | edition, rust-version, licence and repository are declared once in [workspace.package] | [workspace](sets.md#workspace) |
| [M0024](../lints/M0024.md) | workspace-lints | `deny` | every crate inherits [workspace.lints], so one table is the policy | [workspace](sets.md#workspace) |
| [M0025](../lints/M0025.md) | tier-clippy-set | `deny` | the Clippy set is the lint policy of every crate; a gap in it is a gap in the policy | [medium](medium.md) |
| [M0026](../lints/M0026.md) | profile-no-lto | `warn` | LTO in the loop's profiles turns a link of a second into minutes; it belongs in a release profile | [build](sets.md#build) |
| [M0027](../lints/M0027.md) | patch-outside-workspace | `deny` | a committed patch into a sibling checkout builds differently on every machine; it lives in an ignored .cargo/config.toml | [deps](sets.md#deps) |
| [M0028](../lints/M0028.md) | test-binaries | `warn` | each integration-test binary links the library again; one tests/it binary links it once | [tests](sets.md#tests) |
| [M0029](../lints/M0029.md) | macro-compile-fail | `warn` | a proc macro must refuse bad input with a clear error, and only compile-fail cases show that | [tests](sets.md#tests) |
| [M0031](../lints/M0031.md) | fuzz-corpus-test | `warn` | a fuzz target's interesting inputs are a regression suite only once they are in git and replayed on every ordinary test run | [tests](sets.md#tests) |
| [M0032](../lints/M0032.md) | ci-workflow | `warn` | checks that only run on one PC get skipped; CI runs the repo's own checks on every push and pull request | [workspace](sets.md#workspace) |
| [M0033](../lints/M0033.md) | manifest-homepage | `warn` | crates.io and docs.rs link to repository and homepage; when there is a book, it is the homepage a reader wants | [manifest](sets.md#manifest) |
| [M0034](../lints/M0034.md) | readme-badges | `warn` | the top of the README tells a visitor whether the project passes and where its book, crate and API docs are | [repo](sets.md#repo) |
| [M0036](../lints/M0036.md) | toolchain-overrides-pinned | `warn` | a `cargo +nightly` in a recipe or CI bypasses the pinned toolchain | [repo](sets.md#repo) |
| [M0037](../lints/M0037.md) | dev-debug-off | `warn` | full debug info on every dev build is cargo's default; CARGO_PROFILE_DEV_DEBUG turns it on for the one run that needs it | [build](sets.md#build) |
| [P0001](../lints/P0001.md) | agent-file-lines | `warn` | agents read AGENTS.md whole every session; a long one is skimmed, not followed | [repo](sets.md#repo) |
| [P0007](../lints/P0007.md) | commit-subject-length | `warn` | the subject is what one-line logs and reviews show | [commits](sets.md#commits) |
| [P0009](../lints/P0009.md) | changelog-entry-length | `warn` | a CHANGELOG is a list: one short line per change | [prose](sets.md#prose) |
| [P0017](../lints/P0017.md) | fixes-tag | `warn` | a Fixes: trailer that points nowhere is worse than none; it fires only where one is written | [commits](sets.md#commits) |
| [R0001](../lints/R0001.md) | feature-files | `warn` | tools read features/ whole: a file that does not read or sits in the wrong place drops its feature from all of them | [repo](sets.md#repo) |
| [R0002](../lints/R0002.md) | feature-summary-length | `warn` | the index, tooltips and a website show the summary whole: one short sentence | [repo](sets.md#repo) |
| [R0003](../lints/R0003.md) | feature-index | `warn` | FEATURES.md is generated from features/, so it never drifts from the files | [repo](sets.md#repo) |
| [R0004](../lints/R0004.md) | feature-paths | `warn` | a feature's code, tests and media point at what exists, not at what was moved away | [repo](sets.md#repo) |
| [R0005](../lints/R0005.md) | feature-refs | `warn` | an id in a CHANGELOG entry, a TODO or a related list names a feature that exists | [repo](sets.md#repo) |
| [S0001](../lints/S0001.md) | crate-lines | `warn` | split a crate before it passes ~20,000 lines: one crate is one serial compile step | [size-strict](sets.md#size-strict) |
| [S0002](../lints/S0002.md) | function-complexity | `warn` | more paths than can be tested or held in one's head | [size](sets.md#size) |
| [S0003](../lints/S0003.md) | function-lines | `warn` | a function longer than a screen is changed without being read whole | [size](sets.md#size) |
| [S0004](../lints/S0004.md) | module-lines | `warn` | a file of thousands of lines holds several subjects and collects every edit | [size-strict](sets.md#size-strict) |
| [S0006](../lints/S0006.md) | crate-folder-size | `warn` | a flat crates/ past a few dozen crates groups by layer; a layer of about 100 crates by discipline | [size-strict](sets.md#size-strict) |
| [T0001](../lints/T0001.md) | lock-held-across | `warn` | a guard across .await or I/O stalls every other caller for as long as the slowest peer | [state](sets.md#state) |
| [T0002](../lints/T0002.md) | lock-unwrap | `warn` | the count of lock().unwrap() per crate shows where shared state concentrates | [state-paranoid](sets.md#state-paranoid) |
| [T0003](../lints/T0003.md) | nested-locks | `warn` | two locks at once need one lock order everywhere | [state-strict](sets.md#state-strict) |
| [T0004](../lints/T0004.md) | static-interior-mutability | `warn` | every piece of mutable state has one owner; a global lock says why | [state](sets.md#state) |
| [T0005](../lints/T0005.md) | static-mut | `deny` | global mutable state with no synchronisation; there is always a better owner | [state](sets.md#state) |
| [T0006](../lints/T0006.md) | thread-local-state | `warn` | thread-local state is a hidden side channel between functions | [state-strict](sets.md#state-strict) |
| [X0005](../lints/X0005.md) | cargo-doc | `deny` | the docs of internal crates are the map of the code; they build without a warning | [medium](medium.md) |
| [X0006](../lints/X0006.md) | cargo-msrv | `warn` | the declared rust-version is built, so it stays true | [msrv](sets.md#msrv) |
| [X0019](../lints/X0019.md) | deny-advisories | `deny` | a vulnerable dependency is updated, or its advisory ignored with a reason in deny.toml | [medium](medium.md) |
| [X0021](../lints/X0021.md) | deny-licenses | `warn` | every linked licence is one the project accepts, listed once in deny.toml | [licences](sets.md#licences) |
| [X0026](../lints/X0026.md) | machete-unused-deps | `warn` | an unused dependency costs build time, audit and lockfile churn for nothing | [deps](sets.md#deps) |
| [X0031](../lints/X0031.md) | taplo-fmt | `warn` | manifests are edited by people and by tools; one TOML formatting keeps their diffs about the change | [workspace](sets.md#workspace) |
| [X0032](../lints/X0032.md) | typos-misspelling | `warn` | a misspelled identifier is copied to every call site; typos has almost no false positives | [prose](sets.md#prose) |
| [X0034](../lints/X0034.md) | tool-version | `deny` | an external tool outside its tested range may print a shape the adapter misreads: its results cannot be trusted | [repo](sets.md#repo) |

## Clippy set (with what it extends)

The project turns these on in its own `[workspace.lints.clippy]` (`allow` rows are accepted opt-outs, pasted with their reason); [tier-clippy-set](../lints/M0025.md) checks it.

| Clippy lint | Level | Reason | Set in |
|---|---|---|---|
| [`cargo`](../clippy/cargo.md) | `warn` | manifest hygiene: feature names, wildcard versions | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`pedantic`](../clippy/pedantic.md) | `warn` | the stricter idioms; the opt-outs below are the ones that are noise for most code | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`allow_attributes`](../clippy/allow_attributes.md) | `warn` | #[expect] fails once the lint stops firing, so an exception cannot outlive its cause | [waivers-strict](sets.md#waivers-strict) |
| [`as_ptr_cast_mut`](../clippy/as_ptr_cast_mut.md) | `warn` | `as_ptr() as *mut` writes through a shared borrow: undefined behaviour | [unsafe](sets.md#unsafe) |
| [`cognitive_complexity`](../clippy/cognitive_complexity.md) | `warn` | a function too tangled to follow in one read; complements spl's cyclomatic function-complexity | [size-strict](sets.md#size-strict) |
| [`dbg_macro`](../clippy/dbg_macro.md) | `warn` | debugging output left behind | [stop-gaps](sets.md#stop-gaps) |
| [`debug_assert_with_mut_call`](../clippy/debug_assert_with_mut_call.md) | `warn` | a debug_assert! that calls a &mut method makes debug and release builds behave differently | [panics](sets.md#panics) |
| [`exit`](../clippy/exit.md) | `warn` | process::exit skips every destructor; main returns instead | [panics](sets.md#panics) |
| [`fallible_impl_from`](../clippy/fallible_impl_from.md) | `warn` | a From that can panic is a TryFrom | [panics](sets.md#panics) |
| [`get_unwrap`](../clippy/get_unwrap.md) | `warn` | `.get(i).unwrap()` is indexing with a worse message: index, or handle the None | [panics](sets.md#panics) |
| [`ignore_without_reason`](../clippy/ignore_without_reason.md) | `warn` | an ignored test says why, or nobody knows when it may run again | [stop-gaps](sets.md#stop-gaps) |
| [`let_underscore_must_use`](../clippy/let_underscore_must_use.md) | `warn` | `let _ =` on a must_use value drops an error unseen | [panics](sets.md#panics) |
| [`map_err_ignore`](../clippy/map_err_ignore.md) | `warn` | `map_err(\|_\| ...)` throws the cause away; wrap it as the source | [panics](sets.md#panics) |
| [`mem_forget`](../clippy/mem_forget.md) | `warn` | forget leaks the value and skips Drop; ManuallyDrop says it on purpose | [unsafe](sets.md#unsafe) |
| [`missing_panics_doc`](../clippy/missing_panics_doc.md) | `warn` | a public function that can panic says when in a # Panics section; the docs keep up with the asserts | [panics-strict](sets.md#panics-strict) |
| [`print_stderr`](../clippy/print_stderr.md) | `warn` | printing is the binary's choice, written in one place | [printing-strict](sets.md#printing-strict) |
| [`print_stdout`](../clippy/print_stdout.md) | `warn` | printing is the binary's choice, written in one place | [printing-strict](sets.md#printing-strict) |
| [`self_named_module_files`](../clippy/self_named_module_files.md) | `warn` | one module layout, mod.rs, across the workspace | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`str_to_string`](../clippy/str_to_string.md) | `warn` | to_owned says what happens: a copy of a borrowed str | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`todo`](../clippy/todo.md) | `warn` | no stop-gaps: a todo!() is a panic waiting in shipped code | [stop-gaps](sets.md#stop-gaps) |
| [`too_long_first_doc_paragraph`](../clippy/too_long_first_doc_paragraph.md) | `warn` | the first doc paragraph is the summary rustdoc lists; one short sentence | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`undocumented_unsafe_blocks`](../clippy/undocumented_unsafe_blocks.md) | `warn` | every unsafe block says in a SAFETY: comment why it is sound | [unsafe](sets.md#unsafe) |
| [`unimplemented`](../clippy/unimplemented.md) | `warn` | no stop-gaps: an unimplemented!() is a panic waiting in shipped code | [stop-gaps](sets.md#stop-gaps) |
| [`unnecessary_safety_doc`](../clippy/unnecessary_safety_doc.md) | `warn` | a # Safety section on a safe function sends readers looking for a contract that is not there | [unsafe](sets.md#unsafe) |
| [`unwrap_used`](../clippy/unwrap_used.md) | `warn` | a panic says what failed (expect with a message), or the error is returned | [panics](sets.md#panics) |
| [`use_self`](../clippy/use_self.md) | `warn` | Self follows a rename | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`assigning_clones`](../clippy/assigning_clones.md) | `allow` | clone_into reads backwards | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`cargo_common_metadata`](../clippy/cargo_common_metadata.md) | `allow` | keywords and categories matter only for published crates; package-description covers the rest | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`cast_lossless`](../clippy/cast_lossless.md) | `allow` | a widening `as` cast loses nothing, and From is longer for no gain | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`cast_possible_truncation`](../clippy/cast_possible_truncation.md) | `allow` | too noisy: most casts are of values known to fit | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`cast_precision_loss`](../clippy/cast_precision_loss.md) | `allow` | too noisy: integer to float for display and statistics is the common case | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`cast_sign_loss`](../clippy/cast_sign_loss.md) | `allow` | too noisy: most casts are of values known to be non-negative | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`default_trait_access`](../clippy/default_trait_access.md) | `allow` | Default::default() is clear where the type is written beside it | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`float_cmp`](../clippy/float_cmp.md) | `allow` | exact float comparisons are usually intended; float_cmp_const stays on in big | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`implicit_hasher`](../clippy/implicit_hasher.md) | `allow` | a BuildHasher type parameter on public functions is not worth it | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`inline_always`](../clippy/inline_always.md) | `allow` | #[inline(always)] is written where it was measured | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`items_after_statements`](../clippy/items_after_statements.md) | `allow` | a helper item next to its only use reads better | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`many_single_char_names`](../clippy/many_single_char_names.md) | `allow` | r, g, b and x, y, z are fine | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`map_unwrap_or`](../clippy/map_unwrap_or.md) | `allow` | `.map(f).unwrap_or(x)` often reads better than map_or | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`missing_errors_doc`](../clippy/missing_errors_doc.md) | `allow` | the error type documents its cases | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`multiple_crate_versions`](../clippy/multiple_crate_versions.md) | `allow` | spl's duplicate-versions checks this, with deny.toml's skip list | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`must_use_candidate`](../clippy/must_use_candidate.md) | `allow` | thousands of hits; must_use goes where ignoring the value is a bug | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`needless_raw_string_hashes`](../clippy/needless_raw_string_hashes.md) | `allow` | r#"..."# keeps a string editable when a quote is added | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`redundant_closure_for_method_calls`](../clippy/redundant_closure_for_method_calls.md) | `allow` | a closure is often clearer than a path to a method | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`return_self_not_must_use`](../clippy/return_self_not_must_use.md) | `allow` | thousands of hits on builders | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`similar_names`](../clippy/similar_names.md) | `allow` | too many false positives: encoder and encoded are different things | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`struct_excessive_bools`](../clippy/struct_excessive_bools.md) | `allow` | a struct of flags is often just that | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`struct_field_names`](../clippy/struct_field_names.md) | `allow` | a field named after its struct is often the clearest name | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`too_many_lines`](../clippy/too_many_lines.md) | `allow` | spl's function-lines measures function length, with a limit per crate and expiring exceptions | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`trivially_copy_pass_by_ref`](../clippy/trivially_copy_pass_by_ref.md) | `allow` | passing small Copy types by reference is harmless | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`unnecessary_debug_formatting`](../clippy/unnecessary_debug_formatting.md) | `allow` | paths printed with {:?} quote themselves, which helps with spaces | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`unreadable_literal`](../clippy/unreadable_literal.md) | `allow` | addresses and magic numbers are written as their sources write them | [clippy-pedantic](sets.md#clippy-pedantic) |
| [`used_underscore_binding`](../clippy/used_underscore_binding.md) | `allow` | an underscore binding used in one cfg is common | [clippy-pedantic](sets.md#clippy-pedantic) |

`clippy.toml` (an integer is a limit the project may lower):

| Setting | Value | Reason | Set in |
|---|---|---|---|
| [`allow-print-in-tests`](../clippy/allow-print-in-tests.md) | `true` | a test may print what it saw | [printing-strict](sets.md#printing-strict) |
| [`allow-unwrap-in-tests`](../clippy/allow-unwrap-in-tests.md) | `true` | a test that unwraps fails at the unwrap, which is what a test should do | [panics](sets.md#panics) |
| [`cognitive-complexity-threshold`](../clippy/cognitive-complexity-threshold.md) | `20` | set on samples: 17 read fine, 21 and 25 were too long; spl's function-complexity (cyclomatic, 15) counts paths | [size-strict](sets.md#size-strict) |
| [`max-fn-params-bools`](../clippy/max-fn-params-bools.md) | `1` | two bool parameters are a call site nobody can read; an enum or a struct says what each means | [clippy-pedantic](sets.md#clippy-pedantic) |

## The file

```toml
# Tier 3: a medium workspace (wire_weaver's size): internal crates, MSRV, strict dependency rules.

extends = [
  "small-workspace",
  "clippy-pedantic",
  "waivers-strict",
  "panics-strict",
  "printing-strict",
  "state-paranoid",
  "licences",
  "msrv",
  "commits",
  "tests",
  "size-strict",
  "structure",
  "contracts",
  "workspace-strict",
]

[tier]
description = "A medium workspace: internal crates unpublished, MSRV declared, dependency rules strict"

[lints.workspace-dependencies]
level = "deny"
reason = "one version per dependency per workspace, written once in [workspace.dependencies]"

[lints.git-dependency-pins]
level = "deny"
reason = "git dependencies follow a branch; a pin hides a break until it is old"

[lints.crate-cycles]
level = "deny"
reason = "crates in a cycle cannot be built or tested apart"

[lints.deny-advisories]
level = "deny"
reason = "a vulnerable dependency is updated, or its advisory ignored with a reason in deny.toml"

[lints.cargo-doc]
level = "deny"
reason = "the docs of internal crates are the map of the code; they build without a warning"

[lints.tier-clippy-set]
level = "deny"
reason = "the Clippy set is the lint policy of every crate; a gap in it is a gap in the policy"

[lints.cli-help-clean]
level = "deny"
reason = "rustdoc source in help is a plain defect, fixed in a line"

[lints.cli-plain-when-piped]
level = "deny"
reason = "colour escapes in a pipe break grep, diffs and scripts"

[lints.cli-usage-error]
level = "deny"
reason = "a caller tells a wrong call from a failure by exit code 2; clap gives it for free"

[lints.cli-no-abbreviations]
level = "deny"
reason = "clap defaults to exact subcommand names for free; turning inference on is a choice, not an accident"
```
