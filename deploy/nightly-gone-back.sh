#!/usr/bin/env bash
# Says in one line when a nightly of the newest commit would bring back a commit that the update channel nightly went
# back from (PLAT-84): a kept nightly of a newer commit than the last nightly's, which the branch nightly still holds.
# `just nightly` runs it first. It reads GitHub with gh and stops nothing. GH_REPO names another repository than
# romixlab/scopewright.
set -euo pipefail

api=repos/${GH_REPO:-romixlab/scopewright}
unknown() { echo "nightly: whether the newest commit was gone back from could not be checked: $1" >&2; exit 0; }

# the tag and the commit of each kept nightly, the newest first; the release's text names the commit
nightlies=$(gh api "$api/releases?per_page=100" | jq -r '
  [.[] | select(.prerelease and (.draft | not))
   | (.tag_name | capture("^[0-9]+\\.[0-9]+\\.[0-9]+-nightly\\.(?<day>[0-9]{8})\\.(?<count>[0-9]+)\\z")) as $n
   | {tag: .tag_name, at: [$n.day, ($n.count | tonumber)],
      commit: (.body // "" | capture("/commit/(?<commit>[0-9a-f]{40})\\)").commit)}]
  | sort_by(.at) | reverse | .[] | "\(.tag) \(.commit)"') || unknown "the releases cannot be read"

last=
while read -r tag commit; do
  [[ -n $commit ]] || continue
  [[ -n $last ]] || { last=$commit; continue; }
  newer=$(gh api "$api/compare/$last...$commit" -q .status) || unknown "$commit cannot be compared"
  [[ $newer == ahead ]] || continue
  held=$(gh api "$api/compare/$commit...nightly" -q .status) || unknown "$commit cannot be compared"
  if [[ $held == ahead || $held == identical ]]; then
    echo "nightly: the newest commit holds ${commit:0:9} of $tag, which the channel went back from: cancel the run if that is not meant" >&2
    exit 0
  fi
done <<< "$nightlies"
