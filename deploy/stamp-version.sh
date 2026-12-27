#!/bin/sh
# Writes VERSION into this checkout's Cargo.toml and Cargo.lock, for a build whose version is no commit's: a nightly
# (PLAT-84). Only for a throwaway checkout, as a workflow's. git is told to look past the two files, so the build
# names its commit without "-dirty": the version is all that differs from it.
set -eu

version=$1
cd "$(dirname "$0")/.."
printf '%s\n' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+-nightly\.[0-9]{8}\.[0-9]+' ||
    { echo "$version is no nightly's version, X.Y.Z-nightly.YYYYMMDD.N" >&2; exit 1; }
old=$(sed -n '/^\[workspace\.package\]/,/^\[workspace\]/s/^version = "\([^"]*\)".*/\1/p' Cargo.toml)
test -n "$old" || { echo "Cargo.toml names no version of the workspace" >&2; exit 1; }
# the workspace's crates are the lock's only packages of this version: cargo build --locked refuses any other outcome
pattern=$(printf '%s' "$old" | sed 's/\./\\./g')
sed -i "s/^version = \"$pattern\"/version = \"$version\"/" Cargo.toml Cargo.lock
git update-index --assume-unchanged Cargo.toml Cargo.lock
echo "Stamped $version over $old"
