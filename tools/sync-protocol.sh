#!/bin/sh
# Copies the transit-protocol crate into a site checkout as
# <site-checkout>/vendor/transit-protocol/, replacing what is there.
#
#   tools/sync-protocol.sh <site-checkout>
#
# The tests come too (tests/golden.rs, the golden files and the engine reports
# it reads); `cargo test` in the copy runs them.
# Cargo.toml gets literal version, edition and license (the site has no
# workspace to inherit them from). SOURCE.txt records the commit of this
# repository ("uncommitted" if the crate differs from HEAD or there is no
# git) and the SHA-256 of the sorted "sha256  path" lines of the copied files.
set -eu

if [ "$#" -ne 1 ]; then
    echo "usage: $0 <site-checkout>" >&2
    exit 2
fi
site=$1
if [ ! -f "$site/Cargo.toml" ] || [ ! -d "$site/src" ]; then
    echo "error: $site does not look like the site checkout" >&2
    exit 1
fi

root=$(cd "$(dirname "$0")/.." && pwd)
crate=$root/crates/transit-protocol
dest=$(cd "$site" && pwd)/vendor/transit-protocol

if command -v sha256sum >/dev/null 2>&1; then
    sha() { sha256sum; }
    sha_file() { sha256sum "$1" | cut -d ' ' -f 1; }
else
    sha() { shasum -a 256; }
    sha_file() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
fi

workspace_value() {
    sed -n '/^\[workspace.package\]/,/^\[/p' "$root/Cargo.toml" |
        sed -n "s/^$1 *= *\"\\(.*\\)\"/\\1/p" | head -n 1
}
version=$(workspace_value version)
edition=$(workspace_value edition)
license=$(workspace_value license)
if [ -z "$version" ] || [ -z "$edition" ] || [ -z "$license" ]; then
    echo "error: cannot read version, edition and license from $root/Cargo.toml" >&2
    exit 1
fi

commit=uncommitted
if head=$(git -C "$root" rev-parse HEAD 2>/dev/null) &&
    [ -z "$(git -C "$root" status --porcelain -- crates/transit-protocol Cargo.toml 2>/dev/null)" ]; then
    commit=$head
fi

rm -rf "$dest"
mkdir -p "$dest"
cp "$crate/README.md" "$dest/README.md"
cp -R "$crate/src" "$dest/src"
# The golden tests, their golden files and the engine reports they read, so
# that the vendored copy is tested where it is used.
cp -R "$crate/tests" "$dest/tests"
sed -e "s/^version\\.workspace = true/version = \"$version\"/" \
    -e "s/^edition\\.workspace = true/edition = \"$edition\"/" \
    -e "s/^license\\.workspace = true/license = \"$license\"/" \
    "$crate/Cargo.toml" >"$dest/Cargo.toml"

if grep -q 'workspace' "$dest/Cargo.toml"; then
    echo "error: Cargo.toml still refers to the workspace" >&2
    exit 1
fi

digest=$(
    cd "$dest"
    find . -type f ! -name SOURCE.txt | sed 's|^\./||' | LC_ALL=C sort |
        while IFS= read -r path; do
            printf '%s  %s\n' "$(sha_file "$path")" "$path"
        done | sha | cut -d ' ' -f 1
)
printf 'transits commit: %s\nfiles sha256: %s\n' "$commit" "$digest" >"$dest/SOURCE.txt"
echo "transit-protocol copied to $dest ($commit)"
