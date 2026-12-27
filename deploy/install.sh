#!/bin/sh
# Installs Scopewright into the home folder, no root needed (PLAT-51):
#   curl -sSfL https://github.com/romixlab/scopewright/releases/latest/download/install.sh | sh
# It downloads its own release's package for this machine and its checksum, checks it, unpacks it into a temporary
# folder and runs `scopewright self install` from there; a shared library the app needs but the system lacks stops
# it first. SCOPEWRIGHT_DOWNLOAD names another URL to fetch from, such as file:///path/to/packages.
set -eu

# the release workflow writes the release's version and tag here into the install.sh it attaches
version=@VERSION@
tag=@TAG@
case $version in @*) echo "scopewright: use the install.sh attached to a release, it names the version" >&2; exit 1 ;; esac
base=${SCOPEWRIGHT_DOWNLOAD:-https://github.com/romixlab/scopewright/releases/download/$tag}
case "$(uname -s) $(uname -m)" in
    "Linux x86_64") target=x86_64-unknown-linux-gnu ;;
    "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-gnu ;;
    *) echo "scopewright: no package for $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac
command -v sha256sum >/dev/null || { echo "scopewright: sha256sum is missing, so the download cannot be checked" >&2; exit 1; }

package=scopewright-$version-$target.tar.gz
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -sSfL -o "$tmp/$package" "$base/$package"
curl -sSfL -o "$tmp/$package.sha256" "$base/$package.sha256"
(cd "$tmp" && sha256sum -c "$package.sha256")

mkdir "$tmp/release"
tar -xzf "$tmp/$package" -C "$tmp/release"
missing=$(ldd "$tmp/release/scopewright" | grep 'not found' || true)
[ -z "$missing" ] || { echo "scopewright: install these libraries, then run this again:"; echo "$missing"; exit 1; } >&2
"$tmp/release/scopewright" self install
