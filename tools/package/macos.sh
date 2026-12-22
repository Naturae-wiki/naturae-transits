#!/bin/sh
# Builds the desktop app's macOS bundle and disk image on this Mac:
#
#   tools/package/macos.sh               the app, for naturae.wiki
#   tools/package/macos.sh --universal   the same, one program for Apple
#                                        silicon and Intel Macs (lipo)
#   tools/package/macos.sh --test-site   the demo build (feature `e2e`),
#                                        which only works against a test
#                                        site on this computer
#
# It redraws the icon (icon.sh), builds the release program, lets
# cargo-packager assemble the `.app` from crates/naturae-app/Packager.toml,
# adds the list of the Rust libraries built in and their licence texts, signs the bundle ad hoc
# (`codesign -s -`: no identity, valid on this computer only), checks the
# signature, packs a `.dmg` with hdiutil and prints the two paths.
#
# Nothing is started, installed, uploaded, notarised or signed with a real
# identity. Everything is written under target/package/, which git ignores:
# the plain build in target/package/plain, the demo build in
# target/package/test-site, so neither replaces the program of the other or
# the ones in target/release and target/demo.
#
# Needs: cargo, cargo-packager 0.11.8
# (`cargo install cargo-packager --locked --version 0.11.8`), and macOS's
# codesign, hdiutil, iconutil, plutil and python3.
#
# Two things are done here and not by cargo-packager: its signing step
# always asks Apple's timestamp server, and its `.dmg` step lays the window
# out by scripting Finder. See docs/desktop-app.md.
set -eu

variant=plain
universal=
for arg in "$@"; do
    case $arg in
    --test-site) variant=test-site ;;
    --universal) universal=1 ;;
    *)
        echo "usage: $0 [--test-site] [--universal]" >&2
        exit 2
        ;;
    esac
done

root=$(cd "$(dirname "$0")/../.." && pwd)
config=$root/crates/naturae-app/Packager.toml
target=$root/target/package/$variant
out=$target/bundle

for tool in cargo codesign hdiutil iconutil plutil python3 ${universal:+lipo}; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: $tool is needed" >&2
        exit 1
    fi
done
if ! cargo packager --version >/dev/null 2>&1; then
    echo "error: cargo-packager is needed: cargo install cargo-packager --locked --version 0.11.8" >&2
    exit 1
fi

# The name, identifier and version are the config's (a test ties them to
# the program's own constants).
field() {
    sed -n "s/^$1 = \"\\(.*\\)\"\$/\\1/p" "$config"
}
name=$(field product-name)
identifier=$(field identifier)
version=$(field version)
minimum=$(field minimum-system-version)
if [ -z "$name" ] || [ -z "$identifier" ] || [ -z "$version" ] || [ -z "$minimum" ]; then
    echo "error: $config lacks a name, an identifier, a version or a minimum system" >&2
    exit 1
fi

features=
if [ "$variant" = test-site ]; then
    features=e2e
fi

# The program must not carry this computer's folder names (they end up in
# its messages about its own faults): the home folder and the checkout are
# replaced in every path the compiler records.
sep=$(printf '\037')
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$root=.$sep--remap-path-prefix=$HOME=~"
export CARGO_ENCODED_RUSTFLAGS

echo "== drawing the icon"
CARGO_TARGET_DIR=$target ICON_FEATURES=$features "$root/tools/package/icon.sh"

echo "== building the program ($variant, in target/package/$variant)"
program=$target/release/naturae-app
arch=$(uname -m)
if [ -n "$universal" ]; then
    # One build per kind of Mac, joined into one program.
    for t in aarch64-apple-darwin x86_64-apple-darwin; do
        (cd "$root" && MACOSX_DEPLOYMENT_TARGET=$minimum CARGO_TARGET_DIR=$target \
            cargo build --locked --release -p naturae-app --target "$t" ${features:+--features "$features"})
    done
    program=$target/universal/naturae-app
    mkdir -p "$(dirname "$program")"
    lipo -create -output "$program" \
        "$target/aarch64-apple-darwin/release/naturae-app" "$target/x86_64-apple-darwin/release/naturae-app"
    arch=universal
else
    (cd "$root" && MACOSX_DEPLOYMENT_TARGET=$minimum CARGO_TARGET_DIR=$target \
        cargo build --locked --release -p naturae-app ${features:+--features "$features"})
fi

echo "== assembling the bundle"
rm -rf "$out"
mkdir -p "$out"
# cargo-packager 0.11.8 looks for the program in the output folder (its
# --binaries-dir is not applied to a config given with --config).
cp "$program" "$out/"
(cd "$root" && cargo packager --config "$config" --formats app --out-dir "$out")
rm "$out/naturae-app"
app=$out/$name.app
plist=$app/Contents/Info.plist

# Name and version of every Rust library in the program, with its licence.
# Local crates come with their folder in brackets: the brackets go.
(cd "$root" && CARGO_TARGET_DIR=$target cargo tree --locked -p naturae-app \
    ${features:+--features "$features"} -e normal --prefix none --format '{p}  {l}') |
    sed -E 's/ \([^)]*\)//g' | sort -u >"$app/Contents/Resources/licenses/THIRD-PARTY-CRATES.txt"
# And the texts themselves, which most of those licences ask to pass on.
(cd "$root" && python3 tools/package/licences.py \
    "$app/Contents/Resources/licenses/THIRD-PARTY-LICENSES.txt" ${features:+--features "$features"})

dmg_name=$name
if [ "$variant" = test-site ]; then
    # Another name and another identifier, so the demo build can never be
    # taken for the app, by a person or by macOS.
    plutil -replace CFBundleIdentifier -string "$identifier.e2e" "$plist"
    plutil -replace CFBundleName -string "$name (test site)" "$plist"
    plutil -replace CFBundleDisplayName -string "$name (test site)" "$plist"
    mv "$app" "$out/$name (test site).app"
    app="$out/$name (test site).app"
    plist=$app/Contents/Info.plist
    dmg_name=$name-test-site
fi
plutil -lint "$plist"

echo "== signing ad hoc and checking"
# Stray attributes (a quarantine flag, Finder's) would break the seal.
xattr -cr "$app"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"

echo "== packing the disk image"
dmg=$out/$dmg_name-$version-$arch.dmg
stage=$out/dmg
mkdir "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "$(basename "$app" .app)" -srcfolder "$stage" \
    -fs HFS+ -format UDZO -ov "$dmg"
rm -rf "$stage"

echo "app: $app"
echo "dmg: $dmg"
