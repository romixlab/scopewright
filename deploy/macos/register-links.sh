#!/bin/sh
# Has macOS open scopewright: addresses with Scopewright, for this user alone (PLAT-86):
#   sh deploy/macos/register-links.sh /path/to/scopewright
# It builds "Scopewright Links.app" in ~/Applications from links.applescript. Move that app to the Trash to undo it.
set -eu

program=${1:?"name the scopewright program: sh register-links.sh /path/to/scopewright"}
case $program in /*) ;; *) echo "scopewright: give the program's whole path" >&2; exit 1 ;; esac
[ -x "$program" ] || { echo "scopewright: $program is no program" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || { echo "scopewright: this script is for macOS" >&2; exit 1; }

here=$(cd "$(dirname "$0")" && pwd)
app="$HOME/Applications/Scopewright Links.app"
plist="$app/Contents/Info.plist"

mkdir -p "$HOME/Applications"
osacompile -o "$app" "$here/links.applescript"
printf '%s' "$program" > "$app/Contents/Resources/program"
plutil -replace CFBundleIdentifier -string tech.vhrd.scopewright.links "$plist"
plutil -replace LSUIElement -bool true "$plist"
plutil -replace CFBundleURLTypes -json '[{"CFBundleURLName":"Scopewright link","CFBundleURLSchemes":["scopewright"]}]' "$plist"
# the changes above broke the signature that osacompile made
codesign --force --sign - "$app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
echo "Scopewright links open with $program"
