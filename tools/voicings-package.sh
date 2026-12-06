#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Pack voicing model files as an Oscairn asset library (docs/models.md, "Packaging").
#
#   tools/voicings-package.sh <key> <version> <out.olib> [<library id> <name> <folder>]
#
# The defaults are the organ's own library: org.oscairn.organ.voicings, "Oscairn Organ voicings",
# Voicings/. Every .json file of the folder is checked with voicing-check, then packed under
# Voicings/ in the library's tree with the host's `oscairn-sign asset-package` (OSCAIRN_SIGN names
# it when it is not on the PATH), under LICENSE_ID and LICENSE_FILE (default: the plugin's).
set -eu
cd "$(dirname "$0")/.."
key=${1:?usage: voicings-package.sh <key> <version> <out.olib> [<library id> <name> <folder>]}
version=${2:?version}
out=${3:?out.olib}
id=${4:-org.oscairn.organ.voicings}
name=${5:-Oscairn Organ voicings}
folder=${6:-Voicings}
sign=${OSCAIRN_SIGN:-oscairn-sign}
license=${LICENSE_ID:-AGPL-3.0-or-later}
license_file=${LICENSE_FILE:-LICENSE}

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/Voicings"
set -- "$folder"/*.json
[ -f "$1" ] || { echo "voicings-package.sh: no .json files in $folder" >&2; exit 1; }
cargo run --quiet --locked --release --bin voicing-check -- "$@"
cp "$@" "$stage/Voicings/"
"$sign" asset-package --key "$key" --license "$license" --license-file "$license_file" \
    "$out" "$id" "$version" "$name" "$stage"
