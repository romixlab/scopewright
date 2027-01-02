#!/usr/bin/env bash
# Writes and signs the list that withdraws module programs (DATA-23): $1 is the reason, the rest are the programs.
# `just module-withdraw` runs it at the root of the checkout. Nothing is written before the signature fits.
set -euo pipefail
deploy/check-signing-pc.sh
: "${SCOPEWRIGHT_RELEASE_KDBX:?names the KeePassXC database with the release key}"
for tool in minisign keepassxc-cli; do
    command -v "$tool" > /dev/null || { echo "$tool is not installed" >&2; exit 1; }
done
list=deploy/withdrawn-modules/list.txt
keys=deploy/release-keys
# the next list keeps what the last one names, so the last one must be a signed one
if [[ -e $list || -e $list.minisig ]]; then
    minisign -V -q -m "$list" -x "$list.minisig" -p "$keys/release.pub" ||
        minisign -V -q -m "$list" -x "$list.minisig" -p "$keys/backup.pub" ||
        { echo "the signature of $list does not fit: take both files from the last commit" >&2; exit 1; }
fi
work=$(mktemp -d)
trap 'rm -f "$work/list" "$work/signature"; rmdir "$work"' EXIT
cargo run --quiet --locked -p sw_programs --example withdrawn_modules -- "$list" "$(date -u +%F)" "$@" > "$work/list"
cat "$work/list"
minisign -S -m "$work/list" -x "$work/signature" -t "scopewright withdrawn modules" \
    -s <(keepassxc-cli attachment-export --stdout "$SCOPEWRIGHT_RELEASE_KDBX" "Scopewright signing key" scopewright.key < /dev/tty)
minisign -V -m "$work/list" -x "$work/signature" -p "$keys/release.pub"
cp "$work/list" "$list"
cp "$work/signature" "$list.minisig"
