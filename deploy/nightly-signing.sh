#!/usr/bin/env bash
# Readies GitHub to sign nightlies (PLAT-84), with the gh of an owner of the repository; the secret key comes on stdin:
#
#   deploy/nightly-signing.sh < KEY
#
# The order is the point: the branch nightly-signing gets its rule, the environment nightly-signing gets its branch,
# both are read back, and only then is the key read and stored. It can run again: it changes no rule that is right, and
# stops at one that is not. GH_REPO names another repository than romixlab/scopewright.
set -euo pipefail

export GH_REPO=${GH_REPO:-romixlab/scopewright}
branch=nightly-signing environment=nightly-signing
api=repos/$GH_REPO

stop() { echo "nightly-signing: $1; the key is not stored" >&2; exit 1; }

# The branch holds the two workflow files and nothing else.
files=$(gh api "$api/git/trees/$branch?recursive=1" -q '[.tree[] | select(.type != "tree") | .path] | sort | join(" ")') ||
  stop "the branch $branch cannot be read: push it first"
[[ $files == ".github/workflows/nightly.yml .github/workflows/release.yml" ]] ||
  stop "the branch $branch holds other files than nightly.yml and release.yml: $files"

# Nobody updates, deletes or force-pushes the branch, an admin neither: who wants to lifts the rule first.
ruleset() { gh api "$api/rulesets?per_page=100" -q ".[] | select(.name == \"$branch\") | .id"; }
id=$(ruleset) || stop "the rulesets cannot be read"
if [[ -z $id ]]; then
  gh api -X POST "$api/rulesets" --input - > /dev/null <<JSON || stop "the ruleset $branch cannot be made"
{
  "name": "$branch", "target": "branch", "enforcement": "active", "bypass_actors": [],
  "conditions": { "ref_name": { "include": ["refs/heads/$branch"], "exclude": [] } },
  "rules": [{ "type": "update" }, { "type": "deletion" }, { "type": "non_fast_forward" }]
}
JSON
  id=$(ruleset) || stop "the rulesets cannot be read"
fi
[[ $id =~ ^[0-9]+$ ]] || stop "there is not one ruleset $branch"
gh api "$api/rulesets/$id" | jq -e --arg ref "refs/heads/$branch" '
  .enforcement == "active" and .target == "branch" and .bypass_actors == []
  and .conditions.ref_name == {include: [$ref], exclude: []}
  and ([.rules[].type] | contains(["update", "deletion", "non_fast_forward"]))' > /dev/null ||
  stop "the ruleset $branch does not hold the branch for everybody"

# Only a run on that branch gets the environment's secret, and no admin passes the rule by.
names=$(gh api "$api/environments" --paginate -q '.environments[].name') || stop "the environments cannot be read"
if ! grep -qx "$environment" <<< "$names"; then
  gh api -X PUT "$api/environments/$environment" --input - > /dev/null <<JSON || stop "the environment cannot be made"
{ "can_admins_bypass": false, "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
JSON
  gh api -X POST "$api/environments/$environment/deployment-branch-policies" -f name="$branch" -f type=branch > /dev/null ||
    stop "the environment's branch cannot be set"
fi
gh api "$api/environments/$environment" | jq -e '
  .can_admins_bypass == false
  and .deployment_branch_policy == {protected_branches: false, custom_branch_policies: true}' > /dev/null ||
  stop "the environment $environment is not limited to chosen branches, or its setting 'Allow administrators to bypass' is on"
gh api "$api/environments/$environment/deployment-branch-policies" | jq -e --arg name "$branch" '
  .total_count == 1 and ([.branch_policies[] | [.name, .type]] == [[$name, "branch"]])' > /dev/null ||
  stop "the environment $environment is open to another branch or tag than $branch alone"

# One line of an unencrypted minisign key, never an argument and never on a disk; gh encrypts it for GitHub.
[[ ! -t 0 ]] || stop "the secret key comes on stdin"
key=$(head -c 4096 | grep -v '^untrusted comment:' | grep . || true)
[[ $key =~ ^RWQAAEIy[A-Za-z0-9+/]{203}=$ ]] || stop "stdin holds no minisign secret key made with 'minisign -G -E -W'"
gh secret set NIGHTLY_SIGNING_KEY --env "$environment" <<< "$key" || stop "gh could not store it"
echo "NIGHTLY_SIGNING_KEY is stored in the environment $environment, for the branch $branch alone"
