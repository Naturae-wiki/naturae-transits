#!/bin/sh
# Writes SHA256SUMS again for the files of a release, the Mac disk image
# included, which the workflow cannot build (no macOS runner) and is added
# by hand:
#
#   tools/package/checksums.sh DIR
#
# DIR holds the release's files (for example from
# `gh release download v0.1.0 -R Naturae-wiki/naturae-downloads -D DIR`,
# with the new .dmg copied in). It writes DIR/SHA256SUMS and checks it.
# Upload with `gh release upload TAG DIR/* --clobber`. Nothing is uploaded here.
set -eu
dir=${1:?usage: tools/package/checksums.sh DIR}
cd "$dir"
set --
for f in *.zip *.tar.gz *.dmg; do
  [ -e "$f" ] && set -- "$@" "$f"
done
[ $# -gt 0 ] || { echo "no .zip, .tar.gz or .dmg in $dir" >&2; exit 1; }
if command -v sha256sum >/dev/null; then sum="sha256sum"; else sum="shasum -a 256"; fi
$sum -- "$@" > SHA256SUMS
$sum -c SHA256SUMS >/dev/null
cat SHA256SUMS
