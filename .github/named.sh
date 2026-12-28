#!/usr/bin/env bash
# named.sh TITLE COMMAND...: runs COMMAND, and where it fails says what did in one annotation of the run. An annotation
# is public, while a job's log needs a login.
set -uo pipefail
title=$1
shift
log=$(mktemp)
"$@" 2>&1 | tee "$log"
code=${PIPESTATUS[0]}
if [ "$code" -ne 0 ]; then
    # tests of nextest, doctests, and the lints that deny; the first line of a compile error where there is none of these
    plain=$(sed -E 's/\x1b\[[0-9;]*[A-Za-z]//g' "$log")
    named=$(grep -E '^ +(FAIL|TIMEOUT|SIG[A-Z]+|ABORT) |^test .* FAILED$|^deny ' <<<"$plain" | sed -E 's/^ +//; s/ *\[ *[0-9.]+s\]//; s/\( *[0-9]+\/[0-9]+\) //' | sort -u)
    [ -n "$named" ] || named=$(grep -E '^error' <<<"$plain" | sort -u)
    named=$(head -n 80 <<<"${named:-exit code $code}")
    named=${named//'%'/%25}
    echo "::error title=$title::${named//$'\n'/%0A}"
fi
exit "$code"
