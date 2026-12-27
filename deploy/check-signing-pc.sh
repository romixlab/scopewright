#!/usr/bin/env bash
# Stops, with the reason in one line, on a PC whose app follows the update channel nightly or keeps a nightly release
# (PLAT-84). `just release-sign` runs it first: a nightly is built before anybody read or tried it, and here it would
# run beside the key of every stable and beta release. It runs nothing that is installed. SCOPEWRIGHT_ETC names
# another folder than /etc, for a test.
set -euo pipefail

stop() { echo "scopewright: this PC does not sign releases: $1" >&2; exit 1; }

[[ -n ${HOME:-} ]] || stop "HOME is not set, so its settings and releases cannot be read"
install=$HOME/.local/lib/scopewright
if [[ -e $install ]]; then
  kept=$(find -H "$install" -name '*-nightly.*' -print -quit) || stop "$install cannot be read"
  [[ -z $kept ]] || stop "it keeps the nightly $kept"
fi

[[ ${SCOPEWRIGHT_UPDATES_CHANNEL:-} != *nightly* ]] || stop "SCOPEWRIGHT_UPDATES_CHANNEL is nightly"
config=${XDG_CONFIG_HOME:-}
[[ $config == /* ]] || config=$HOME/.config
for file in "$config/scopewright/scopewright.toml" "${SCOPEWRIGHT_ETC:-/etc}/scopewright/scopewright.toml"; do
  [[ -e $file || -L $file ]] || continue
  # any setting of that value, however the file writes its key
  found=0
  grep -qE "^[^#]*=.*[\"']nightly[\"']" "$file" 2> /dev/null || found=$?
  case $found in
    0) stop "its update channel is nightly, says $file" ;;
    1) ;;
    *) stop "$file cannot be read" ;;
  esac
done
