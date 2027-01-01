#!/usr/bin/env bash
# Signs the module program $1 for the system $2, such as macos-aarch64, with the release key (DATA-23): `just module-sign`
# runs it at the root of the checkout. The signature lies beside the program, as $1.minisig.
set -euo pipefail
deploy/check-signing-pc.sh
program=$1 target=$2
: "${SCOPEWRIGHT_RELEASE_KDBX:?names the KeePassXC database with the release key}"
for tool in minisign keepassxc-cli; do
    command -v "$tool" > /dev/null || { echo "$tool is not installed" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -f "$work/text" "$work/signature"; rmdir "$work"' EXIT
cargo run --quiet --locked -p sw_programs --example module_text -- "$program" "$target" > "$work/text"
cat "$work/text"
minisign -S -m "$work/text" -x "$work/signature" -t "scopewright module" \
    -s <(keepassxc-cli attachment-export --stdout "$SCOPEWRIGHT_RELEASE_KDBX" "Scopewright signing key" scopewright.key < /dev/tty)
minisign -V -m "$work/text" -x "$work/signature" -p deploy/release-keys/release.pub
cp "$work/signature" "$program.minisig"
