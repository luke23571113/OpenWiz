#!/bin/sh
# The synthetic installer the Sprites install script fetches from the synthetic WizSkills tree. Its marker is the
# proof that it ran: a refusal that comes before it leaves no marker.
set -eu
[ "$1" = --version ] && [ "$3" = --dest ] || exit 2
: > "$HOME/.synthetic-installer-ran"
mkdir -p "$4/skills/build-ticket"
printf '%s %s\n' "$WIZ_INSTALLED_COMMIT" "$WIZ_INSTALLED_TREE" > "$4/.synthetic-checkout"
