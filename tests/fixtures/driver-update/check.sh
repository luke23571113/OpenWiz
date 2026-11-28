#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'usage: check.sh INSTALL_ROOT PROJECT_ROOT\n' >&2
    exit 2
fi

expected=$(CDPATH='' cd "$(dirname "$0")/expected" && pwd)
result=0
check() {
    if ! cmp -s "$1" "$2"; then
        printf 'snapshot mismatch: %s\n' "$3" >&2
        result=1
    fi
}

check "$expected/install/state/owner-settings.json" "$1/state/owner-settings.json" 'owner settings'
exit "$result"
